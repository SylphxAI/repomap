//! Tool dispatch shared by the MCP server and the HTTP API.

use crate::workspace::Workspace;
use repomap_core::query::Direction;
use repomap_core::{ContextOptions, ImpactOptions, MapOptions, SearchOptions, TraceOptions};
use serde_json::{json, Value};

/// Legacy tool names from Spine and Locus, kept callable for one major.
pub fn canonical(name: &str) -> Option<&'static str> {
    Some(match name {
        "map" | "architecture_index" | "architecture_status" | "architecture_overview" | "architecture_explain" => "map",
        "search" | "architecture_search" | "codebase_search" => "search",
        "context" | "architecture_context_pack" | "architecture_evidence" | "find_related" => "context",
        "trace" | "architecture_path" | "architecture_trace" => "trace",
        "impact" | "architecture_impact" => "impact",
        "db" | "database" | "schema" => "db",
        _ => return None,
    })
}

pub fn definitions(include_legacy: bool) -> Vec<Value> {
    let root = json!({"type": "string", "description": "Repository root. Defaults to the client's workspace root or the server's working directory."});
    let format = json!({"type": "string", "enum": ["text", "json"], "description": "text (default, compact, file:line cited) or json."});
    let mut tools = vec![
        json!({
            "name": "map",
            "title": "Map the codebase",
            "description": "Start here. A map of the repository: modules (communities of files that depend on each other), the most central files (PageRank), the most used symbols, and entry points. Pass `focus` (a directory) to zoom in and get an outline of its files and symbols with line numbers.",
            "inputSchema": {"type": "object", "properties": {
                "focus": {"type": "string", "description": "Directory to zoom into, e.g. src/server."},
                "limit": {"type": "integer", "description": "Items per section (default 12)."},
                "tokens": {"type": "integer", "description": "Token budget (estimated at 4 characters per token). Fills the map with the highest-ranked modules, files and symbols up to the budget and says what was omitted. Default: no budget."},
                "root": root, "format": format
            }},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }),
        json!({
            "name": "search",
            "title": "Search code",
            "description": "Hybrid code search over AST chunks (whole functions, methods, classes): symbol names, BM25 keywords and a local code embedding model, so identifiers and plain questions both work, e.g. \"parseConfig\", \"refresh token expiry\" or \"where are failed requests retried\". Returns ranked file:line ranges with the matching lines.",
            "inputSchema": {"type": "object", "required": ["query"], "properties": {
                "query": {"type": "string"},
                "focus_lines": {"type": "boolean", "description": "Prioritize source locations within each file for long or multiline reports."},
                "limit": {"type": "integer", "description": "Max results (default 10)."},
                "path": {"type": "string", "description": "Only files whose path starts with or contains this."},
                "kind": {"type": "string", "enum": ["function", "method", "class", "struct", "interface", "trait", "enum", "type", "module", "macro"]},
                "include_tests": {"type": "boolean", "description": "Default true (tests rank lower)."},
                "root": root, "format": format
            }},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }),
        json!({
            "name": "context",
            "title": "360° view of a symbol or file",
            "description": "Everything about one symbol or file: its code, who calls it (with call-site lines), what it calls, subtypes, members, imports, importers and the tests that touch it. Large fixture trees are skipped until targeted (target one, or pass --include-fixtures). Target forms: `path/to/file.ts`, `file.ts:42`, `Class.method`, `Class::method`, or a bare name.",
            "inputSchema": {"type": "object", "required": ["target"], "properties": {
                "target": {"type": "string"},
                "code_lines": {"type": "integer", "description": "Lines of source to include for a symbol (default 60, 0 for none)."},
                "root": root, "format": format
            }},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }),
        json!({
            "name": "trace",
            "title": "Trace call paths",
            "description": "With `from` and `to`: the shortest call path between two symbols or files, each hop cited file:line (falls back to the file dependency path). With only `from`: the call tree below it (direction callees) or above it (direction callers).",
            "inputSchema": {"type": "object", "required": ["from"], "properties": {
                "from": {"type": "string"},
                "to": {"type": "string"},
                "direction": {"type": "string", "enum": ["callees", "callers"]},
                "depth": {"type": "integer", "description": "Tree depth (default 3)."},
                "root": root, "format": format
            }},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }),
        json!({
            "name": "impact",
            "title": "Change impact (blast radius)",
            "description": "What breaks if this changes. Give `target` (symbol or file, or a list) or `changed: true` to analyse the current git diff. Returns a risk level, direct and indirect callers with call sites, importing files, modules touched, and the tests to run. Fixture files in deferred trees are not analysed unless targeted; the result says so.",
            "inputSchema": {"type": "object", "properties": {
                "target": {"oneOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}]},
                "changed": {"type": "boolean", "description": "Use the working-tree git diff (against `base`)."},
                "base": {"type": "string", "description": "Git ref for `changed` (default HEAD)."},
                "depth": {"type": "integer", "description": "Caller depth (default 3)."},
                "root": root, "format": format
            }},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }),
        json!({
            "name": "db",
            "title": "Database map",
            "description": "Map the database: tables, columns, primary and foreign keys, indexes, and the code that queries each table (file:line). By default it reads schema sources in the repo: SQL migrations, Prisma, Drizzle, SQLAlchemy, Diesel and Django models. To inspect a live Postgres, MySQL or SQLite database, pass `url_env` (the NAME of an environment variable holding the connection string). The connection is strictly read-only and the string is never stored or shown. Pass `table` for one table's full detail.",
            "inputSchema": {"type": "object", "properties": {
                "table": {"type": "string", "description": "Focus on one table: columns, indexes, who references it, and where the code queries it."},
                "url_env": {"type": "string", "description": "Name of an env var with the connection string, e.g. DATABASE_URL."},
                "url": {"type": "string", "description": "Connection string (prefer url_env so secrets stay out of transcripts)."},
                "root": root, "format": format
            }},
            "annotations": {"readOnlyHint": true, "openWorldHint": true}
        }),
    ];
    if include_legacy {
        for (old, new) in [
            ("architecture_overview", "map"),
            ("architecture_search", "search"),
            ("architecture_path", "trace"),
            ("architecture_impact", "impact"),
            ("architecture_context_pack", "context"),
            ("codebase_search", "search"),
        ] {
            tools.push(json!({
                "name": old,
                "description": format!("Deprecated alias of `{new}` (removed in repomap 2.0)."),
                "inputSchema": {"type": "object", "additionalProperties": true}
            }));
        }
    }
    tools
}

/// README rows for each tool: (name, "ask it", "returns"). `repomap tools
/// --markdown` renders the README table from these plus the registry above.
pub const DOCS: &[(&str, &str, &str)] = &[
    (
        "map",
        "\"Give me the lay of the land\" / `focus: \"src/server\"`",
        "Modules, central files, key symbols, entry points; an outline with line numbers when focused",
    ),
    (
        "search",
        "`\"where are failed requests retried\"`, `\"parseConfig\"`",
        "Ranked `file:line` ranges (functions, methods, classes) by keywords, names and meaning, with the matching lines",
    ),
    (
        "context",
        "`SessionStore.refresh`, `src/auth/token.ts`, `token.ts:42`",
        "Code, callers (with call sites), callees, subtypes, members, imports, importers, tests",
    ),
    ("trace", "`from: handleRequest, to: db.query`", "Shortest call path, or the call tree above/below a symbol"),
    ("impact", "`target: verifyToken` or `changed: true`", "Risk level, callers by depth, importing files, modules, tests to run"),
    (
        "db",
        "`table: users`, or `url_env: DATABASE_URL` for a live database",
        "Tables, keys, indexes, and the code (`file:line`) that queries each table",
    ),
];

const NUMBERS: [&str; 10] = ["Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"];

/// The README tool table, generated from the registry.
pub fn markdown() -> String {
    let defs = definitions(false);
    let n = defs.len();
    let mut o = format!(
        "{} tools, each with an obvious job:\n\n| Tool | Ask it | Returns |\n|---|---|---|\n",
        NUMBERS.get(n).copied().unwrap_or("Many")
    );
    for d in &defs {
        let name = d["name"].as_str().unwrap_or("");
        let (ask, ret) = DOCS.iter().find(|x| x.0 == name).map(|x| (x.1, x.2)).unwrap_or(("", ""));
        o.push_str(&format!("| `{name}` | {ask} | {ret} |\n"));
    }
    o
}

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
/// databases. With `url` or `url_env` the one live database is shown to each
/// repo, so the answer says which repo's code queries each table.
fn db_per_root(ws: &Workspace, args: &Value, roots: &[std::path::PathBuf]) -> Result<Output, String> {
    let url = match (s(args, &["url"]), s(args, &["url_env"])) {
        (Some(u), _) => Some(u.to_string()),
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
            "No `url` given, so each repo's own schema is shown; repos are not assumed to share a database."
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

/// Run a tool against one root.
pub(crate) fn call_root(ws: &Workspace, name: &str, args: &Value, root: &std::path::Path, render: SearchRender) -> Result<Output, String> {
    let tool = canonical(name).ok_or_else(|| format!("unknown tool `{name}`"))?;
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
    let mut targets = targets;
    // Edited files inside a deferred fixture tree must be indexed too.
    let changed_mode = canonical(name) == Some("impact")
        && (args.get("changed").and_then(|v| v.as_bool()).unwrap_or(false)
            || args.get("use_git_diff").and_then(|v| v.as_bool()).unwrap_or(false));
    if changed_mode {
        let base = repomap_core::index::check_ref(s(args, &["base", "git_base"]).unwrap_or("HEAD"))?;
        for a in [vec!["diff", "--name-only", "--end-of-options", base], vec!["ls-files", "--others", "--exclude-standard"]] {
            if let Some(out) = repomap_core::index::git_run(root, &a) {
                targets.extend(out.lines().filter(|l| !l.is_empty()).map(str::to_string));
            }
        }
    }
    let index = ws.get_with(root, &targets).map_err(|e| format!("indexing {} failed: {e}", root.display()))?;
    let index = &*index;
    macro_rules! out {
        ($r:expr) => {{
            let r = $r;
            Ok(Output { text: r.text(), json: serde_json::to_value(&r).unwrap_or(Value::Null) })
        }};
    }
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
            let result = if args.get("focus_lines").and_then(Value::as_bool) == Some(true) {
                index.search_focused(query, &opts)
            } else {
                index.search(query, &opts)
            };
            let text = if render == SearchRender::Json { String::new() } else { result.text() };
            let json = if render == SearchRender::Text { Value::Null } else { serde_json::to_value(result).unwrap_or(Value::Null) };
            Ok(Output { text, json })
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
        "impact" => {
            let opts = ImpactOptions { depth: n(args, &["depth", "max_depth"]).unwrap_or(3), limit: n(args, &["limit"]).unwrap_or(30) };
            let targets = strings(args, &["target", "targets", "symbol", "paths", "changed_paths", "files"]);
            let changed = args.get("changed").and_then(|v| v.as_bool()).unwrap_or(false)
                || args.get("use_git_diff").and_then(|v| v.as_bool()).unwrap_or(false);
            if changed || targets.is_empty() {
                out!(index.impact_changed(s(args, &["base", "git_base"]), &opts)?)
            } else {
                out!(index.impact(&targets, &opts)?)
            }
        }
        "db" => {
            let url = match (s(args, &["url"]), s(args, &["url_env"])) {
                (Some(u), _) => Some(u.to_string()),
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
                let out = run(&ws, "codebase_search", &request, root, mode).unwrap();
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
        for d in definitions(false) {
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
