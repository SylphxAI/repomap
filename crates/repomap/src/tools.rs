//! Tool dispatch shared by the MCP server and the HTTP API.

use crate::workspace::Workspace;
use repomap_core::query::Direction;
use repomap_core::{ContextOptions, ImpactOptions, MapOptions, SearchOptions, TraceOptions};
use serde_json::{json, Value};

pub fn canonical(name: &str) -> Option<&'static str> {
    DOCS.iter().find_map(|&(tool, _, _)| (name == tool).then_some(tool))
}

pub use crate::registry::{definitions, markdown, DOCS};

fn s<'a>(a: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| a.get(*k).and_then(|v| v.as_str())).filter(|v| !v.is_empty())
}

fn n(a: &Value, keys: &[&str]) -> Option<usize> {
    keys.iter().find_map(|k| a.get(*k).and_then(|v| v.as_u64())).map(|v| v as usize)
}

fn strings(a: &Value, keys: &[&str]) -> Vec<String> {
    for k in keys {
        match a.get(*k) {
            Some(Value::String(v)) if !v.is_empty() => return vec![v.clone()],
            Some(Value::Array(v)) => {
                let out: Vec<String> = v.iter().filter_map(|x| x.as_str().map(String::from)).collect();
                if !out.is_empty() {
                    return out;
                }
            }
            _ => {}
        }
    }
    Vec::new()
}

pub struct Output {
    pub text: String,
    pub json: Value,
}

/// MCP returns one representation. Keep the full output for CLI, HTTP
/// and workspace joins, where callers can inspect either field.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SearchRender {
    Both,
    Text,
    Json,
}

impl SearchRender {
    pub(crate) fn mcp(args: &Value) -> Self {
        if args["format"] == "json" {
            Self::Json
        } else {
            Self::Text
        }
    }
}

/// Run a tool. `root` must already be resolved. A request that names more than
/// one workspace root is answered over the joined workspace.
pub fn call(ws: &Workspace, name: &str, args: &Value, root: &std::path::Path) -> Result<Output, String> {
    call_for(ws, name, args, root, SearchRender::Both)
}

pub(crate) fn call_for(ws: &Workspace, name: &str, args: &Value, root: &std::path::Path, render: SearchRender) -> Result<Output, String> {
    // A live base is always one repository. Don't discover workspace files or
    // build a joined graph behind the editor's back on every keystroke.
    if live_request(name, args) {
        return call_root(ws, name, args, root, render);
    }
    let roots = crate::roots::named_roots(args, root);
    if roots.len() < 2 {
        return call_root(ws, name, args, root, render);
    }
    let tool = canonical(name).unwrap_or(name);
    crate::roots::join(
        &roots,
        tool,
        args,
        || call_root(ws, name, args, root, SearchRender::Both),
        // The free workspace's indexes, so a join does not index a root twice.
        || roots.iter().filter_map(|r| Some((r.canonicalize().ok()?, ws.get(r).ok()?))).collect(),
        // A database is not one graph: `db` answers once per root.
        || (tool == "db").then(|| db_per_root(ws, args, &roots)),
    )
}

/// `db` over a workspace: one answer per root, never a merged schema. Without
/// a URL each repo's own schema (its migrations and models) is shown with the
/// code that queries it, because separate repos usually mean separate
/// databases. With `url_env` the one live database is shown to each
/// repo, so the answer says which repo's code queries each table.
fn db_per_root(ws: &Workspace, args: &Value, roots: &[std::path::PathBuf]) -> Result<Output, String> {
    let url = match (s(args, &["url"]), s(args, &["url_env"])) {
        (Some(_), _) => return Err("use url_env for live inspection".into()),
        (None, Some(var)) => Some(std::env::var(var).map_err(|_| format!("environment variable `{var}` is not set"))?),
        _ => None,
    };
    let table = s(args, &["table"]);
    let mut text = format!(
        "# db across {} repos\n\n{}\n",
        roots.len(),
        if url.is_some() {
            "One live database, shown once per repo: each section lists the code in that repo that queries each table."
        } else {
            "No `url_env` given, so each repo's own schema is shown; repos are not assumed to share a database."
        }
    );
    let mut repos = serde_json::Map::new();
    for r in roots {
        let mut name = r.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| r.display().to_string());
        if repos.contains_key(&name) {
            name = r.display().to_string();
        }
        let index = ws.get(r).map_err(|e| format!("indexing {} failed: {e}", r.display()))?;
        let schema = db_schema(&index, url.as_deref()).map_err(|e| format!("{name}: {e}"))?;
        let json = match table.and_then(|t| schema.table(t)) {
            Some(t) => serde_json::to_value(t).unwrap_or(Value::Null),
            None => serde_json::to_value(&schema).unwrap_or(Value::Null),
        };
        text.push_str(&format!("\n## Repo {name}\n\n{}", schema.text(table)));
        if !text.ends_with('\n') {
            text.push('\n');
        }
        repos.insert(name, json);
    }
    Ok(Output { text, json: serde_json::json!({ "repos": repos }) })
}

