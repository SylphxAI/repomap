//! Localize before truncation. A witness is a syntax span, not a line or an
//! entire file. Competing spans share a finite set of query facts.
use super::*;
use crate::qterms::QueryTerms;
mod evidence;

type Row = (u32, Cand, f32);
pub(super) type Sources = HashMap<u32, String>;

#[derive(Default)]
pub(super) struct Plan {
    pub(super) files: Sources,
    picks: HashMap<u32, Witness>,
    report: bool,
}

#[derive(Clone, Copy, Default)]
struct Witness {
    start: u32,
    end: u32,
    mask: u64,
    position: bool,
    old: bool,
    copied: bool,
}

struct Facts<'a> {
    terms: HashMap<String, u64>,
    code: u64,
    old: Option<&'a str>,
    copies: HashSet<&'a str>,
    locations: Vec<lines::Location>,
}

impl<'a> Facts<'a> {
    fn new(q: &'a str, qt: &QueryTerms, title: &str) -> Self {
        let mut terms = HashMap::new();
        let mut code = 0;
        let calls = q.match_indices('(').take(64).filter_map(|(i, _)| q[..i].rsplit(separator).next());
        let identifiers = qt.idents.iter().map(String::as_str).chain(calls).map(|w| (w, true));
        for (w, is_code) in identifiers.chain(title.split(separator).map(|w| (w, false))) {
            if !(3..=64).contains(&w.len()) || terms.len() == 64 {
                continue;
            }
            let key = w.to_ascii_lowercase();
            if STOPWORDS.contains(&key.as_str()) {
                continue;
            }
            let bit = 1u64 << terms.len();
            let bit = *terms.entry(key).or_insert(bit);
            if is_code {
                code |= bit;
            }
        }
        let copies = q.lines().take(256).map(str::trim).filter(|s| s.len() > 8 && s.contains(['(', '=', '[', '.'])).collect();
        Self { terms, code, copies, old: evidence::old_side(q.lines().next().unwrap_or(q)), locations: lines::locations(q) }
    }

    fn mask(&self, text: &str) -> u64 {
        let mut result = 0;
        let mut buf = [0; 64];
        for w in text.split(separator).filter(|w| (3..=64).contains(&w.len())) {
            let key = &mut buf[..w.len()];
            key.copy_from_slice(w.as_bytes());
            key.make_ascii_lowercase();
            if let Some(bit) = self.terms.get(std::str::from_utf8(key).unwrap()) {
                result |= bit;
            }
        }
        result
    }
}
fn separator(c: char) -> bool {
    c != '_' && !c.is_alphanumeric()
}

fn scan(index: &Index, id: u32, facts: &Facts, src: &str) -> Vec<Witness> {
    let sym = &index.symbols[id as usize];
    let file = &index.files[sym.file as usize];
    let Some(body) = src.get(sym.bytes.clone()) else { return vec![] };
    let positions: Vec<_> = facts.locations.iter().filter(|p| p.targets(index, sym.file)).map(|p| p.line).collect();
    let mut result = vec![];
    // Match every line once, then union the line masks across statement
    // continuations. A repeated token is still one fact.
    let mut parts = Vec::with_capacity((sym.end - sym.start + 1) as usize);
    for (offset, line) in body.lines().enumerate() {
        let t = line.trim();
        let line = sym.start + offset as u32;
        let mut part = Witness::default();
        if !t.starts_with('#') && !t.starts_with("//") {
            part.mask = facts.mask(t);
            part.copied = !facts.copies.is_empty() && facts.copies.contains(t);
            part.old = facts.old.is_some_and(|s| evidence::contains(t, s));
            part.position = positions.contains(&line);
        }
        parts.push(part);
    }
    for i in 1..parts.len() {
        let start = sym.start + i as u32;
        let Some((end, _)) = file.sites.span(start) else { continue };
        if end > sym.end {
            continue;
        }
        let Some(span) = parts.get(i..=(end - sym.start) as usize) else { continue };
        let mut w = Witness { start, end, ..Default::default() };
        for part in span {
            w.mask |= part.mask;
            w.position |= part.position;
            w.old |= part.old;
            w.copied |= part.copied;
        }
        if w.position || w.copied || w.old || w.mask & facts.code != 0 || w.mask.count_ones() >= 2 {
            result.push(w);
        }
    }
    result
}

// Weight a fact by its information content among the actual files under
// consideration. Deterministic order, no floating-point summation over maps.
fn information(mut mask: u64, weights: &[f32; 64]) -> f32 {
    let mut gain = 0.;
    while mask != 0 {
        gain += weights[mask.trailing_zeros() as usize];
        mask &= mask - 1;
    }
    gain
}

