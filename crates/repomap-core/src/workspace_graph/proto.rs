//! Contract links are evidence about files, never inferred RPC calls.
//! Only paths relative to an indexed repository root are considered. There
//! is no implicit proto_path, basename search or network resolution.

use super::*;

pub(super) const KIND: &str = "proto";
pub(super) struct Protobuf;

impl IdentitySource for Protobuf {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn published(&self, member: &Member) -> Vec<Published> {
        self.identities(member).0
    }

    fn consumed(&self, member: &Member) -> Vec<Consumed> {
        self.identities(member).1
    }

    fn identities(&self, member: &Member) -> (Vec<Published>, Vec<Consumed>) {
        let mut published = Vec::new();
        let mut consumed = Vec::new();
        for (i, f) in member.index.files.iter().enumerate() {
            if !f.path.ends_with(".proto") || !valid_path(&f.path) {
                continue;
            }
            let Ok(source) = std::fs::read_to_string(member.root.join(&f.path)) else { continue };
            let publish = |key| Published { kind: KIND.into(), key, dir: f.path.clone() };
            published.push(publish(f.path.clone()));
            for statement in statements(&source) {
                match statement.as_slice() {
                    [Word("import"), Quoted(path)] | [Word("import"), Word("public" | "weak"), Quoted(path)]
                        if valid_path(path) && path.ends_with(".proto") =>
                    {
                        consumed.push(Consumed { file: i as u32, candidates: vec![((*path).to_string(), None)] });
                    }
                    [Word("option"), Word("go_package"), Equal, Quoted(value)] => {
                        let path = value.split(';').next().unwrap_or_default();
                        if go_path(path) {
                            published.push(publish(format!("go:{path}")));
                        }
                    }
                    _ => {}
                }
            }
        }
        (published, consumed)
    }
}

fn valid_path(s: &str) -> bool {
    !s.contains(['\\', ':']) && !s.chars().any(char::is_control) && s.split('/').all(|p| !matches!(p, "" | "." | ".."))
}

fn go_path(s: &str) -> bool {
    s.split_once('/').is_some_and(|(host, _)| host.contains('.')) && valid_path(s) && !s.contains(char::is_whitespace)
}

enum Token<'a> {
    Word(&'a str),
    Quoted(&'a str),
    Equal,
    Other,
}
use Token::*;

/// Top-level, semicolon-terminated declarations. Don't see imports inside
/// comments, option strings, messages or custom option bodies. Escaped
/// literals are deliberately unsupported rather than interpreted as paths.
fn statements(mut s: &str) -> impl Iterator<Item = Vec<Token<'_>>> {
    let mut depth = 0usize;
    std::iter::from_fn(move || {
        let mut tokens = Vec::new();
        loop {
            s = s.trim_start();
            let token = match *s.as_bytes().first()? {
                b'/' if s.starts_with("//") => {
                    s = s.split_once('\n')?.1;
                    continue;
                }
                b'/' if s.starts_with("/*") => {
                    s = s.split_once("*/")?.1;
                    continue;
                }
                b'{' => {
                    depth += 1;
                    tokens.clear();
                    s = &s[1..];
                    continue;
                }
                b'}' => {
                    depth = depth.checked_sub(1)?;
                    s = &s[1..];
                    continue;
                }
                b';' if depth == 0 => {
                    s = &s[1..];
                    return Some(tokens);
                }
                quote @ (b'"' | b'\'') => {
                    let text = &s[1..];
                    let mut escaped = false;
                    let end = text.as_bytes().iter().position(|&c| {
                        let done = !escaped && c == quote;
                        escaped = c == b'\\' && !escaped;
                        done
                    })?;
                    s = &text[end + 1..];
                    if text[..end].contains('\\') {
                        Other
                    } else {
                        Quoted(&text[..end])
                    }
                }
                b'=' => {
                    s = &s[1..];
                    Equal
                }
                c if c.is_ascii_alphabetic() || c == b'_' => {
                    let len = s.bytes().take_while(|c| c.is_ascii_alphanumeric() || *c == b'_').count();
                    let (word, rest) = s.split_at(len);
                    s = rest;
                    Word(word)
                }
                _ => {
                    s = &s[s.chars().next()?.len_utf8()..];
                    Other
                }
            };
            if depth == 0 && tokens.len() < 5 {
                tokens.push(token);
            }
        }
    })
}

/// Contracts are appended after the ordinary directory packages. Several
/// protos in one repo may jointly own a go_package. Both directions of the
/// join use the same exact file set, including files with no language parser.
#[derive(Default)]
pub(super) struct Contracts {
    pub(super) start: usize,
    files: Vec<Vec<u32>>,
    owners: HashMap<Node, Vec<usize>>,
}

impl Contracts {
    pub(super) fn link(scans: &[Scan], members: &[Member], packages: &mut Vec<Package>, ids: &mut HashMap<String, usize>) -> Self {
        let mut out = Self { start: packages.len(), ..Default::default() };
        let mut owners: BTreeMap<(&str, &str), (usize, Vec<u32>)> = BTreeMap::new();
        for (repo, scan) in scans.iter().enumerate() {
            for p in scan.published.iter().filter(|p| matches!(p.kind.as_str(), KIND | literals::KIND)) {
                let Some(&file) = members[repo].index.path_ix.get(&p.dir) else { continue };
                let (owner, files) = owners.entry((&p.kind, &p.key)).or_insert_with(|| (repo, Vec::new()));
                if *owner != repo {
                    // Do not guess which repo owns duplicate contracts.
                    *owner = usize::MAX;
                } else if files.last() != Some(&file) {
                    files.push(file);
                }
            }
        }
        for ((kind, key), (repo, files)) in owners {
            if repo == usize::MAX {
                continue;
            }
            let id = packages.len();
            if !key.starts_with("go:") {
                ids.insert(format!("{kind}\u{0}{key}"), id);
            }
            for &f in &files {
                out.owners.entry((repo, f)).or_default().push(id);
            }
            let path = &members[repo].index.files[files[0] as usize].path;
            let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
            packages.push(Package { kind: kind.into(), key: key.to_owned(), repo, dir: dir.to_owned() });
            out.files.push(files);
        }
        out
    }

    /// Go imports are already indexed. Probe them only if a proto actually
    /// declares a go_package, without retaining a second copy of every import.
    pub(super) fn go_edges(&self, members: &[Member], packages: &[Package], edges: &mut Vec<CrossEdge>) {
        let names: HashMap<&str, usize> =
            packages.iter().enumerate().skip(self.start).filter_map(|(i, p)| p.key.strip_prefix("go:").map(|path| (path, i))).collect();
        if names.is_empty() {
            return;
        }
        let mut seen = HashSet::new();
        for (from_repo, m) in members.iter().enumerate() {
            for (file, _) in m.index.files.iter().enumerate().filter(|(_, f)| f.lang == Some(Lang::Go)) {
                seen.clear();
                for path in &m.index.imports_raw[file] {
                    let Some(&package) = names.get(path.as_str()) else { continue };
                    if packages[package].repo != from_repo && seen.insert(package) {
                        edges.push(CrossEdge { from_repo, from_file: file as u32, package, sub: None });
                    }
                }
            }
        }
    }

    pub(super) fn files(&self, pkg: usize) -> Option<&Vec<u32>> {
        self.files.get(pkg.checked_sub(self.start)?)
    }

    pub(super) fn packages(&self, node: Node) -> impl Iterator<Item = &usize> {
        self.owners.get(&node).into_iter().flatten()
    }
}
