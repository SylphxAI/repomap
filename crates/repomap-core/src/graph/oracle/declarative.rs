//! Oracle-only declarative dependencies. Store names and locations, never
//! source snippets, SQL literals, or Kubernetes payloads in the graph.
use crate::parse::{CallFact, FileFacts, Kind, SymbolFact};
use serde_yaml::Value;
use std::sync::LazyLock;

fn family(path: &str) -> Option<&'static str> {
    match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "sql" => Some("sql"),
        "yaml" | "yml" => Some("k8s"),
        _ => None,
    }
}

pub(super) fn supports(path: &str) -> bool {
    family(path).is_some()
}

pub(super) fn parse(path: &str, src: &str) -> Option<(&'static str, FileFacts)> {
    let family = family(path)?;
    let mut facts = FileFacts { lines: src.lines().count() as u32, valid_syntax: true, ..FileFacts::default() };
    if family == "sql" {
        sql(src, &mut facts);
    } else {
        manifests(src, &mut facts);
        if facts.symbols.is_empty() {
            return None;
        }
    }
    Some((family, facts))
}

fn define(facts: &mut FileFacts, name: &str, start: u32, offset: usize) -> u32 {
    let id = facts.symbols.len() as u32;
    facts.symbols.push(SymbolFact {
        name: name.into(),
        start,
        end: start,
        bytes: offset..offset,
        kind: Kind::Function,
        parent: None,
        owner: None,
        signature: String::new(),
        arity: None,
    });
    id
}

fn reference(facts: &mut FileFacts, name: &str, from: Option<u32>, line: u32) {
    facts.calls.push(CallFact {
        name: name.into(),
        line,
        from,
        heritage: false,
        qual: None,
        receiver_type: None,
        arity: None,
        member: false,
    });
}

// Tokenize before looking for DDL so comments and string contents cannot
// introduce definitions. Dollar delimiters keep body semicolons local to a
// PostgreSQL routine. Dynamic SQL inside strings isn't statically resolved.
struct Token<'a> {
    text: &'a str,
    line: u32,
    offset: usize,
}

fn tokens(src: &str) -> Vec<Token<'_>> {
    static LEX: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r#"(?s)--[^\n]*|/\*.*?(?:\*/|\z)|'(?:''|[^'])*(?:'|\z)|"(?:""|[^"])*"|`[^`]*`|\[[^\]\n]+\]|\$\w*\$|[\pL_][\w$]*|\S"#,
        )
        .unwrap()
    });
    let (mut prev, mut line) = (0, 1);
    let mut out = Vec::new();
    for m in LEX.find_iter(src) {
        let text = m.as_str();
        if text.starts_with("--") || text.starts_with("/*") || text.starts_with('\'') {
            continue;
        }
        line += src[prev..m.start()].bytes().filter(|b| *b == b'\n').count() as u32;
        prev = m.start();
        out.push(Token { text, line, offset: prev });
    }
    out
}

fn identifier(text: &str) -> Option<&str> {
    let first = text.chars().next()?;
    if matches!(first, '"' | '`' | '[') && text.len() > 2 {
        return Some(&text[1..text.len() - 1]);
    }
    (first == '_' || first.is_alphabetic()).then_some(text)
}