pub(super) fn select(index: &Index, q: &str, qt: &QueryTerms, report: bool, rows: &mut [Row]) -> Plan {
    let mut plan = Plan { report, ..Plan::default() };
    let Some(title) = intent::request(q).or_else(|| report.then_some(qt.head.as_str())) else { return plan };
    if rows.is_empty() {
        return plan;
    }
    let facts = Facts::new(q, qt, title);
    if facts.code == 0 && facts.terms.len() < 2 && facts.copies.is_empty() && facts.old.is_none() && facts.locations.is_empty() {
        return plan;
    }
    let mut budget = 256 * 1024;
    let mut scan_budget = 256 * 1024;
    let mut attempted = HashSet::new();
    let mut counts = HashMap::<u32, u64>::new();
    let mut spans = Vec::new();
    for (rank, (file, c, _)) in rows.iter().take(48).enumerate() {
        let Some(id) = c.sym else { continue };
        let sym = &index.symbols[id as usize];
        // Kotlin's parser may have inserted semicolons into byte ranges.
        if !sym.kind.is_callable()
            || sym.end <= sym.start
            || sym.bytes.len() > scan_budget
            || index.files[*file as usize].lang == Some(crate::lang::Lang::Kotlin)
        {
            continue;
        }
        if attempted.len() < 12 && attempted.insert(*file) {
            let bytes = index.files[*file as usize].bytes;
            if bytes > budget {
                continue;
            }
            budget -= bytes;
            if let Ok(src) = index.verified_source(*file) {
                plan.files.insert(*file, src);
            }
        }
        let Some(src) = plan.files.get(file) else { continue };
        scan_budget -= sym.bytes.len();
        let found = scan(index, id, &facts, src);
        let mask = counts.entry(*file).or_default();
        for w in &found {
            *mask |= w.mask;
        }
        if !found.is_empty() {
            spans.push((rank, id, found));
        }
    }
    let weights = std::array::from_fn(|i| {
        let df = counts.values().filter(|&&m| m & (1u64 << i) != 0).count();
        ((counts.len() + 1) as f32 / (df + 1) as f32).ln_1p()
    });
    let mut candidates = Vec::new();
    let observed = counts.values().fold(0, |mask, bits| mask | bits) & facts.code;
    for (rank, id, found) in spans {
        let key = |w: &Witness| (w.position, w.old, w.copied, information(w.mask, &weights));
        let best = *found.iter().max_by(|a, b| key(a).partial_cmp(&key(b)).unwrap()).unwrap();
        if found.iter().filter(|w| key(w) == key(&best)).count() != 1 {
            continue;
        }
        if facts.old.is_some() && !best.old && !best.position && !best.copied {
            continue;
        }
        plan.picks.insert(id, best);
        // Distinct operations can be in separate files. An isolated name
        // without a second observed code fact can narrow but not reorder.
        let split = observed.count_ones() > 1 && best.mask & observed != 0;
        let joint = best.mask.count_ones() >= 2 && (!report || best.mask & facts.code != 0);
        if best.old || best.copied || best.position || joint || split {
            candidates.push((rank, rows[rank].0, best));
        }
    }
    // Greedy maximum coverage: once paid for, a fact cannot buy another
    // slot. Keep prior order for ties and all unexplained candidates.
    let mut covered = 0;
    let mut old_used = false;
    let mut used = HashSet::new();
    let mut selected = Vec::new();
    loop {
        let mut winner = None;
        let mut high = (false, false, false, 0.);
        for &(rank, file, w) in &candidates {
            if used.contains(&file) {
                continue;
            }
            let new = w.mask & !covered;
            let key = (w.position, w.old && !old_used, w.copied && (w.mask == 0 || new != 0), information(new, &weights));
            if key > high {
                high = key;
                winner = Some((rank, file, w));
            }
        }
        let Some((rank, file, w)) = winner else { break };
        used.insert(file);
        covered |= w.mask;
        old_used |= w.old;
        selected.push(rank);
    }
    for (slot, &rank) in selected.iter().enumerate() {
        let at = rank + selected[..slot].iter().filter(|&&other| other > rank).count();
        // Scores belong to rank positions, not individual fact counts.
        for i in (slot + 1..=at).rev() {
            let (left, right) = rows.split_at_mut(i);
            std::mem::swap(&mut left[i - 1].0, &mut right[0].0);
            std::mem::swap(&mut left[i - 1].1, &mut right[0].1);
        }
    }
    plan
}

