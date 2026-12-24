//! Offline, advisory Go test selection. Follow references rather than just
//! calls: a function value can escape through a variable, closure or table.
//! Keep all homonyms (including selectors and external test packages).
use crate::{lang::Lang, parse::git_blob};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::{fs, path::Path, process::Command};
use tree_sitter::{Node, Parser, Tree};

/// Commands are argv vectors, to be run from the same module root. Never
/// interpret a failure to select as an empty test set.
pub fn plan(root: &Path, base: &str) -> Value {
    let mut command = vec!["go".to_string(), "test".into(), "-count=1".into(), "-json".into()];
    let (scope, reason) = match select(root, base) {
        Ok(args) => {
            command.extend(args);
            ("selected", "references to changed Go declarations".to_string())
        }
        Err(err) => {
            command.push("./...".into());
            ("full", err.to_string())
        }
    };
    json!({"scope":scope, "reason":reason, "advisory":true, "commands":[command]})
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .current_dir(root)
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .output()
        .context("cannot run local Git")?;
    ensure!(out.status.success(), "local Git base unavailable");
    String::from_utf8(out.stdout).context("non-UTF8 Git data")
}

fn ignored(name: &str) -> bool {
    name.starts_with(['.', '_']) || matches!(name, "vendor" | "testdata")
}

fn source(path: &str) -> bool {
    path.ends_with(".go") || matches!(path.rsplit('/').next(), Some("go.mod" | "go.sum" | "go.work"))
}

// Read raw blobs, not git diff: no filters, external diff, index refresh,
// ignored-file assumptions or missed untracked Go files.
fn select(root: &Path, base: &str) -> Result<Vec<String>> {
    ensure!(!base.starts_with('-') && base.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_/^.~".contains(&c)), "unsupported base");
    let listing = git(root, &["ls-tree", "-r", "-z", base, "--", "."])?;
    let mut blobs = HashMap::new();
    for row in listing.split_terminator('\0') {
        let (info, path) = row.split_once('\t').context("invalid Git entry")?;
        if source(path) && !path.split('/').any(ignored) {
            ensure!(info.starts_with("100"), "unsupported Git entry");
            blobs.insert(path, info.split_whitespace().last().context("missing Git object")?);
        }
    }
    ensure!(blobs.contains_key("go.mod"), "expected a Go module root");
    let mut graph = References::default();
    let mut parser = Parser::new();
    parser.set_language(&Lang::Go.grammar())?;
    let mut dirs = vec![String::new()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(root.join(&dir))? {
            let entry = entry?;
            let name = entry.file_name().into_string().ok().context("non-UTF8 path")?;
            if ignored(&name) {
                continue;
            }
            let path = format!("{dir}{name}");
            let kind = entry.file_type()?;
            if kind.is_dir() {
                dirs.push(format!("{path}/"));
            } else if source(&path) {
                ensure!(kind.is_file(), "not a regular Go file");
                let hash = blobs.remove(path.as_str()).context("new Go file")?;
                let src = fs::read_to_string(entry.path()).context("cannot read Go file")?;
                let changed = git_blob(&src) != hash;
                if path.ends_with(".go") {
                    let old = changed.then(|| git(root, &["cat-file", "blob", hash])).transpose()?;
                    graph.file(&mut parser, &path, &src, old.as_deref())?;
                } else {
                    ensure!(!changed && matches!(path.as_str(), "go.mod" | "go.sum"), "module or workspace boundary");
                }
            }
        }
    }
    ensure!(blobs.is_empty(), "missing Go file");
    graph.selection()
}

fn parse(parser: &mut Parser, src: &str) -> Result<Tree> {
    let tree = parser.parse(src, None).context("Go parser unavailable")?;
    ensure!(!tree.root_node().has_error(), "unsupported Go syntax");
    Ok(tree)
}

fn functions(tree: &Tree) -> Vec<Node<'_>> {
    let root = tree.root_node();
    let mut c = root.walk();
    root.named_children(&mut c).filter(|n| matches!(n.kind(), "function_declaration" | "method_declaration")).collect()
}

// Require identical declarations and file-level context outside the edited
// bodies. In particular don't infer safety across changed imports or tags.
fn changes(parser: &mut Parser, old: &str, src: &str, funcs: &[Node]) -> Result<HashSet<usize>> {
    let before = parse(parser, old)?;
    let prior = functions(&before);
    ensure!(prior.len() == funcs.len(), "Go declarations changed");
    let mut changed = HashSet::new();
    let (mut a, mut b) = (0, 0);
    for (prev, curr) in prior.iter().zip(funcs) {
        let (Some(p), Some(q)) = (prev.child_by_field_name("body"), curr.child_by_field_name("body")) else { continue };
        ensure!(old[a..p.start_byte()] == src[b..q.start_byte()], "edit outside Go function body");
        if old[p.byte_range()] != src[q.byte_range()] {
            changed.insert(curr.id());
        }
        (a, b) = (p.end_byte(), q.end_byte());
    }
    ensure!(old[a..] == src[b..], "edit outside Go function body");
    Ok(changed)
}

#[derive(Default)]
struct References {
    callers: HashMap<String, HashSet<String>>,
    tests: HashMap<String, Vec<(String, bool)>>,
    pending: Vec<String>,
    broad: HashSet<String>,
}

fn test_name(name: &str) -> bool {
    name.strip_prefix("Test").is_some_and(|s| !s.starts_with(char::is_lowercase))
}

