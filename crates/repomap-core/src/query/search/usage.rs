//! A test or example can name a behavior without either of its implementations
//! using that vocabulary. Recover the pair exercised together, not the entire
//! dependency list of the file. No recursion or symbol graph materialization.
use super::{intent, query_words, tokenize, Cand, HashSet, Index};
use crate::bm25::Hit;
use crate::index::Role;

// Only explicit stories or edits on the single-line discovery path.
pub(super) fn request<'q>(q: &'q str, lower: &str) -> Option<&'q str> {
    if q.contains('?') {
        return None;
    }
    if let Some((prefix, body)) = lower.split_once("i want to ") {
        if prefix.is_empty() || (prefix.starts_with("as ") && prefix.ends_with(' ')) {
            return Some(&q[q.len() - body.len()..]);
        }
    }
    intent::request(q)
}

// Evidence can come from tests even when the caller wants only production
// results. Score at most 4 × 1024 postings and verify at most three chunks.
fn witnesses(index: &Index, title: &str) -> Vec<Hit> {
    let mut rare: Vec<_> = query_words(title)
        .into_iter()
        .take(16)
        .map(|w| (index.bm25.posting_count(&w), w))
        .filter(|(n, _)| (1..=1024).contains(n))
        .collect();
    if rare.len() < 2 {
        return vec![];
    }
    rare.sort_by_key(|&(n, _)| n);
    let terms: Vec<_> = rare.into_iter().take(4).map(|(_, word)| (word, 1.)).collect();
    let (hits, _) = index.bm25.search_terms(&terms, 3, 0, 1.2, |c| {
        let f = &index.files[c.file as usize];
        matches!(f.role, Role::Test | Role::Doc | Role::Example) && f.bytes <= 64 * 1024 && index.file_out[c.file as usize].len() <= 32
    });
    hits
}

// A file edge can resolve overloads across modules. Documentation often has
// no graph edges; there require a globally unambiguous declaration instead.
fn resolve(index: &Index, file: u32, name: &str) -> Option<u32> {
    let links = &index.file_out[file as usize];
    let ids = index.named(name).filter(|ids| ids.len() <= 16)?;
    let mut candidates = ids.iter().copied().filter(|&id| {
        let sym = &index.symbols[id as usize];
        let target = &index.files[sym.file as usize];
        target.role == Role::Core
            && !target.is_test
            && (sym.kind.is_callable() || sym.kind.is_container())
            && (index.files[file as usize].role == Role::Doc || links.iter().any(|&e| index.file_edges[e as usize].to == sym.file))
    });
    let id = candidates.next()?;
    candidates.next().is_none().then_some(id)
}

fn pair(index: &Index, hit: &Hit) -> Option<[u32; 2]> {
    let c = &index.bm25.chunks[hit.chunk as usize];
    let source = index.verified_source(c.file).ok()?;
    let body = source.lines().take(c.end as usize).skip(c.start.saturating_sub(1) as usize).collect::<Vec<_>>().join("\n");
    // Paths are also indexed in every chunk. Require the actual text to say
    // what the report is about before treating calls as implicit query terms.
    let tokens = tokenize(&body);
    if hit.matched.iter().filter(|w| tokens.contains(w)).count() < 2 {
        return None;
    }
    let mut targets = Vec::new();
    let mut seen = HashSet::new();
    for part in body.split_inclusive(|c: char| !c.is_alphanumeric() && c != '_') {
        let Some(name) = part.strip_suffix('(') else { continue };
        if !(3..=64).contains(&name.len()) || !name.is_ascii() || !seen.insert(name) {
            continue;
        }
        if seen.len() > 16 {
            return None;
        }
        let Some(id) = resolve(index, c.file, name) else { continue };
        let file = index.symbols[id as usize].file;
        if !targets.iter().any(|&i| index.symbols[i as usize].file == file) {
            targets.push(id);
            if targets.len() > 2 {
                return None;
            }
        }
    }
    targets.try_into().ok()
}

