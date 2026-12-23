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
        let exact = self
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
                evidence.push(format!("changed together ({count}) {} + {}", f.path, self.files[other as usize].path));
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
        if !brief.fits(budget) {
            return Err("brief metadata exceeds budget".into());
        }
        Ok(brief)
    }
}