impl Plan {
    pub(super) fn apply(&self, hits: &mut Vec<SearchHit>, limit: usize) {
        if self.picks.is_empty() {
            return;
        }
        let mut extra = vec![];
        let mut seen = HashSet::new();
        for (rank, h) in hits.iter_mut().enumerate() {
            let Some(w) = h.id.and_then(|id| self.picks.get(&id)) else { continue };
            if !self.report || w.position {
                (h.start, h.end) = (w.start, w.end);
            } else if seen.insert(h.file.clone()) {
                let slot = if w.copied { rank + 1 } else { (rank + 1).max(3) };
                extra.push((slot, inspection(h, w.start, w.end)));
            }
        }
        extra.sort_by_key(|e| e.0);
        for (i, (slot, mut site)) in extra.into_iter().enumerate() {
            let slot = (slot + i).min(hits.len());
            if slot >= limit {
                break;
            }
            site.score = hits[slot - 1].score;
            hits.insert(slot, site);
        }
        hits.truncate(limit);
    }
}
fn inspection(h: &SearchHit, start: u32, end: u32) -> SearchHit {
    SearchHit {
        id: h.id,
        scip: None,
        file: h.file.clone(),
        start,
        end,
        symbol: h.symbol.clone(),
        score: h.score,
        snippet: vec![],
        matched: h.matched.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_statement_preserves_its_owner_and_rejects_stale_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("render.py");
        let src="def render(data):\n    check(data)\n    result = format_currency(\n        data.amount,\n        data.locale)\n    return result\n";
        std::fs::write(&p, src).unwrap();
        let i = Index::build(tmp.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let ask = |q: &str| {
            let h = i.search(q, &SearchOptions::default()).hits.remove(0);
            let s = h.symbol.unwrap();
            (h.start, h.end, s.line, s.end)
        };
        assert_eq!(ask("render"), (1, 6, 1, 6));
        assert_eq!(ask("Fix format_currency in render"), (3, 5, 1, 6));
        assert_eq!(ask("render format_currency\nSomething changed while formatting."), (1, 6, 1, 6));
        assert_eq!(ask("render format_currency\nSee render.py:3"), (3, 5, 1, 6));
        std::fs::write(p, src.replace("check", "verify")).unwrap();
        assert_eq!(ask("Fix format_currency in render"), (1, 6, 1, 6));
    }

    #[test]
    fn copied_operation_retains_its_declaration_and_budget() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("money.py");
        let src = "def render(data):\n    result = format_currency(data)\n    return result\n";
        std::fs::write(&path, src).unwrap();
        let i = Index::build(tmp.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let q = "render fails\nExample from a trace\nresult = format_currency(data)";
        let results = i.search(q, &SearchOptions::default());
        assert_eq!((results.hits[0].start, results.hits[0].end), (1, 3));
        assert_eq!((results.hits[1].start, results.hits[1].end), (2, 2));
        assert_eq!(results.hits[0].id, results.hits[1].id);
        assert_eq!(i.search(q, &SearchOptions { limit: 1, ..Default::default() }).hits.len(), 1);
        std::fs::write(path, src.replace("result", "other")).unwrap();
        assert!(i.search(q, &SearchOptions::default()).hits.iter().all(|h| h.start != 2));
    }

    #[test]
    fn quoted_operations_in_different_files_keep_both_owners_and_fit_the_limit() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["load", "ship"] {
            let src = format!("def {name}(data):\n    value = try_{name}(data)\n    return value\n");
            std::fs::write(tmp.path().join(format!("{name}.py")), src).unwrap();
        }
        let index = Index::build(tmp.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let q = "load and ship fail\nFails with `try_load` and `try_ship` in this order";
        for n in 2..=4 {
            let hits = index.search(q, &SearchOptions { limit: n, ..Default::default() }).hits;
            assert_eq!(hits.len(), n);
            assert_ne!(hits[0].file, hits[1].file);
            for (p, h) in hits.iter().enumerate() {
                assert_eq!(h.file, hits[p % 2].file);
                assert_eq!((h.start, h.end), if p < 2 { (1, 3) } else { (2, 2) });
            }
        }
    }
}

#[cfg(test)]
mod guard_tests {
    use super::*;
    #[test]
    fn change_query_keeps_guards_and_their_owners() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("payload.py");
        let src = "def accept_message(message):\n    if message.invalid_payload:\n        return False\n    return True\n";
        std::fs::write(&p, src).unwrap();
        let i = Index::build(tmp.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let q = "Reject invalid_payload in message dispatch";
        let sites = |q| {
            i.search(q, &SearchOptions::default())
                .hits
                .into_iter()
                .filter_map(|h| h.symbol.map(|s| (h.start, h.end, s.line, s.end)))
                .collect::<Vec<_>>()
        };
        assert!(sites(q).contains(&(2, 2, 1, 4)));
        assert!(!sites("accept_message").contains(&(2, 2, 1, 4)));
        std::fs::write(p, src.replace("invalid_payload", "blocked")).unwrap();
        assert!(!sites(q).contains(&(2, 2, 1, 4)));
    }
}

#[cfg(test)]
mod coverage_tests {
    use super::*;

    fn fixture(files: &[(&str, &str)]) -> (tempfile::TempDir, Index) {
        let root = tempfile::tempdir().unwrap();
        for (path, body) in files {
            std::fs::write(root.path().join(path), body).unwrap();
        }
        let index = Index::build(root.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        (root, index)
    }

    #[test]
    fn uncovered_facts_beat_a_clone_and_keep_metadata_attached() {
        let (_root, index) = fixture(&[
            ("dry.py", "def dry():\n    return paint_wheel(blue_ink, wash_bowl, rinse_brush)\n"),
            ("wet.py", "def wet():\n    return paint_wheel(blue_ink, wash_bowl, rinse_brush)\n"),
            ("bake.py", "def bake():\n    return kiln_temp(blue_ink)\n"),
        ]);
        let mut rows: Vec<_> = ["dry", "wet", "bake"]
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let id = index.named(name).unwrap()[0];
                let score = 3. - i as f32;
                (index.symbols[id as usize].file, Cand { sym: Some(id), start: 1, end: 2, matched: vec![name.to_string()], score }, score)
            })
            .collect();
        let query = "Fix paint_wheel and kiln_temp for blue_ink with wash_bowl and rinse_brush";
        let plan = select(&index, query, &crate::qterms::analyze(query), false, &mut rows);
        assert_eq!(plan.files.len(), 3);
        assert_eq!(rows.iter().map(|(_, c, _)| c.matched[0].as_str()).collect::<Vec<_>>(), ["dry", "bake", "wet"]);
        assert_eq!(rows.iter().map(|row| row.2).collect::<Vec<_>>(), [3., 2., 1.]);
        for (file, c, _) in rows {
            let s = &index.symbols[c.sym.unwrap() as usize];
            assert_eq!(s.file, file);
            assert_eq!(s.name, c.matched[0]);
        }
    }

    #[test]
    fn continuations_and_positions_retain_the_whole_owner() {
        let (_root, index) = fixture(&[
            (
                "mixer.py",
                "def blend(batch):\n    note(batch.pale_ink)\n    return stir(\n        batch.pale_ink,\n        batch.hot_wax)\n",
            ),
            ("events.py", "def alert(batch):\n    note(batch.pale_ink)\n    note(batch.hot_wax)\n"),
        ]);
        let query = "Fix pale_ink with hot_wax";
        let opts = SearchOptions { limit: 1, ..Default::default() };
        let h = index.search(query, &opts).hits.remove(0);
        assert_eq!(h.file, "mixer.py");
        assert_eq!((h.start, h.end), (3, 5));
        let owner = h.symbol.unwrap();
        assert_eq!((owner.line, owner.end), (1, 5));
        assert_eq!(h.snippet[0].0, 3);
        let h = index.search("Blending issue\nsee mixer.py:5", &opts).hits.remove(0);
        assert_eq!((h.start, h.end), (3, 5));
        let restricted = SearchOptions { path: Some("events.py".into()), ..opts };
        let h = index.search(query, &restricted).hits.remove(0);
        assert_eq!(h.file, "events.py");
        assert_eq!((h.start, h.end), (1, 3));
    }

    #[test]
    fn discovery_skips_source_and_duplicated_sites_abstain() {
        let (_root, index) = fixture(&[("mill.py", "def grind():\n    speed_dial()\n    speed_dial()\n")]);
        let id = index.named("grind").unwrap()[0];
        let mut rows = [(index.symbols[id as usize].file, Cand { sym: Some(id), start: 1, end: 3, score: 1., matched: vec![] }, 1.)];
        let q = "where is speed_dial used";
        let plan = select(&index, q, &crate::qterms::analyze(q), false, &mut rows);
        assert!(plan.files.is_empty() && plan.picks.is_empty());
        let h = index.search("Remove speed_dial from grind", &SearchOptions::default()).hits.remove(0);
        assert_eq!((h.start, h.end), (1, 3));
    }
}