pub(super) fn expand(index: &Index, title: &str, rows: &mut Vec<(u32, Cand, f32)>) {
    let Some(ids) = witnesses(index, title).iter().filter(|h| h.matched.len() >= 2).find_map(|h| pair(index, h)) else { return };
    // Preserve the first result and interleave a single witnessed pair. Never
    // claim a lexical match on behalf of an inferred declaration.
    let top = rows.first().map_or(1., |r| r.2);
    let score = (top + rows.get(1).map_or(0., |r| r.2)) * 0.5;
    let mut slot = rows.len().min(1);
    for id in ids {
        let s = &index.symbols[id as usize];
        if rows[..slot].iter().any(|r| r.0 == s.file) {
            continue;
        }
        let row = if let Some(pos) = rows.iter().position(|r| r.1.sym == Some(id)) {
            rows.remove(pos).1
        } else {
            Cand { start: s.start, end: s.end, sym: Some(id), score, matched: vec![] }
        };
        rows.insert(slot, (s.file, row, score));
        slot += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::super::SearchOptions;
    use super::*;

    fn repo(path: &str, body: &str) -> (tempfile::TempDir, Index) {
        let root = tempfile::tempdir().unwrap();
        for (rel, src) in [
            ("inner/engine.py", "def decode_frame(x):\n    return x\n"),
            ("outer/engine.py", "def decode_frame(x):\n    return None\n"),
            ("drain.py", "def clear_ring(x):\n    return x\n"),
            ("slow.py", "def record_event(x):\n    return x\n"),
            ("herring.py", "def winter_handoff(x):\n    return x\n"),
            (path, body),
        ] {
            let dest = root.path().join(rel);
            std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
            std::fs::write(dest, src).unwrap();
        }
        let index = Index::build(root.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        (root, index)
    }

    const TEST: &str = "from inner.engine import decode_frame
from drain import clear_ring
from slow import record_event

def test_winter_handoff():
    assert clear_ring(decode_frame(5)) == 5

def test_unrelated():
    record_event(5)
";

    #[test]
    fn sibling_calls_in_a_test_bridge_the_vocabulary_gap_even_for_code_only_results() {
        let (_root, index) = repo("tests/test_sample.py", TEST);
        let opts = SearchOptions { limit: 3, include_tests: false, ..Default::default() };
        for query in ["Winter handoff fails\nThe output never arrives", "Fix winter handoff", "As a pilot, I want to resume winter handoff"]
        {
            let rows = index.search(query, &opts).hits;
            assert_eq!(rows.iter().map(|r| r.file.as_str()).collect::<Vec<_>>(), ["herring.py", "drain.py", "inner/engine.py"], "{query}");
            assert!(rows[1..].iter().all(|r| r.matched.is_empty()));
            assert_eq!(rows[2].symbol.as_ref().unwrap().name, "decode_frame");
        }
        for q in ["winter handoff", "How do I fix winter handoff?", "I want to inspect winter handoff?"] {
            let rows = index.search(q, &opts).hits;
            assert_eq!(rows.len(), 1, "{q}");
        }
        let restricted = SearchOptions { path: Some("herring.py".into()), ..opts };
        let rows = index.search("Fix winter handoff", &restricted).hits;
        assert!(!rows.is_empty() && rows.iter().all(|r| r.file == "herring.py"));
    }

    #[test]
    fn examples_must_focus_on_a_pair_and_not_just_share_one_word() {
        let usage =
            "from drain import clear_ring\nfrom slow import record_event\n\ndef winter_handoff():\n    clear_ring(record_event(1))\n";
        let (_root, index) = repo("examples/demo.py", usage);
        let mut rows = vec![];
        expand(&index, "winter solstice", &mut rows);
        assert!(rows.is_empty());
        expand(&index, "winter handoff", &mut rows);
        assert_eq!(rows.len(), 2);
        let noisy = format!("from inner.engine import decode_frame\n{usage}    decode_frame(1)\n");
        let (_root, index) = repo("examples/demo.py", &noisy);
        rows.clear();
        expand(&index, "winter handoff", &mut rows);
        assert!(rows.is_empty());
    }

    #[test]
    fn docs_need_unambiguous_names_and_verified_content_not_path_overlap() {
        let (root, index) = repo("docs/guide.md", "Winter handoff:\n`clear_ring(record_event(1))`\n");
        let mut rows = vec![];
        expand(&index, "winter handoff", &mut rows);
        assert_eq!(rows.len(), 2);
        std::fs::write(root.path().join("docs/guide.md"), "outdated").unwrap();
        rows.clear();
        expand(&index, "winter handoff", &mut rows);
        assert!(rows.is_empty());
        for (path, body) in [
            ("docs/guide.md", "Winter handoff:\n`clear_ring(decode_frame(1))`\n"),
            ("docs/winter_handoff.md", "`clear_ring(record_event(1))`\n"),
        ] {
            let (_root, index) = repo(path, body);
            expand(&index, "winter handoff", &mut rows);
            assert!(rows.is_empty());
        }
    }
}
