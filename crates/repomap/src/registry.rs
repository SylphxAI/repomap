use serde_json::{json, Value};
pub fn definitions() -> Vec<Value> {
    let root = json!({"type": "string", "description": "Repository root. Defaults to the client's workspace root or the server's working directory."});
    let format = json!({"type": "string", "enum": ["text", "json"], "description": "text (default, compact, file:line cited) or json."});
    let tools = vec![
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
            "title": "Plan a change or inspect a symbol",
            "description": "Give query for a budgeted task brief with exact AST targets, callers, contracts and tests. Or give target for one symbol or file and get its code, who calls it (with call-site lines), what it calls, subtypes, members, imports, importers and the tests that touch it. Large fixture trees are skipped until targeted (target one, or pass --include-fixtures). Target forms: `path/to/file.ts`, `file.ts:42`, `Class.method`, `Class::method`, or a bare name.",
            "inputSchema": {"type": "object", "oneOf":[{"required":["target"]},{"required":["query"]}], "properties": {
                "query":{"type":"string","description":"Task or bug report."},
                "live":{"type":"boolean","description":"With query, return ranked hits from a fixed single-repo base instead of a brief. Observed disk edits rebuild the base."},
                "limit":{"type":"integer","description":"Live hits: 1 to 100, default 10."},
                "buffer":{"type":"object","required":["path","source"],"description":"Live only. Replace one file for this call only.","properties":{
                    "path":{"type":"string","description":"Repository-relative file path."},
                    "source":{"type":"string","description":"Complete UTF-8 source, not a patch."}
                }},
                "tokens":{"type":"integer","minimum":64,"maximum":65536,"description":"Estimated brief budget at 4 bytes per token, default 1600."},
                "seen":{"type":"array","items":{"type":"object"},"description":"Previously delivered targets[].anchor objects whose bodies you have read."},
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
                "tests_only":{"type":"boolean","description":"Return only selected repository-relative test paths."},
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

                "root": root, "format": format
            }},
            "annotations": {"readOnlyHint": true, "openWorldHint": true}
        }),
    ];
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
        "`query: refresh token expiry` or `target: SessionStore.refresh`",
        "Exact definitions, callers, contracts and tests for a task, or a detailed symbol view",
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
    let defs = definitions();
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
