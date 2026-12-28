mod dblive;
mod edit;
mod hook;
mod mcp;
mod oracle;
mod query_cmd;
mod registry;
use query_cmd::query_cmd;
mod roots;
mod serve;
mod setup;
#[cfg(unix)]
mod shared;
mod tools;
mod workspace;

use anyhow::{bail, Result};
use repomap_core::{BuildOptions, Index};
use serde_json::{json, Value};
use std::io::IsTerminal;
use std::path::PathBuf;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = "repomap — a map of your codebase for you and your AI agent

Usage: repomap <command> [options]

Commands:
  setup                 Add repomap to Claude Code, Codex, Cursor, VS Code, Claude Desktop, Windsurf
                        (--claude-hooks enables Grep/Glob, --harness prints lifecycle commands)
  serve [dir]           Open the interactive graph UI in your browser (alias: ui)
                        (--host 0.0.0.0 requires a token: --token/REPOMAP_TOKEN, or one is generated)
  export [dir]          Write a self-contained HTML map (--out repomap.html) or --json
  map [dir]             Modules, central files, key symbols (--focus <dir> to zoom in, --tokens N to cap the size)
  search <query>        Hybrid code search
  context --query TASK  Change brief (--tokens N, --seen anchors.json)
  context --live --query TASK  Ranked hits (--limit 10; --buffer RELPATH reads complete UTF-8 source from stdin)
  context <target>      Code, callers, callees, tests for a symbol or file
  trace <from> [to]     Call path between two symbols, or a call tree (--callers)
  impact [target...]    Blast radius of a change (--changed for a structural gate, --tests-only for test paths)
  impact --go-tests     Advisory native Go test commands as JSON for edits since --base (default HEAD)
  impact --oracle       Exact symbol impact as JSON: pass path:line#name or --batch for one target per stdin line
                        Add --sites for direct reference lines instead
  edit                  Preview JSON replacement on stdin (--apply writes on Unix)
  db [table]            Database map: tables, keys, indexes and the code that queries them
                        (repo schema files, or live read-only via --url-env DATABASE_URL;
                        --serve / --out map.html for the graph)
  score [dir]           Agent-readiness score (0-100) with fixes and a README badge
                        (--update-readme README.md, --min 70 to fail CI below a score,
                        --badge-style static to write a self-hosted .github/agent-ready.svg)
  index [dir]           Build the index (--snapshot DIR publishes an immutable base)
  model                 Download the embedding model now (33 MB, once) and show where it is.
                        REPOMAP_EMBED=0 keeps search keyword-only
  share                 Serve one repo over a private Unix socket (--root DIR --socket FILE)
  mcp --socket FILE     Connect stdio to that shared server instead of indexing here
  mcp                   Run the MCP server on stdio (default when stdin is not a terminal)
  version               Print the version

Common options:
  -C, --root <dir>      Repository root (default: current directory)
  --include-fixtures    Index huge fixture trees (tests/cases, testdata, fixtures, __fixtures__,
                        __snapshots__ with 1000+ files, under 10% named like tests), which are deferred by default; also REPOMAP_INCLUDE_FIXTURES=1. A target
                        or --path inside one indexes it on demand.
  --workspace <roots>   Several repository roots (comma-separated, or a repomap.workspace.toml)
  --json                Machine-readable output

Targets: path/to/file.ts, file.ts:42, Class.method, Class::method, or a name.
Docs: https://sylphxai.github.io/repomap/";

struct Args {
    positional: Vec<String>,
    flags: std::collections::HashMap<String, String>,
}

