use super::*;
use serde_json::Value;

#[derive(Default)]
pub(super) struct Aliases(Vec<(String, Vec<Rule>)>);

struct Rule {
    prefix: String,
    suffix: Option<String>,
    values: Vec<String>,
}

impl Aliases {
    pub(super) fn load(index: &Index) -> Self {
        let mut configs = Vec::new();
        for (i, f) in index.files.iter().enumerate() {
            if !matches!(f.path.rsplit('/').next(), Some("tsconfig.json" | "jsconfig.json")) {
                continue;
            }
            let Ok(source) = index.verified_source(i as u32) else { continue };
            let Ok(config) = serde_json::from_str::<Value>(&source) else { continue };
            let opts = &config["compilerOptions"];
            let dir = parent_dir(&f.path);
            let base = join(dir, opts["baseUrl"].as_str().unwrap_or("."));
            let mut rules = Vec::new();
            for (key, value) in opts["paths"].as_object().into_iter().flatten() {
                let (prefix, suffix) = key.split_once('*').map_or((key.as_str(), None), |(p, s)| (p, Some(s.to_string())));
                let values = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|v| !v.starts_with('/') && !v.contains(':'))
                    .map(|v| join(&base, v))
                    .collect();
                rules.push(Rule { prefix: prefix.to_string(), suffix, values });
            }
            rules.sort_by_key(|r| (r.suffix.is_some(), std::cmp::Reverse(r.prefix.len())));
            configs.push((dir.to_owned(), rules));
        }
        configs.sort_by_key(|(d, _)| std::cmp::Reverse(d.len()));
        Self(configs)
    }
    pub(super) fn resolve(&self, dir: &str, spec: &str, probe: impl Fn(&str) -> Option<u32>) -> Option<u32> {
        let (_, rules) =
            self.0.iter().find(|(d, _)| d.is_empty() || dir == d || dir.strip_prefix(d).is_some_and(|s| s.starts_with('/')))?;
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
