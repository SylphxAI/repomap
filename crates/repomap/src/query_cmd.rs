use super::*;
pub(super) fn query_cmd(cmd: &str, args: &Args) -> Result<()> {
    let root = args.root();
    let mut a = serde_json::Map::new();
    let p = &args.positional;
    match cmd {
        "map" => {
            if let Some(f) = args.flag("focus") {
                a.insert("focus".into(), json!(f));
            }
            // `repomap map some/dir` zooms into that directory when it is inside the root.
            if let Some(first) = p.first() {
                if args.flag("focus").is_none() {
                    a.insert("focus".into(), json!(first));
                }
            }
        }
        "search" => {
            if p.is_empty() {
                bail!("usage: repomap search <query>");
            }
            a.insert("query".into(), json!(p.join(" ")));
            if let Some(v) = args.flag("path") {
                a.insert("path".into(), json!(v));
            }
            if let Some(v) = args.flag("kind") {
                a.insert("kind".into(), json!(v));
            }
        }
        "context" if args.on("live") || args.flag("buffer").is_some() => {
            let query = args.flag("query").unwrap_or_default();
            if !args.on("live") || query.trim().is_empty() || !p.is_empty() {
                bail!("usage: repomap context --live --query TASK [--buffer RELPATH]");
            }
            if ["workspace", "seen", "tokens"].iter().any(|k| args.flag(k).is_some()) {
                bail!("live context accepts one repository and --limit, not --workspace, --seen or --tokens");
            }
            if args.flag("limit").is_some() && args.num("limit").is_none() {
                bail!("--limit needs a positive integer");
            }
            a.insert("live".into(), json!(true));
            a.insert("query".into(), json!(query));
            if let Some(path) = args.flag("buffer") {
                if path.starts_with("--") || !tools::valid_buffer_path(path) {
                    bail!("--buffer requires a repository-relative path");
                }
                let input = std::io::Read::take(std::io::stdin().lock(), 1_000_001);
                let source = std::io::read_to_string(input)?;
                if source.len() > 1_000_000 {
                    bail!("expected text of at most 1 MB");
                }
                a.insert("buffer".into(), json!({"path":path,"source":source}));
            }
        }
        "context" if args.on("query") => {
            if !p.is_empty() {
                bail!("choose a target or --query");
            }
            a.insert("query".into(), json!(args.flag("query")));
            if let Some(path) = args.flag("seen") {
                a.insert("seen".into(), serde_json::from_slice(&std::fs::read(path)?)?);
            }
        }
        "context" => {
            let t = p.first().ok_or_else(|| anyhow::anyhow!("usage: repomap context <target>"))?;
            a.insert("target".into(), json!(t));
            if let Some(v) = args.num("code-lines") {
                a.insert("code_lines".into(), json!(v));
            }
        }
        "trace" => {
            let f = p.first().ok_or_else(|| anyhow::anyhow!("usage: repomap trace <from> [to]"))?;
            a.insert("from".into(), json!(f));
            if let Some(t) = p.get(1) {
                a.insert("to".into(), json!(t));
            }
            if args.on("callers") {
                a.insert("direction".into(), json!("callers"));
            }
        }
        "impact" => {
            if !p.is_empty() {
                a.insert("target".into(), json!(p));
            }
            if args.on("tests-only") {
                a.insert("tests_only".into(), json!(true));
            }
            if args.on("changed") || p.is_empty() {
                a.insert("changed".into(), json!(true));
            }
            if let Some(v) = args.flag("base") {
                a.insert("base".into(), json!(v));
            }
        }
        _ => {}
    }
    if let Some(v) = args.num("limit") {
        a.insert("limit".into(), json!(v));
    }
    if let Some(v) = args.flag("tokens") {
        let n: usize = v.parse().map_err(|_| anyhow::anyhow!("--tokens needs a non-negative integer, got `{v}`"))?;
        a.insert("tokens".into(), json!(n));
    }
    if let Some(v) = args.num("depth") {
        a.insert("depth".into(), json!(v));
    }
    if let Some(v) = args.flag("workspace") {
        a.insert("workspace".into(), json!(v));
    }
    let ws = workspace::Workspace::one_shot();
    let render = if args.on("json") { tools::SearchRender::Json } else { tools::SearchRender::Text };
    let out = tools::call_for(&ws, cmd, &Value::Object(a), &root, render).map_err(|e| anyhow::anyhow!(e))?;
    if args.on("json") {
        println!("{}", out.json);
    } else {
        print!("{}", out.text);
    }
    if cmd == "impact" && (args.on("changed") || p.is_empty()) && !args.on("tests-only") {
        let v = out.json.get("local").unwrap_or(&out.json);
        if v["verification"]["diagnostics"].as_array().is_some_and(|v| !v.is_empty()) {
            bail!("structural findings require review");
        }
    }
    Ok(())
}