fn live_request(name: &str, args: &Value) -> bool {
    name == "context" && (args.get("live").is_some_and(|v| v.as_bool() != Some(false)) || args.get("buffer").is_some())
}

/// Check before reading stdin or building a base. The index uses `/` on every platform.
pub(crate) fn valid_buffer_path(path: &str) -> bool {
    !path.contains(['\0', '\\']) && path.as_bytes().get(1) != Some(&b':') && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn live_context(ws: &Workspace, root: &std::path::Path, args: &Value, render: SearchRender) -> Result<Output, String> {
    if args["live"] != true {
        return Err("live context requires `live: true`".into());
    }
    let query = s(args, &["query"]).filter(|q| !q.trim().is_empty()).ok_or("live context requires a query")?;
    if ["target", "workspace", "seen", "tokens"].iter().any(|k| args.get(*k).is_some()) {
        return Err("live context uses query and a single root, not target, workspace, seen or tokens".into());
    }
    let limit = match args.get("limit") {
        None => 10,
        Some(v) => v.as_u64().filter(|n| (1..=100).contains(n)).ok_or("expected limit in 1..=100")? as usize,
    };
    let buffer = match args.get("buffer") {
        None => None,
        Some(b) => {
            let path = s(b, &["path"]).filter(|p| valid_buffer_path(p)).ok_or("expected repository-relative buffer.path")?;
            let source = b["source"].as_str().ok_or("expected complete UTF-8 buffer.source")?;
            Some((path, source))
        }
    };
    let result = ws.live(root, query, limit, buffer).map_err(|e| e.to_string())?;
    let text = if render == SearchRender::Json { String::new() } else { result.text() };
    let json = if render == SearchRender::Text { Value::Null } else { serde_json::to_value(result).map_err(|e| e.to_string())? };
    Ok(Output { text, json })
}

/// Run a tool against one root.
pub(crate) fn call_root(ws: &Workspace, name: &str, args: &Value, root: &std::path::Path, render: SearchRender) -> Result<Output, String> {
    let tool = canonical(name).ok_or_else(|| format!("unknown tool `{name}`"))?;
    if live_request(tool, args) {
        return live_context(ws, root, args, render);
    }
    // A query that names a path inside a deferred fixture tree indexes it.
    let targets: Vec<String> = [
        "target",
        "targets",
        "symbol",
        "paths",
        "changed_paths",
        "files",
        "focus",
        "path",
        "scope",
        "from",
        "to",
        "file",
        "source",
        "start",
        "end",
        "node",
        "id",
    ]
    .iter()
    .flat_map(|k| strings(args, &[k]))
    .collect();
    // A post-edit gate must not race the OS watcher debounce.
    if name == "impact" && (args["changed"] == true || args.get("target").is_none()) || name == "context" && args.get("query").is_some() {
        ws.invalidate(root);
    }
    let load = || ws.get_with(root, &targets).map_err(|e| format!("indexing {} failed: {e}", root.display()));
    macro_rules! out {
        ($r:expr) => {{
            let r = $r;
            Ok(Output { text: r.text(), json: serde_json::to_value(&r).unwrap_or(Value::Null) })
        }};
    }
    if tool == "impact" {
        let opts = ImpactOptions { depth: n(args, &["depth", "max_depth"]).unwrap_or(3), limit: n(args, &["limit"]).unwrap_or(30) };
        let targets = strings(args, &["target", "targets", "symbol", "paths", "changed_paths", "files"]);
        let changed = args.get("changed").and_then(|v| v.as_bool()).unwrap_or(false)
            || args.get("use_git_diff").and_then(|v| v.as_bool()).unwrap_or(false);
        if (changed || targets.is_empty()) && args["tests_only"] == true {
            let tests = repomap_core::Index::changed_tests(root, s(args, &["base", "git_base"]), &opts, load)?;
            return Ok(Output { text: tests.iter().map(|p| format!("{p}\n")).collect(), json: json!(tests) });
        }
        let r = if changed || targets.is_empty() {
            repomap_core::Index::review_changed(root, s(args, &["base", "git_base"]), &opts, load)?
        } else {
            load()?.impact(&targets, &opts)?
        };
        return if args["tests_only"] == true {
            Ok(Output { text: r.tests.iter().map(|p| format!("{p}\n")).collect(), json: json!(r.tests) })
        } else {
            out!(r)
        };
    }
    let index = load()?;
    let index = &*index;
    match tool {
        "map" => {
            let focus = s(args, &["focus", "path", "scope"]).map(String::from);
            let limit = n(args, &["limit"]).unwrap_or(12);
            // With a token budget, build a generous map and let `fit_tokens` trim it by rank.
            match n(args, &["tokens", "max_tokens"]) {
                Some(t) => {
                    let mut m = index.map(&MapOptions { focus, limit: limit.max(500) });
                    m.fit_tokens(t);
                    out!(m)
                }
                None => out!(index.map(&MapOptions { focus, limit })),
            }
        }
        "search" => {
            let query = s(args, &["query", "q", "text"]).ok_or("`query` is required")?;
            let opts = SearchOptions {
                limit: n(args, &["limit"]).unwrap_or(10).clamp(1, 100),
                path: s(args, &["path", "path_filter"]).map(String::from),
                kind: s(args, &["kind"]).map(String::from),
                snippet_lines: if args.get("include_content").and_then(|v| v.as_bool()) == Some(false) { 0 } else { 4 },
                include_tests: args.get("include_tests").and_then(|v| v.as_bool()).unwrap_or(true),
            };
            // Keep the existing Value conversion for JSON, including the
            // numeric representation of f32 scores and object key order.
            let result = index.search(query, &opts);
            let text = if render == SearchRender::Json { String::new() } else { result.text() };
            let json = if render == SearchRender::Text { Value::Null } else { serde_json::to_value(result).unwrap_or(Value::Null) };
            Ok(Output { text, json })
        }
        "context" if args.get("query").is_some() => {
            if args.get("target").is_some() {
                return Err("provide either query or target".into());
            }
            let seen = serde_json::from_value::<Vec<repomap_core::surgery::Anchor>>(args.get("seen").cloned().unwrap_or(json!([])))
                .map_err(|_| "invalid seen anchors")?;
            out!(index.brief(
                s(args, &["query"]).ok_or("expected query")?,
                &seen,
                n(args, &["tokens"]).unwrap_or(1600),
                n(args, &["limit"]).unwrap_or(5)
            )?)
        }
        "context" => {
            let target = match (s(args, &["target", "symbol", "node", "focus", "id", "file"]), s(args, &["path"]), n(args, &["line"])) {
                (Some(t), _, _) => t.to_string(),
                (None, Some(p), Some(l)) => format!("{p}:{l}"),
                (None, Some(p), None) => p.to_string(),
                _ => return Err("`target` is required".into()),
            };
            let opts = ContextOptions { code_lines: n(args, &["code_lines"]).unwrap_or(60), limit: n(args, &["limit"]).unwrap_or(25) };
            out!(index.context(&target, &opts)?)
        }
        "trace" => {
            let from = s(args, &["from", "source", "start", "symbol", "node", "target"]).ok_or("`from` is required")?;
            let to =
                if s(args, &["from", "source", "start"]).is_some() { s(args, &["to", "target", "end"]) } else { s(args, &["to", "end"]) };
            let direction = match s(args, &["direction"]) {
                Some("callers") | Some("up") | Some("in") | Some("incoming") => Direction::Callers,
                _ => Direction::Callees,
            };
            let opts = TraceOptions { direction, depth: n(args, &["depth", "max_depth"]).unwrap_or(3) };
            out!(index.trace(from, to, &opts)?)
        }
        "db" => {
            let url = match (s(args, &["url"]), s(args, &["url_env"])) {
                (Some(_), _) => return Err("use url_env for live inspection".into()),
                (None, Some(var)) => Some(std::env::var(var).map_err(|_| format!("environment variable `{var}` is not set"))?),
                _ => None,
            };
            let schema = db_schema(index, url.as_deref()).map_err(|e| e.to_string())?;
            let table = s(args, &["table"]);
            let json = match table.and_then(|t| schema.table(t)) {
                Some(t) => serde_json::to_value(t).unwrap_or(Value::Null),
                None => serde_json::to_value(&schema).unwrap_or(Value::Null),
            };
            Ok(Output { text: schema.text(table), json })
        }
        _ => Err(format!("unknown tool `{name}`")),
    }
}

/// Live schema when a URL is given (with code names borrowed from the repo's
/// schema sources), otherwise the repo's own schema; then link tables to code.
pub fn db_schema(index: &repomap_core::Index, url: Option<&str>) -> anyhow::Result<repomap_core::db::DbSchema> {
    let from_repo = repomap_core::db::from_repo(index);
    let mut schema = match url {
        Some(u) => {
            let mut live = crate::dblive::introspect(u)?;
            for t in live.tables.iter_mut() {
                if let Some(st) = from_repo.table(&t.key()) {
                    t.aliases = st.aliases.clone();
                    t.source = format!("{} (defined in {})", t.source, st.source);
                }
            }
            live
        }
        None => from_repo,
    };
    repomap_core::db::link_code(index, &mut schema);
    Ok(schema)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_search_renders_only_the_requested_output() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        std::fs::write(root.join("a.py"), "def render_example(): pass\n").unwrap();
        let ws = Workspace::default();
        let args = json!({"query":"render_example", "format":"json", "workspace":[]});
        let both = call(&ws, "search", &args, root).unwrap();
        assert!(!both.text.is_empty() && !both.json["hits"].as_array().unwrap().is_empty());
        for format in [None, Some("text"), Some("json")] {
            let mut request = json!({"q":"render_example", "workspace":[]});
            if let Some(f) = format {
                request["format"] = json!(f);
            }
            let mode = SearchRender::mcp(&request);
            for run in [call_for, call_root] {
                let out = run(&ws, "search", &request, root, mode).unwrap();
                if format == Some("json") {
                    assert_eq!(out.json, both.json);
                    assert!(out.text.is_empty());
                } else {
                    assert_eq!(out.text, both.text);
                    assert!(out.json.is_null());
                }
            }
        }
    }

    #[test]
    fn every_tool_has_readme_docs() {
        assert_eq!(definitions().len(), 6);
        assert!(definitions().iter().all(|t| t["annotations"]["readOnlyHint"] == true));
        for removed in [
            "architecture_overview",
            "architecture_search",
            "architecture_path",
            "architecture_impact",
            "architecture_context_pack",
            "codebase_search",
            "edit",
        ] {
            assert!(canonical(removed).is_none());
        }

        for d in definitions() {
            let name = d["name"].as_str().unwrap();
            assert!(DOCS.iter().any(|x| x.0 == name), "tool `{name}` has no row in DOCS");
            assert_eq!(canonical(name), Some(name), "tool `{name}` is not routed");
        }
        assert!(markdown().starts_with("Six tools"));
    }

    #[test]
    fn db_answers_once_per_root_without_merging() {
        let d = tempfile::tempdir().unwrap();
        let w = |root: &std::path::Path, rel: &str, body: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        };
        let (a, b) = (d.path().join("api"), d.path().join("jobs"));
        w(&a, "migrations/001.sql", "CREATE TABLE users (id int primary key, name text);\n");
        w(&b, "migrations/001.sql", "CREATE TABLE queue (id int primary key, body text);\n");
        let ws = Workspace::default();
        let out = db_per_root(&ws, &serde_json::json!({}), &[a.clone(), b.clone()]).unwrap();
        assert!(out.text.contains("## Repo api") && out.text.contains("## Repo jobs"), "{}", out.text);
        assert!(out.text.contains("each repo's own schema"), "{}", out.text);
        let repos = out.json["repos"].as_object().unwrap();
        assert_eq!(repos.len(), 2);
        assert!(repos["api"].to_string().contains("users") && !repos["api"].to_string().contains("queue"));
        assert!(repos["jobs"].to_string().contains("queue") && !repos["jobs"].to_string().contains("users"));
        // A missing environment variable is a clear error, not a silent fallback.
        let e = db_per_root(&ws, &serde_json::json!({"url_env": "REPOMAP_TEST_NO_SUCH_URL"}), &[a, b]).err().unwrap();
        assert!(e.contains("REPOMAP_TEST_NO_SUCH_URL"), "{e}");
    }
}