fn constrained(path: &str, src: &str) -> bool {
    let stem = path.trim_end_matches("_test.go").rsplit('/').next().unwrap_or_default();
    let platform = "aix android darwin dragonfly freebsd hurd illumos ios js linux netbsd openbsd plan9 solaris wasip1 windows zos 386 amd64 arm arm64 loong64 mips mipsle mips64 mips64le ppc64 ppc64le riscv64 s390x wasm";
    stem.rsplit_once('_').is_some_and(|(_, last)| platform.split_whitespace().any(|s| s == last))
        || src.contains("//go:build")
        || src.contains("// +build")
}

impl References {
    fn file(&mut self, parser: &mut Parser, path: &str, src: &str, old: Option<&str>) -> Result<()> {
        let tree = parse(parser, src)?;
        let funcs = functions(&tree);
        let edited = match old {
            Some(before) => changes(parser, before, src, &funcs)?,
            None => HashSet::new(),
        };
        let test_file = path.ends_with("_test.go");
        let tagged = test_file && constrained(path, src);
        for f in funcs {
            let name = &src[f.child_by_field_name("name").context("unnamed function")?.byte_range()];
            if edited.contains(&f.id()) {
                self.pending.push(name.into());
            }
            // -run also accepts fuzz seeds and runnable examples. Keep them
            // when reached, but never rely on them as the sole evidence of a test.
            if f.kind() == "function_declaration"
                && test_file
                && (test_name(name) || name.starts_with("Example") || name.starts_with("Fuzz"))
            {
                let pkg = path.rsplit_once('/').map_or(".".to_owned(), |(dir, _)| format!("./{dir}"));
                self.tests.entry(name.into()).or_default().push((pkg, tagged));
            }
            // Go can call protocol methods without a selector in the caller
            // (fmt, encoding, io, sort, ...). Widen to uses of their type.
            if let Some(receiver) = f.child_by_field_name("receiver") {
                if matches!(
                    name,
                    "String"
                        | "GoString"
                        | "Error"
                        | "Format"
                        | "Is"
                        | "As"
                        | "Unwrap"
                        | "Read"
                        | "Write"
                        | "Close"
                        | "ReadFrom"
                        | "WriteTo"
                        | "Len"
                        | "Less"
                        | "Swap"
                        | "ServeHTTP"
                        | "Scan"
                        | "Value"
                        | "GobEncode"
                        | "GobDecode"
                ) || name.starts_with("Marshal")
                    || name.starts_with("Unmarshal")
                {
                    let ty = receiver.named_child(0).and_then(|p| p.child_by_field_name("type")).context("unknown receiver")?;
                    let owner = src[ty.byte_range()].trim_start_matches('*').split('[').next().unwrap_or_default();
                    self.callers.entry(name.into()).or_default().insert(owner.into());
                }
            }
            if let Some(body) = f.child_by_field_name("body") {
                self.references(body, src, &[name]);
            }
        }
        let root = tree.root_node();
        for decl in root.named_children(&mut root.walk()).filter(|n| n.kind() == "var_declaration") {
            let mut stack = vec![decl];
            while let Some(spec) = stack.pop() {
                if spec.kind() != "var_spec" {
                    stack.extend(spec.named_children(&mut spec.walk()));
                } else if let Some(value) = spec.child_by_field_name("value") {
                    let names: Vec<_> = spec.children_by_field_name("name", &mut spec.walk()).map(|n| &src[n.byte_range()]).collect();
                    // An eager initializer can affect every test, unlike
                    // just storing a function for later invocation.
                    if self.references(value, src, &names) {
                        self.broad.extend(names.into_iter().map(str::to_owned));
                    }
                }
            }
        }
        Ok(())
    }

    fn references(&mut self, root: Node, src: &str, owners: &[&str]) -> bool {
        let mut eager = false;
        let mut stack = vec![root];
        while let Some(n) = stack.pop() {
            eager |= n.kind() == "call_expression";
            if matches!(n.kind(), "identifier" | "field_identifier" | "type_identifier") {
                let key = &src[n.byte_range()];
                if key != "_" {
                    let set = self.callers.entry(key.into()).or_default();
                    for owner in owners {
                        set.insert((*owner).into());
                    }
                }
            } else {
                stack.extend(n.named_children(&mut n.walk()));
            }
        }
        eager
    }

    fn selection(mut self) -> Result<Vec<String>> {
        let mut seen = HashSet::new();
        let mut names = BTreeSet::new();
        let mut packages = BTreeSet::new();
        let mut unique = HashSet::new();
        while let Some(key) = self.pending.pop() {
            if !seen.insert(key.clone()) {
                continue;
            }
            ensure!(!self.broad.contains(&key), "package initializer");
            ensure!(!matches!(key.as_str(), "init" | "TestMain" | "_"), "package-wide initialization");
            if let Some(entries) = self.tests.get(&key) {
                for (pkg, tagged) in entries {
                    ensure!(!tagged, "build-constrained test");
                    ensure!(
                        pkg.bytes().all(|c| c.is_ascii_alphanumeric() || b"./-_".contains(&c)) && !pkg.contains("..."),
                        "unsupported package path"
                    );
                    ensure!(unique.insert((pkg, key.clone())), "ambiguous test name");
                    packages.insert(pkg.clone());
                }
                names.insert(key.clone());
            }
            if let Some(callers) = self.callers.remove(&key) {
                self.pending.extend(callers);
            }
        }
        ensure!(names.iter().any(|name| test_name(name)), "no named test resolved");
        let pattern = format!("^({})$", names.into_iter().collect::<Vec<_>>().join("|"));
        ensure!(pattern.len() + packages.iter().map(|p| p.len() + 1).sum::<usize>() < 24000, "test command too long");
        let mut args = vec!["-run".into(), pattern];
        args.extend(packages);
        Ok(args)
    }
}
