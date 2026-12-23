use super::*;
use crate::surgery::Anchor;
use std::collections::BTreeSet;

/// A brief is budgeted as compact UTF-8 JSON and Markdown. No body is
/// truncated. A missing body can be omitted for budget or already seen.
#[derive(Debug, Serialize, Default)]
pub struct Brief {
    pub targets: Vec<Unit>,
    pub tests: BTreeSet<String>,
    pub evidence: Vec<String>,
    pub omitted: usize,
    pub deferred_files: usize,
}

#[derive(Debug, Serialize)]
pub struct Unit {
    pub anchor: Anchor,
    pub seen: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl Brief {
    pub fn text(&self) -> String {
        let mut out = String::from("# Change brief\n");
        for t in &self.targets {
            let a = &t.anchor;
            let _ = writeln!(out, "## {}:{}-{} {} {}", a.path, a.start, a.end, a.kind, a.name);
            let _ = writeln!(out, "{}", t.code.as_deref().unwrap_or(if t.seen { "[seen]" } else { "[body omitted]" }));
        }
        for item in &self.evidence {
            let _ = writeln!(out, "- {item}");
        }
        for test in &self.tests {
            let _ = writeln!(out, "- test {test}");
        }
        if self.omitted + self.deferred_files > 0 {
            let _ = writeln!(out, "{} items omitted, {} files deferred", self.omitted, self.deferred_files);
        }
        out
    }
    fn fits(&self, bytes: usize) -> bool {
        serde_json::to_vec(self).is_ok_and(|v| v.len() <= bytes) && self.text().len() <= bytes
    }
}

impl Index {
    pub fn brief(&self, query: &str, seen: &[Anchor], tokens: usize, limit: usize) -> Result<Brief, String> {
        if query.trim().is_empty() || !(64..=65536).contains(&tokens) || seen.len() > 4096 {
            return Err("expected a task, 64..65536 estimated tokens and at most 4096 seen anchors".into());
        }
        let budget = tokens * 4;
        let limit = limit.clamp(1, 16);
        let query = query.trim();
        let mut exact = self
            .named(query.rsplit('.').next().unwrap_or_default())
            .map(|matches| {
                matches
                    .iter()
                    .copied()
                    .filter(|&id| {
                        let sym = &self.symbols[id as usize];
                        sym.name == query || sym.qualified() == query
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if exact.is_empty() {
            exact = self.explicit_methods(query);
        }
        let direct = !exact.is_empty() && exact.len() <= 16;
        let hits = if direct {
            exact
                .into_iter()
                .map(|id| {
                    let s = &self.symbols[id as usize];
                    search::SearchHit {
                        id: Some(id),
                        scip: crate::scip::references(self, id, 4),
                        file: self.files[s.file as usize].path.clone(),
                        start: s.start,
                        end: s.end,
                        symbol: Some(self.sym_ref(id)),
                        score: 1.0,
                        snippet: Vec::new(),
                        matched: Vec::new(),
                    }
                })
                .collect()
        } else {
            self.search(query, &SearchOptions { limit: limit * 3, snippet_lines: 0, ..Default::default() }).hits
        };
        let mut brief = Brief { deferred_files: self.deferred_files(), ..Default::default() };
        let mut evidence = Vec::new();
        let mut tests = BTreeSet::new();
        let mut related = BTreeSet::new();
        let mut files = HashSet::new();
        let mut ids = Vec::new();
        let mut contracts = BTreeSet::new();
        let history = self.history.get_or_init(|| crate::index::history(self));
        for hit in hits {
            let file = self.path_ix[&hit.file];
            if !direct && files.contains(&file) {
                continue;
            }
            let Some(id) = hit.id else {
                evidence.push(format!("text {}:{}-{}", hit.file, hit.start, hit.end));
                continue;
            };
            let Some(anchor) = self.anchor(id) else {
                evidence.push(format!("source {}:{}-{}", hit.file, hit.start, hit.end));
                continue;
            };
            let repeated = seen.contains(&anchor);
            brief.targets.push(Unit { anchor, seen: repeated, code: None });
            if !brief.fits(budget - 16) {
                brief.targets.pop();
                brief.omitted += 1;
                continue;
            }
            files.insert(file);
            ids.push(id);
            let f = &self.files[file as usize];
            if self.test_target(f) {
                tests.insert(f.path.clone());
            }
            for c in f.contracts.iter().filter(|c| (hit.start..=hit.end).contains(&c.line)) {
                contracts.insert(c.key.clone());
            }
            for &edge in self.sym_in[id as usize].iter().take(12) {
                let e = &self.sym_edges[edge as usize];
                let caller = self.sym_ref(e.from);
                if self.test_target(&self.files[self.symbols[e.from as usize].file as usize]) {
                    tests.insert(caller.file.clone());
                }
                let via = if e.kind == EdgeKind::Extends { "subtype" } else { "caller" };
                evidence.push(format!("{via} {}:{} {} → {}", caller.file, e.line, caller.name, self.symbols[id as usize].qualified()));
            }
            if let Some(refs) = hit.scip {
                for r in refs.incoming {
                    evidence.push(format!("SCIP reference {}:{}", r.at.file, r.at.line));
                }
                for r in refs.outgoing {
                    evidence.push(format!("SCIP definition {}:{}", r.definition.file, r.definition.line));
                }
            }
            for &edge in self.file_in[file as usize].iter().take(12) {
                let f = &self.files[self.file_edges[edge as usize].from as usize];
                if self.test_target(f) {
                    tests.insert(f.path.clone());
                }
            }
            for &(other, count) in history.get(&file).into_iter().flatten().take(3) {
                // A single shared commit may be a repository import.
                if count >= 2 {
                    related.insert((std::cmp::Reverse(count), file.min(other), file.max(other)));
                }
            }
            if ids.len() == limit {
                break;
            }
        }
        if !contracts.is_empty() {
            for f in &self.files {
                for c in &f.contracts {
                    if contracts.contains(&c.key) {
                        evidence.push(format!("{} {} {}:{}", if c.defines { "defines" } else { "uses" }, c.key, f.path, c.line));
                        if self.test_target(f) {
                            tests.insert(f.path.clone());
                        }
                    }
                }
            }
        }
        for test in tests {
            brief.tests.insert(test.clone());
            if !brief.fits(budget - 16) {
                brief.tests.remove(&test);
                brief.omitted += 1;
            }
        }
        for (i, id) in ids.into_iter().enumerate() {
            let src = self.verified_source(self.symbols[id as usize].file).map_err(|e| e.to_string())?;
            let unit = &mut brief.targets[i];
            if unit.seen {
                continue;
            }
            let body = src.get(unit.anchor.bytes.clone()).ok_or("invalid source span")?;
            if body.len() <= budget {
                unit.code = Some(body.to_owned());
            }
            if !brief.fits(budget - 16) {
                brief.targets[i].code = None;
            }
        }
        for (std::cmp::Reverse(count), left, right) in related {
            if !files.contains(&left) || !files.contains(&right) {
                evidence
                    .push(format!("changed together ({count}) {} + {}", self.files[left as usize].path, self.files[right as usize].path));
            }
        }
        let mut unique = HashSet::new();
        for row in evidence {
            if !unique.insert(row.clone()) {
                continue;
            }
            brief.evidence.push(row);
            if !brief.fits(budget - 16) {
                brief.evidence.pop();
                brief.omitted += 1;
            }
        }
        if !brief.fits(budget) {
            return Err("brief metadata exceeds budget".into());
        }
        Ok(brief)
    }

    /// A prose task can name several implementations of the same member.
    /// Require an unambiguous qualified reference or at least two explicit
    /// owners. An ordinary word matching a common method is insufficient.
    fn explicit_methods(&self, query: &str) -> Vec<u32> {
        let words = query.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()).take(96).collect::<Vec<_>>();
        let owners: HashSet<_> = words.iter().copied().filter(|w| w.starts_with(char::is_uppercase)).collect();
        let qualified: HashSet<_> = query
            .split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '.'))
            .map(|s| s.trim_matches('.'))
            .filter(|w| w.contains('.'))
            .take(96)
            .collect();
        let mut explicit = Vec::new();
        let mut strength = 0;
        let mut tied = false;
        let mut chosen = Vec::new();
        let mut checked = HashSet::new();
        for word in words {
            if word.len() < 2 || !checked.insert(word) || owners.is_empty() {
                continue;
            }
            let Some(matches) = self.named(word) else { continue };
            if matches.len() > 1024 {
                continue;
            }
            let mut ids = Vec::new();
            let mut classes = HashSet::new();
            for &id in matches.iter() {
                let s = &self.symbols[id as usize];
                let Some(owner) = s.owner.as_deref().filter(|v| owners.contains(v)) else { continue };
                if !s.kind.is_callable() {
                    continue;
                }
                if qualified.contains(s.qualified().as_str()) {
                    explicit.push(id);
                }
                classes.insert(owner);
                ids.push(id);
            }
            if classes.len() < 2 || ids.len() > 16 {
                continue;
            }
            // A code-form token is stronger evidence than a verb shared with
            // ordinary prose. Preserve fallback on ambiguous operations.
            let rank = if word.contains('_')
                || word.chars().skip(1).any(char::is_uppercase)
                || query.contains(&format!("`{word}`"))
                || query.contains(&format!("{word}("))
            {
                2
            } else {
                1
            };
            if rank > strength {
                strength = rank;
                tied = false;
                chosen = ids;
            } else if rank == strength {
                tied = true;
            }
        }
        if !explicit.is_empty() {
            return explicit;
        }
        if tied {
            return Vec::new();
        }
        chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BuildOptions;
    #[test]
    fn address_two_named_implementations_without_paying_for_the_other_owners() {
        let tmp = tempfile::tempdir().unwrap();
        for owner in ["Base", "BlueProvider", "GreenProvider", "RedProvider"] {
            std::fs::write(
                tmp.path().join(format!("{owner}.py")),
                format!("class {owner}:\n    def deliver(self, item):\n        return item\n    def collect(self): pass\n    def delayed_send(self): pass\n"),
            )
            .unwrap();
        }
        let index = Index::build(tmp.path(), &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let query = "Update deliver in RedProvider and BlueProvider with retries";
        let first = index.brief(query, &[], 256, 6).unwrap();
        let names = first.targets.iter().map(|t| t.anchor.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names, ["BlueProvider.deliver", "RedProvider.deliver"]);
        assert!(first.targets.iter().all(|t| t.code.is_some()));
        let next = index.brief(query, &[first.targets[0].anchor.clone()], 256, 6).unwrap();
        assert!(next.targets[0].seen && next.targets[0].code.is_none() && next.targets[1].code.is_some());
        assert!(index.explicit_methods("BlueProvider should deliver retries").is_empty());
        assert!(index.explicit_methods("Both BlueProvider and GreenProvider deliver and collect").is_empty());
        assert_eq!(index.explicit_methods("Change BlueProvider.deliver.").len(), 1);
        assert!(index.explicit_methods("Skip AnotherBlueProvider.deliver").is_empty());
        let query = "Change delayed_send on BlueProvider and RedProvider so we can collect failures";
        assert_eq!(index.explicit_methods(query).len(), 2);
        assert!(index.explicit_methods(query).iter().all(|&i| index.symbols[i as usize].name == "delayed_send"));
        let selected = index.explicit_methods("Compare RedProvider.deliver with BlueProvider.collect");
        let names: Vec<_> = selected.iter().map(|&i| index.symbols[i as usize].qualified()).collect();
        assert_eq!(names, ["RedProvider.deliver", "BlueProvider.collect"]);
    }
}