fn sql(src: &str, facts: &mut FileFacts) {
    let ts = tokens(src);
    let at = |i: usize| ts.get(i).map_or("", |t| t.text);
    let name_at = |mut i: usize| {
        while at(i + 1) == "." && identifier(at(i + 2)).is_some() {
            i += 2;
        }
        i
    };
    let (mut i, mut from, mut delimiter, mut block) = (0, None, None, false);
    let mut routine = false;
    while i < ts.len() {
        let t = &ts[i];
        let word = t.text.to_ascii_lowercase();
        i += 1;
        if word.starts_with('$') && word.ends_with('$') && word.len() > 1 {
            if delimiter == Some(t.text) {
                delimiter = None;
            } else if delimiter.is_none() {
                if routine && (i >= 2 && at(i - 2).eq_ignore_ascii_case("as")) {
                    delimiter = Some(t.text);
                } else {
                    // A plain dollar-quoted literal is data, not SQL.
                    while i < ts.len() && at(i) != t.text {
                        i += 1;
                    }
                    i += 1;
                }
            }
            continue;
        }
        if word == "create" && delimiter.is_none() {
            let mut j = i;
            while matches!(
                at(j).to_ascii_lowercase().as_str(),
                "or" | "replace" | "alter" | "temp" | "temporary" | "materialized" | "unlogged"
            ) {
                j += 1;
            }
            let kind = at(j).to_ascii_lowercase();
            if matches!(kind.as_str(), "function" | "procedure" | "proc" | "view" | "table") {
                routine = matches!(kind.as_str(), "function" | "procedure" | "proc");
                j += 1;
                if at(j).eq_ignore_ascii_case("if") && at(j + 1).eq_ignore_ascii_case("not") && at(j + 2).eq_ignore_ascii_case("exists") {
                    j += 3;
                }
                j = name_at(j);
                if let Some(name) = identifier(at(j)) {
                    from = Some(define(facts, name, t.line, t.offset));
                    i = j + 1;
                    block = false;
                }
            }
        }
        if let Some(id) = from {
            let sym = &mut facts.symbols[id as usize];
            sym.end = t.line;
            sym.bytes.end = t.offset + t.text.len();
            if delimiter.is_none() {
                match word.as_str() {
                    "begin" => block = true,
                    "end" => block = false,
                    ";" if !block => {
                        from = None;
                        routine = false;
                    }
                    _ => (),
                }
            }
        }
        if matches!(word.as_str(), "from" | "join" | "references" | "call" | "exec" | "execute" | "update" | "into") {
            let j = name_at(i);
            if let Some(name) = identifier(at(j)) {
                reference(facts, name, from, ts[j].line);
                i = j + 1;
            }
        } else if at(i) == "(" && !matches!(word.as_str(), "create" | "as" | "select" | "in" | "exists" | "where" | "values" | "on") {
            if let Some(name) = identifier(t.text) {
                reference(facts, name, from, t.line);
            }
        }
    }
}

// Only examine actual YAML mappings. Split at column-zero document
// boundaries so each resource gets its own stable first-content line.
fn manifests(src: &str, facts: &mut FileFacts) {
    let mut start = None;
    let mut offset = 0;
    for (i, line) in src.split_inclusive('\n').chain(std::iter::once("")).enumerate() {
        let marker = line.split_whitespace().next();
        if line.is_empty() || (!line.starts_with(char::is_whitespace) && matches!(marker, Some("---" | "..."))) {
            if let Some((pos, first)) = start.take() {
                if let Ok(doc) = serde_yaml::from_str::<Value>(&src[pos..offset]) {
                    resource(&doc, facts, first, pos, i as u32, offset);
                }
            }
        } else if marker.is_some() && !line.trim_start().starts_with('#') {
            start.get_or_insert((offset, i as u32 + 1));
        }
        offset += line.len();
    }
}

fn resource(doc: &Value, facts: &mut FileFacts, first: u32, pos: usize, last: u32, end: usize) {
    let (Some(kind), Some(name)) = (doc["kind"].as_str(), doc["metadata"]["name"].as_str()) else { return };
    if kind.is_empty() || name.is_empty() {
        return;
    }
    let id = define(facts, name, first, pos);
    let sym = &mut facts.symbols[id as usize];
    sym.end = last;
    sym.bytes.end = end;
    if !matches!(kind, "ConfigMap" | "Secret") {
        dependencies(&doc["spec"], facts, id, first);
        if kind == "ServiceAccount" {
            for field in ["imagePullSecrets", "secrets"] {
                named_items(&doc[field], facts, id, first);
            }
        }
    }
}

fn named_items(value: &Value, facts: &mut FileFacts, id: u32, line: u32) {
    if let Some(items) = value.as_sequence() {
        for item in items {
            if let Some(name) = item["name"].as_str() {
                reference(facts, name, Some(id), line);
            }
        }
    }
}