impl Args {
    fn parse(raw: Vec<String>) -> Args {
        let mut positional = Vec::new();
        let mut flags = std::collections::HashMap::new();
        let mut it = raw.into_iter();
        while let Some(a) = it.next() {
            if a == "--" {
                positional.extend(it);
                break;
            }
            if let Some(name) = a.strip_prefix("--").or_else(|| a.strip_prefix('-').filter(|n| n.len() == 1)) {
                if let Some((k, v)) = name.split_once('=') {
                    flags.insert(k.to_string(), v.to_string());
                } else if Self::takes_value(name) {
                    let v = it.next().unwrap_or_default();
                    flags.insert(name.to_string(), v);
                } else {
                    flags.insert(name.to_string(), "true".into());
                }
            } else {
                positional.push(a);
            }
        }
        Args { positional, flags }
    }
    fn takes_value(name: &str) -> bool {
        matches!(name, "badge-style" | "badge-file" | "token" | "update-readme" | "min" | "url" | "url-env" | "table")
            || matches!(name, "root" | "C" | "focus" | "limit" | "tokens" | "path" | "kind" | "depth" | "base")
            || matches!(name, "port" | "host" | "socket" | "out" | "json-out" | "client" | "code-lines")
            || matches!(name, "query" | "buffer" | "seen" | "snapshot" | "command" | "workspace")
    }
    fn flag(&self, k: &str) -> Option<&str> {
        self.flags.get(k).map(|s| s.as_str())
    }
    fn on(&self, k: &str) -> bool {
        self.flags.get(k).is_some_and(|v| v != "false")
    }
    fn num(&self, k: &str) -> Option<usize> {
        self.flag(k).and_then(|v| v.parse().ok())
    }
    fn root(&self) -> PathBuf {
        self.flag("root")
            .or_else(|| self.flag("C"))
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
    }
    /// Root from `--root` or the first positional directory argument.
    fn root_or_pos(&self, pos: usize) -> PathBuf {
        if self.flag("root").is_some() || self.flag("C").is_some() {
            return self.root();
        }
        self.positional.get(pos).map(PathBuf::from).unwrap_or_else(|| self.root())
    }
}

#[test]
fn separator_keeps_flag_shaped_search_terms_literal() {
    let args = Args::parse(["--json=false", "--", "--json", "-C", "x", "--root=y", "--", "-"].map(String::from).into());
    assert_eq!(args.positional, ["--json", "-C", "x", "--root=y", "--", "-"]);
    assert_eq!(args.flags.len(), 1);
    assert!(!args.on("json"));
}

