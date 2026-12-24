use super::*;
use serde_json::Value;

#[derive(Default)]
pub(super) struct Aliases {
    configs: Vec<(String, Vec<Rule>)>,
    pub(super) stale: bool,
}

struct Rule {
    prefix: String,
    suffix: Option<String>,
    values: Vec<String>,
}

impl Aliases {
    pub(super) fn load(index: &Index) -> Self {
        let mut configs = Vec::new();
        let mut stale = false;
        for (i, f) in index.files.iter().enumerate() {
            if !matches!(f.path.rsplit('/').next(), Some("tsconfig.json" | "jsconfig.json")) {
                continue;
            }
            let Some(options) = project(index, i as u32, 0, &mut stale) else { continue };
            let dir = parent_dir(&f.path);
            let (declared, paths) = options.paths.unwrap_or_default();
            let base = options.base.as_deref().unwrap_or(&declared);
            let mut rules = Vec::new();
            for (key, value) in paths.as_object().into_iter().flatten() {
                let (prefix, suffix) = key.split_once('*').map_or((key.as_str(), None), |(p, s)| (p, Some(s.to_string())));
                let values = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|v| !v.starts_with('/') && !v.contains(':'))
                    .filter_map(|v| relative(base, v))
                    .collect();
                rules.push(Rule { prefix: prefix.to_string(), suffix, values });
            }
            rules.sort_by_key(|r| (r.suffix.is_some(), std::cmp::Reverse(r.prefix.len())));
            if let Some(root) = options.base {
                rules.push(Rule { prefix: String::new(), suffix: Some(String::new()), values: vec![join(&root, "*")] });
            }
            configs.push((dir.to_owned(), rules));
        }
        configs.sort_by_key(|(d, _)| std::cmp::Reverse(d.len()));
        Self { configs, stale }
    }
    pub(super) fn resolve(&self, dir: &str, spec: &str, probe: impl Fn(&str) -> Option<u32>) -> Option<u32> {
        let (_, rules) =
            self.configs.iter().find(|(d, _)| d.is_empty() || dir == d || dir.strip_prefix(d).is_some_and(|s| s.starts_with('/')))?;
        for r in rules {
            let Some(rest) = spec.strip_prefix(&r.prefix) else { continue };
            let capture = match &r.suffix {
                Some(s) => {
                    let Some(c) = rest.strip_suffix(s) else { continue };
                    c
                }
                None if rest.is_empty() => "",
                None => continue,
            };
            return r.values.iter().find_map(|v| probe(&v.replace('*', capture)));
        }
        None
    }
}

// TypeScript project files allow comments and trailing commas. Only consume
// indexed JSON. Never invoke a package resolver or evaluate JavaScript.
fn jsonc(source: &str) -> Option<Value> {
    let mut buf = source.trim_start_matches('\u{feff}').as_bytes().to_vec();
    let mut i = 0;
    let mut comma = None;
    while i < buf.len() {
        match buf[i] {
            b'"' => {
                comma = None;
                i += 1;
                while i < buf.len() && buf[i] != b'"' {
                    if buf[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'/' if buf.get(i + 1) == Some(&b'/') => {
                let n = buf[i..].iter().position(|&c| c == b'\n').unwrap_or(buf.len() - i);
                buf[i..i + n].fill(b' ');
                i += n;
                continue;
            }
            b'/' if buf.get(i + 1) == Some(&b'*') => {
                let n = buf[i + 2..].windows(2).position(|w| w == b"*/")? + 4;
                buf[i..i + n].fill(b' ');
                i += n;
                continue;
            }
            b',' => comma = Some(i),
            b'}' | b']' => {
                if let Some(j) = comma.take() {
                    buf[j] = b' ';
                }
            }
            c if c.is_ascii_whitespace() => (),
            _ => comma = None,
        }
        i += 1;
    }
    serde_json::from_slice(&buf).ok()
}

#[derive(Default)]
struct Options {
    base: Option<String>,
    paths: Option<(String, Value)>,
}

fn project(index: &Index, id: u32, depth: u8, stale: &mut bool) -> Option<Options> {
    if depth > 8 {
        return None;
    }
    let file = &index.files[id as usize];
    let dir = parent_dir(&file.path);
    let config = jsonc(&index.verified_source(id).inspect_err(|_| *stale = true).ok()?)?;
    let mut result = Options::default();
    if let Some(spec) = config["extends"].as_str().filter(|p| p.starts_with("./") || p.starts_with("../")) {
        let path = relative(dir, spec)?;
        if let Some(&parent) = index.path_ix.get(&path).or_else(|| index.path_ix.get(&format!("{path}.json"))) {
            result = project(index, parent, depth + 1, stale)?;
        }
    }
    let opts = &config["compilerOptions"];
    if let Some(base) = opts["baseUrl"].as_str() {
        result.base = Some(relative(dir, base)?);
    }
    if opts["paths"].is_object() {
        result.paths = Some((dir.to_owned(), opts["paths"].clone()));
    }
    Some(result)
}

fn relative(dir: &str, spec: &str) -> Option<String> {
    if spec.starts_with('/') || spec.contains([':', '\\']) {
        return None;
    }
    let mut parts: Vec<_> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for item in spec.split('/') {
        match item {
            "" | "." => (),
            ".." => {
                parts.pop()?;
            }
            item => parts.push(item),
        }
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comments_leave_quoted_patterns_and_wildcards_untouched() {
        assert_eq!(
            jsonc(
                r#"{"pattern":"a/*", /* test */ "url":"https://u", // line
          "list":[1,2,],}"#
            )
            .unwrap(),
            serde_json::json!({"pattern":"a/*","url":"https://u","list":[1,2]})
        );
        assert!(jsonc(r#"{"x":42} /*"#).is_none());
        assert!(relative("app", "../../secrets").is_none());
    }
    #[test]
    fn inherited_paths_and_base_url_use_their_declaring_root() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("app")).unwrap();
        for (p, s) in [
            ("common.json", r#"{"compilerOptions":{"baseUrl":".","paths":{"@app/*":["app/*",],},}}"#),
            ("app/tsconfig.json", "{ // inherit\n \"extends\":\"../common\"}"),
            ("app/target.ts", "export function readTarget() {}"),
            ("util.ts", "export function util() {}"),
            (
                "app/client.ts",
                "import { readTarget } from '@app/target'; import { util } from 'util'; export function run(){readTarget();util();}",
            ),
        ] {
            std::fs::write(tmp.path().join(p), s).unwrap();
        }
        let idx = Index::build(tmp.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let f = idx.path_ix["app/client.ts"];
        for dst in ["app/target.ts", "util.ts"] {
            assert!(idx.file_edges.iter().any(|e| e.from == f && e.to == idx.path_ix[dst] && e.imports == 1), "{dst} {:?}", idx.file_edges);
        }
    }
}