fn dependencies(value: &Value, facts: &mut FileFacts, id: u32, line: u32) {
    if let Some(items) = value.as_sequence() {
        for item in items {
            dependencies(item, facts, id, line);
        }
    } else if let Some(fields) = value.as_mapping() {
        for (key, v) in fields {
            let name = match key.as_str() {
                Some("serviceName" | "secretName" | "serviceAccountName" | "claimName" | "ingressClassName") => v.as_str(),
                Some("secret" | "service" | "secretKeyRef" | "secretRef" | "configMap" | "configMapKeyRef" | "configMapRef") => {
                    v["name"].as_str()
                }
                Some("imagePullSecrets") => {
                    named_items(v, facts, id, line);
                    continue;
                }
                Some("metadata" | "data" | "stringData" | "binaryData") => continue,
                _ => None,
            };
            if let Some(name) = name {
                reference(facts, name, Some(id), line);
            } else {
                dependencies(v, facts, id, line);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Oracle;
    use super::*;
    use serde_json::json;

    fn graph(files: &[(&str, &str)]) -> Oracle {
        let root = tempfile::tempdir().unwrap();
        for (name, src) in files {
            std::fs::write(root.path().join(name), src).unwrap();
        }
        Oracle::build(root.path()).unwrap()
    }

    #[test]
    fn sql_objects_and_top_level_calls() {
        let graph = graph(&[
            ("ddl.sql", "-- schema\nCREATE TABLE IF NOT EXISTS app.orders(id int);"),
            ("view.sql", "CREATE VIEW totals AS SELECT * FROM app.orders;"),
            ("fn.sql", "CREATE OR REPLACE FUNCTION report() RETURNS int AS $$ SELECT count(*) FROM totals; $$ LANGUAGE SQL;"),
            ("proc.sql", "CREATE PROCEDURE refresh() AS BEGIN SELECT report(); END;"),
            ("run.test.sql", "CALL refresh(); SELECT 'FROM orders', $$ FROM orders $$; -- FROM orders"),
        ]);
        let answer = |target| serde_json::to_value(graph.query(target).unwrap()).unwrap();
        assert_eq!(answer("ddl.sql:2#orders")["callers"], json!(["view.sql:1#totals"]));
        assert_eq!(answer("proc.sql:1#refresh")["callers"], json!(["run.test.sql:1#<module>"]));
        assert_eq!(answer("ddl.sql:2#orders")["tests"], json!(["run.test.sql"]));
    }

    #[test]
    fn quoted_names_and_join_dependencies() {
        let (_, facts) = parse(
            "defs.sql",
            r#"/* CREATE TABLE fake */ CREATE MATERIALIZED VIEW report AS
            SELECT * FROM app."Orders" JOIN `lines` ON true;"#,
        )
        .unwrap();
        assert_eq!(facts.symbols.len(), 1);
        assert_eq!(facts.symbols[0].name, "report");
        assert_eq!(facts.calls.iter().map(|c| (c.name.as_str(), c.from)).collect::<Vec<_>>(), [("Orders", Some(0)), ("lines", Some(0))]);
    }

    #[test]
    fn manifest_names_not_payloads() {
        let resources = "apiVersion: v1\nkind: ConfigMap\nmetadata: {name: config}\n---\nkind: Secret\nmetadata: {name: cert}\nstringData:\n  secretName: ignored\n";
        let graph = graph(&[
            ("defs.yaml", resources),
            ("app.yml", "kind: Pod\nmetadata: {name: app}\nspec:\n  containers:\n  - envFrom: [{configMapRef: {name: config}}]\n    env: [{valueFrom: {secretKeyRef: {name: cert, key: x}}}]"),
            ("service.yaml", "kind: Service\nmetadata: {name: web}"),
            ("route.yml", "kind: Ingress\nmetadata: {name: route}\nspec:\n  defaultBackend:\n    service: {name: web}"),
        ]);
        for target in ["defs.yaml:1#config", "defs.yaml:5#cert"] {
            assert_eq!(json!(graph.query(target).unwrap())["callers"], json!(["app.yml:1#app"]));
        }
        assert_eq!(json!(graph.query("service.yaml:1#web").unwrap())["callers"], json!(["route.yml:1#route"]));
        let (_, facts) = parse("defs.yml", resources).unwrap();
        assert!(!serde_json::to_string(&facts).unwrap().contains("ignored"));
    }
}