fn main() {
    if let Err(e) = run() {
        eprintln!("repomap: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.is_empty() {
        if std::io::stdin().is_terminal() {
            println!("{HELP}");
            return Ok(());
        }
        std::thread::spawn(repomap_core::semantic::ensure);
        return mcp::serve(None);
    }
    // Legacy launches (`npx @sylphx/locus --root=/repo`) start with a flag:
    // treat them as the MCP server.
    if raw[0].starts_with('-') && !matches!(raw[0].as_str(), "-h" | "--help" | "-V" | "--version") {
        raw.insert(0, "mcp".into());
    }
    let cmd = raw.remove(0);
    if cmd == "licence" || cmd == "license" {
        // repomap Team ended: every capability is free and needs no licence.
        println!("repomap needs no licence: every capability, the multi-repository workspace included, is free under MIT.");
        return Ok(());
    }
    match cmd.as_str() {
        "version" | "--version" | "-V" | "help" | "--help" | "-h" if !raw.is_empty() => {
            bail!("{cmd} takes no arguments");
        }
        "tools" if !raw.is_empty() && (raw.len() != 1 || !matches!(raw[0].as_str(), "--json" | "--json=true" | "--json=false")) => {
            bail!("usage: repomap tools [--json]");
        }
        _ => {}
    }
    let args = Args::parse(raw);
    if args.flag("root").is_some() && args.flag("C").is_some() {
        bail!("choose either -C or --root");
    }
    if args.flag("go-tests").is_some() {
        if cmd != "impact"
            || !args.positional.is_empty()
            || (args.flag("root").is_some() && args.flag("C").is_some())
            || !args.flags.iter().all(|(k, v)| match k.as_str() {
                "go-tests" | "json" => v == "true",
                "C" | "root" | "base" => !v.is_empty(),
                _ => false,
            })
        {
            bail!("usage: repomap impact --go-tests [-C MODULE_ROOT] [--base REF] [--json]");
        }
        println!("{}", repomap_core::graph::go_tests::plan(&args.root(), args.flag("base").unwrap_or("HEAD")));
        return Ok(());
    }
    if ["oracle", "batch", "sites"].iter().any(|k| args.flag(k).is_some()) {
        return oracle::run(&cmd, &args);
    }
    if args.on("include-fixtures") {
        // Read by `BuildOptions::default()`, so every command and the MCP server see it.
        std::env::set_var("REPOMAP_INCLUDE_FIXTURES", "1");
    }
    if cmd == "share" || cmd == "mcp" && args.on("socket") {
        #[cfg(unix)]
        return shared::run(&cmd, &args);
        #[cfg(not(unix))]
        bail!("shared sockets require Unix");
    }
    // Commands that search fetch the embedding model on first use. The MCP
    // server answers at once and picks the model up when it has arrived.
    match cmd.as_str() {
        "mcp" => {
            std::thread::spawn(repomap_core::semantic::ensure);
        }
        "context" if args.on("live") => {
            repomap_core::semantic::ensure();
        }
        "serve" | "ui" | "index" | "search" => {
            repomap_core::semantic::ensure();
        }
        _ => {}
    }
    let counts_as_run = matches!(cmd.as_str(), "map" | "search" | "context" | "trace" | "impact" | "index" | "score" | "db" | "export")
        && !args.on("json")
        && !args.on("serve");
    let result = match cmd.as_str() {
        "mcp" => mcp::serve(args.flag("root").or_else(|| args.flag("C")).map(PathBuf::from)),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        "version" | "--version" | "-V" => {
            println!("repomap {VERSION}");
            Ok(())
        }
        "setup" => setup::run(&args.flags),
        "hook" => {
            hook::run();
            Ok(())
        }
        "serve" | "ui" => serve::run(
            &args.root_or_pos(0),
            args.flag("host").unwrap_or("127.0.0.1"),
            args.num("port").unwrap_or(7878) as u16,
            !args.on("no-open"),
            args.flag("token").map(String::from).or_else(|| std::env::var("REPOMAP_TOKEN").ok()),
        ),
        "export" => export(&args),
        "index" => index_cmd(&args),
        "map" | "search" | "context" | "trace" | "impact" => query_cmd(&cmd, &args),
        "edit" => edit::run(&args),
        "db" => db_cmd(&args),
        "tools" => {
            if args.on("json") {
                println!("{}", serde_json::to_string_pretty(&tools::definitions())?);
            } else {
                print!("{}", tools::markdown());
            }
            Ok(())
        }
        "score" => score_cmd(&args),
        "model" => {
            let spec = repomap_core::semantic::SPEC;
            if !repomap_core::semantic::enabled() {
                println!("Embeddings are off (REPOMAP_EMBED=0): search is keyword-only.");
            } else if repomap_core::semantic::ensure() {
                println!("{} ready in {}", spec.id, mcp_kit::embed::models_dir().join(spec.id).display());
            } else {
                bail!("the embedding model is not available; search stays keyword-only");
            }
            Ok(())
        }
        other => bail!("unknown command `{other}`. Run `repomap help`."),
    };
    if result.is_ok() && counts_as_run {
        mcp_kit::star_hint::after_success(
            "Enjoying repomap? A GitHub star helps others find it: https://github.com/SylphxAI/repomap",
            "REPOMAP_NO_STAR_HINT",
            &repomap_core::index::cache_root(),
            false,
        );
    }
    result
}

fn index_cmd(args: &Args) -> Result<()> {
    let root = args.root_or_pos(0);
    let idx = Index::build(&root, &BuildOptions { use_cache: !args.on("no-cache"), ..Default::default() })?;
    let snapshot = if let Some(dir) = args.flag("snapshot") {
        if args.on("no-cache") || std::env::var_os("REPOMAP_BASE").is_some() || dir.is_empty() {
            bail!("--snapshot DIR requires a local cached build");
        }
        let path = idx.publish_base(std::path::Path::new(dir))?;
        if !args.on("json") {
            println!("Snapshot: {}", path.display());
        }
        Some(path)
    } else {
        None
    };
    let s = &idx.stats;
    let v = json!({
        "snapshot":snapshot,
        "root": idx.root.display().to_string(),
        "files": idx.files.len(),
        "code_files": idx.code_files().count(),
        "symbols": idx.symbols.len(),
        "call_edges": idx.sym_edges.len(),
        "file_edges": idx.file_edges.len(),
        "chunks": idx.bm25.chunks.len(),
        "terms": idx.bm25.terms(),
        "model": repomap_core::semantic::model_id(),
        "communities": idx.communities.len(),
        "deferred_fixture_files": idx.deferred.iter().map(|d| d.files).sum::<usize>(),
        "deferred_fixture_dirs": idx.deferred,
        "parsed": s.files_parsed,
        "cached": s.files_cached,
        "walk_ms": s.walk_ms,
        "parse_ms": s.parse_ms,
        "graph_ms": s.graph_ms,
        "reused_ranking": s.reused_ranking,
        "reused_graph_rows": s.reused_graph_rows,
        "relinked_graph_rows": s.relinked_graph_rows,
        "total_ms": s.total_ms,
    });
    if args.on("json") {
        println!("{}", serde_json::to_string_pretty(&v)?);
    } else {
        println!(
            "Indexed {} files ({} code) in {} ms: {} symbols, {} call edges, {} file edges, {} modules, {} chunks. Parsed {}, cached {}. Search: {}.",
            v["files"], v["code_files"], s.total_ms, v["symbols"], v["call_edges"], v["file_edges"], v["communities"], v["chunks"], s.files_parsed, s.files_cached,
            match repomap_core::semantic::model_id() {
                "" => "keywords only (REPOMAP_EMBED=0 or no model)".to_string(),
                id => format!("keywords + embeddings ({id})"),
            }
        );
        if let Some(note) = repomap_core::query::deferred_note(&idx.deferred) {
            println!("{note}");
        }
    }
    Ok(())
}

fn export(args: &Args) -> Result<()> {
    let root = args.root_or_pos(0);
    let idx = Index::build(&root, &BuildOptions::default())?;
    let data = idx.graph_json(&Default::default(), VERSION);
    if let Some(path) = args.flag("json-out").or_else(|| if args.on("json") { Some("repomap.json") } else { None }) {
        std::fs::write(path, serde_json::to_vec(&data)?)?;
        eprintln!("Wrote {path}");
        return Ok(());
    }
    let out = args.flag("out").or_else(|| args.flag("html").filter(|v| *v != "true")).unwrap_or("repomap.html");
    std::fs::write(out, serve::static_html(&data))?;
    eprintln!(
        "Wrote {out} ({} files, {} symbols). Open it in a browser or publish it anywhere.",
        data["stats"]["code_files"], data["stats"]["symbols"]
    );
    Ok(())
}

fn db_cmd(args: &Args) -> Result<()> {
    let root = args.root();
    let idx = Index::build(&root, &BuildOptions::default())?;
    let url = match (args.flag("url"), args.flag("url-env")) {
        (Some(_), _) => bail!("use --url-env for live inspection"),
        (None, Some(var)) => Some(std::env::var(var).map_err(|_| anyhow::anyhow!("environment variable `{var}` is not set"))?),
        _ => None,
    };
    let schema = tools::db_schema(&idx, url.as_deref())?;
    let table = args.flag("table").or_else(|| args.positional.first().map(|s| s.as_str()));
    if args.flag("out").is_some() || args.on("serve") {
        let data = schema.graph_json(
            &idx.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            VERSION,
            idx.git.remote_web.as_deref(),
            idx.git.commit.as_deref(),
        );
        let html = serve::static_html(&data);
        if let Some(out) = args.flag("out") {
            std::fs::write(out, &html)?;
            eprintln!("Wrote {out} ({} tables)", schema.tables.len());
        }
        if args.on("serve") {
            return serve::serve_static(
                &html,
                args.flag("host").unwrap_or("127.0.0.1"),
                args.num("port").unwrap_or(7879) as u16,
                !args.on("no-open"),
                args.flag("token").map(String::from).or_else(|| std::env::var("REPOMAP_TOKEN").ok()),
            );
        }
        return Ok(());
    }
    if args.on("json") {
        let v = match table.and_then(|t| schema.table(t)) {
            Some(t) => serde_json::to_value(t)?,
            None => serde_json::to_value(&schema)?,
        };
        println!("{}", serde_json::to_string_pretty(&v)?);
    } else {
        print!("{}", schema.text(table));
    }
    Ok(())
}

fn score_cmd(args: &Args) -> Result<()> {
    let root = args.root_or_pos(0);
    // Score measures the whole repository, including fixture trees.
    let idx = Index::build(&root, &BuildOptions { include_fixtures: true, ..Default::default() })?;
    let score = idx.agent_score();
    if args.on("json") {
        println!("{}", serde_json::to_string_pretty(&score)?);
    } else {
        print!("{}", score.text());
    }
    // --badge-style static: a committed SVG instead of the mark.sylphx.com image.
    let mut markdown = score.badge_markdown.clone();
    if args.flag("badge-style") == Some("static") {
        let file = args.flag("badge-file").unwrap_or(".github/agent-ready.svg");
        let path = idx.root.join(file);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, repomap_core::score::badge_svg(score.score))?;
        markdown = repomap_core::score::badge_markdown(score.score, file);
        eprintln!("Wrote {file}\n{markdown}");
    }
    if let Some(readme) = args.flag("update-readme") {
        let path = idx.root.join(readme);
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        match repomap_core::score::update_badge(&text, &markdown, args.on("insert")) {
            Some(new) if new != text => {
                std::fs::write(&path, new)?;
                eprintln!("Updated the agent-ready badge in {readme}");
            }
            Some(_) => eprintln!("{readme}: badge already up to date"),
            None => eprintln!("{readme}: no agent-ready badge found (add --insert to place one under the title)"),
        }
    }
    if let Some(min) = args.num("min") {
        if (score.score as usize) < min {
            bail!("agent-readiness {} is below the minimum {min}", score.score);
        }
    }
    Ok(())
}
