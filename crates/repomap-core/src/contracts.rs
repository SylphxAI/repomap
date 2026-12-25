//! Literal contract evidence is separate from call edges. Match named, static
//! protocols only. Never infer a request method from a dynamic argument.
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Contract {
    pub key: String,
    pub defines: bool,
    pub line: u32,
}

pub(crate) fn extract(path: &str, source: &str) -> Vec<Contract> {
    static SQL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r#"(?i)\b(create\s+table(?:\s+if\s+not\s+exists)?|insert\s+into|delete\s+from|update|join|from)\s+[`"]?([a-z_][\w]*(?:\.[a-z_]\w*)?)"#).unwrap()
    });
    static API: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"\b(app|router|server|axios|client|requests|http)\.(get|put|patch|post|delete)\s*\(\s*["'](/[\w./-]*)["']\s*[,)]"#)
            .unwrap()
    });
    static EVENT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\.(emit|publish|subscribe|on)\s*\(\s*["']([\w.-]+)["']\s*[,)]"#).unwrap());
    let mut out = Vec::new();
    let sql = path.ends_with(".sql");
    for (i, line) in source.lines().enumerate() {
        let line = line.trim_start();
        if ["//", "--", "#", "/*", "*"].iter().any(|p| line.starts_with(p)) {
            continue;
        }
        if !sql && !line.contains(['"', '\'', '`']) {
            continue;
        }
        let mut add = |key, defines| out.push(Contract { key, defines, line: i as u32 + 1 });
        if sql || ["SELECT ", "select ", "INSERT ", "insert ", "UPDATE ", "update ", "DELETE ", "delete "].iter().any(|w| line.contains(w))
        {
            for c in SQL.captures_iter(line) {
                let defines = c[1].to_ascii_lowercase().starts_with("create");
                if !defines || sql {
                    add(format!("sql:{}", c[2].to_ascii_lowercase()), defines);
                }
            }
        }
        if !sql && line.contains('.') && line.contains('(') {
            if [".get", ".put", ".patch", ".post", ".delete"].iter().any(|m| line.contains(m)) {
                for c in API.captures_iter(line) {
                    add(format!("http:{}:{}", c[2].to_ascii_uppercase(), &c[3]), matches!(&c[1], "app" | "server" | "router"));
                }
            }
            if [".emit", ".publish", ".subscribe", ".on"].iter().any(|m| line.contains(m)) {
                for c in EVENT.captures_iter(line) {
                    add(format!("event:{}", &c[2]), matches!(&c[1], "emit" | "publish"));
                }
            }
        }
    }
    out
}
