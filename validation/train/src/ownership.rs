//! Sparse file evidence from query-named symbols. No search hits, source reads
//! or repository-wide scans. Abstain on unresolved ties and on *whole* fanouts
//! above budget: taking a prefix would reward incidental index order.
use repomap_core::{qterms, Index};
use std::collections::{BTreeMap, BTreeSet};

const QUERY_BYTES: usize = 8192;
const ANCHORS: usize = 24;
const DEFINITIONS: usize = 64;
const DIRECT: usize = 96;
const SECOND: usize = 12;

struct Mention<'a> {
    ids: &'a [u32],
    weight: f64,
    count: usize,
}

// Exact spellings win. Fall back only if simple case variants identify a
// single spelling; `cache` should not choose between `Cache` and `CACHE`.
fn lookup<'a>(index: &'a Index, word: &str) -> Option<(&'a str, &'a [u32])> {
    let find = |s: &str| index.by_name.get_key_value(s).map(|(name, ids)| (name.as_str(), ids.as_slice()));
    if let Some(hit) = find(word) {
        return Some(hit);
    }
    let lower = word.to_ascii_lowercase();
    let mut title = lower.clone();
    if let Some(initial) = title.get_mut(..1) {
        initial.make_ascii_uppercase();
    }
    let mut matches = [lower, title, word.to_ascii_uppercase()];
    matches.sort_unstable();
    let mut hits = matches.chunk_by(|a, b| a == b).filter_map(|group| find(&group[0]));
    let hit = hits.next()?;
    hits.next().is_none().then_some(hit)
}

#[derive(Default)]
struct Context {
    words: BTreeSet<String>,
    paths: Vec<String>,
    files: BTreeSet<u32>,
    linked: BTreeSet<u32>,
}

// A direction is relative to the query symbol. Incoming edges lead to
// callers, outgoing edges to providers (also includes inheritance).
#[derive(Clone, Copy)]
enum Direction {
    Caller,
    Provider,
}
const DIRECTIONS: [Direction; 2] = [Direction::Caller, Direction::Provider];

fn neighbors(index: &Index, id: u32, dir: Direction, limit: usize) -> impl Iterator<Item = u32> + '_ {
    let edges = match dir {
        Direction::Caller => &index.sym_in[id as usize],
        Direction::Provider => &index.sym_out[id as usize],
    };
    let row = if edges.len() <= limit { edges.as_slice() } else { &[] };
    row.iter().map(move |&i| {
        let edge = &index.sym_edges[i as usize];
        match dir {
            Direction::Caller => edge.from,
            Direction::Provider => edge.to,
        }
    })
}

fn mentions<'a>(index: &'a Index, query: &str) -> (Context, Vec<Mention<'a>>) {
    let query = &query[..query.floor_char_boundary(query.len().min(QUERY_BYTES))];
    let hints = qterms::analyze(query);
    let words = |c: char| !c.is_alphanumeric() && c != '_';
    let head: BTreeSet<_> = hints.head.split(words).collect();
    let mut ctx = Context { paths: hints.paths, ..Context::default() };
    let mut found = BTreeMap::new();
    for word in query.split(words) {
        if !(3..=128).contains(&word.len()) || !word.chars().any(char::is_alphabetic) {
            continue;
        }
        ctx.words.insert(word.to_ascii_lowercase());
        let Some((name, ids)) = lookup(index, word) else { continue };
        if ids.is_empty() || ids.len() > DEFINITIONS {
            continue;
        }
        // Code-shaped and quoted identifiers are less likely to be accidental
        // prose. Repetition increases confidence, not the number of anchors.
        let code = hints.idents.iter().any(|w| w == word);
        let mut weight = if code {
            1.0
        } else if word.len() >= 5 {
            0.6
        } else {
            0.3
        };
        if head.contains(word) {
            weight *= 1.25;
        }
        if name != word {
            weight *= 0.6;
        }
        let item = found.entry(name).or_insert(Mention { ids, weight, count: 0 });
        item.weight = item.weight.max(weight);
        item.count += 1;
    }
    let mut seeds: Vec<_> = found.into_values().collect();
    for m in &mut seeds {
        m.weight *= 1. + 0.25 * (m.count.min(8) as f64).ln();
    }
    // Stable sort preserves spelling order on ties. The ambiguity penalty is
    // for budgeting only; explicit context can still resolve a common name.
    let priority = |m: &Mention| m.weight / (m.ids.len() as f64).sqrt();
    seeds.sort_by(|a, b| priority(b).total_cmp(&priority(a)));
    seeds.truncate(ANCHORS);
    // Freeze context before resolving anything ambiguous. Two speculative
    // matches must not be able to confirm one another by propagation.
    for m in &seeds {
        if let &[id] = m.ids {
            ctx.files.insert(index.symbols[id as usize].file);
            for dir in DIRECTIONS {
                ctx.linked.extend(neighbors(index, id, dir, DIRECT));
            }
        }
    }
    (ctx, seeds)
}

// Return a file and, only if identified, a symbol allowed to cast graph votes.
fn resolve(index: &Index, ctx: &Context, ids: &[u32]) -> Option<(u32, Option<u32>)> {
    let file = |id: u32| index.symbols[id as usize].file;
    if let &[id] = ids {
        return Some((file(id), Some(id)));
    }
    let score = |&id: &u32| {
        let sym = &index.symbols[id as usize];
        let matches = |s: &str| s.len() <= 128 && !s.eq_ignore_ascii_case(&sym.name) && ctx.words.contains(&s.to_ascii_lowercase());
        let path = &index.files[sym.file as usize].path;
        let literal = ctx.paths.iter().any(|suffix| {
            path.get(path.len().saturating_sub(suffix.len())..).is_some_and(|tail| {
                tail.eq_ignore_ascii_case(suffix) && (tail.len() == path.len() || path.as_bytes()[path.len() - tail.len() - 1] == b'/')
            })
        });
        let mut parts = path.rsplit('/');
        let leaf = parts.next().unwrap();
        let stem = leaf.rsplit_once('.').map_or(leaf, |p| p.0);
        // Prefer exact file and owner cues over a graph link or module context.
        (
            literal,
            sym.owner.as_deref().is_some_and(matches),
            ctx.linked.contains(&id),
            matches(stem),
            ctx.files.contains(&sym.file),
            parts.next().is_some_and(matches),
        )
    };
    let best = ids.iter().map(score).max()?;
    let mut winners = ids.iter().filter(|id| score(id) == best);
    let &first = winners.next()?;
    let mut symbol = Some(first);
    for &other in winners {
        if file(other) != file(first) {
            return None;
        }
        // Overloads in one file establish ownership but not a specific body.
        symbol = None;
    }
    Some((file(first), symbol))
}

// Symmetric degree normalization: prefer a selective caller of a rarely
// called provider over either a dispatcher or a ubiquitous utility.
fn strength(index: &Index, from: u32, to: u32, dir: Direction) -> f64 {
    let (caller, provider) = match dir {
        Direction::Caller => (to, from),
        Direction::Provider => (from, to),
    };
    let out = index.sym_out[caller as usize].len() as f64;
    let incoming = index.sym_in[provider as usize].len() as f64;
    1. / (out * incoming).max(1.).sqrt()
}

#[derive(Default)]
struct Support {
    direct: [f64; 2],
    authority: f64,
    indirect: f64,
    repeated: f64,
}

fn neighborhood(index: &Index, seed: u32) -> BTreeMap<u32, Support> {
    let file = |id: u32| index.symbols[id as usize].file;
    let inbound = |id: u32| index.sym_in[id as usize].len();
    let owner = file(seed);
    let mut files = BTreeMap::<u32, Support>::new();
    files.entry(owner).or_default().authority = (inbound(seed) as f64).ln_1p();
    for dir in DIRECTIONS {
        for next in neighbors(index, seed, dir, DIRECT) {
            let edge = strength(index, seed, next, dir);
            if file(next) != owner {
                let support = files.entry(file(next)).or_default();
                // The linker emits one edge per (caller, target), not per
                // line. Split off distinct uses beyond the strongest one.
                let peak = &mut support.direct[dir as usize];
                support.repeated += peak.min(edge);
                *peak = peak.max(edge);
                let independent = inbound(next).saturating_sub(usize::from(matches!(dir, Direction::Provider)));
                support.authority = support.authority.max(edge * (independent as f64).ln_1p());
            }
            // Preserve a local wrapper as a bridge to another file. Follow
            // only same-direction paths; a shared utility is not a call path.
            for end in neighbors(index, next, dir, SECOND) {
                if file(end) != owner && file(end) != file(next) {
                    let support = files.entry(file(end)).or_default();
                    support.indirect = support.indirect.max(edge * strength(index, next, end, dir));
                }
            }
        }
    }
    files
}

/// By file id, in order: unique definition, contextual/file-only definition,
/// rare caller, rare provider, neighborhood authority, two-hop only, repeated
/// direct uses, and independent anchor support beyond the strongest anchor.
/// Missing files have zero evidence; no search shortlist limits the result.
pub fn evidence(index: &Index, query: &str) -> BTreeMap<u32, [f64; 8]> {
    let (ctx, seeds) = mentions(index, query);
    let mut result = BTreeMap::<u32, [f64; 8]>::new();
    let mut strongest = BTreeMap::<u32, f64>::new();
    for m in seeds {
        let Some((owner, seed)) = resolve(index, &ctx, m.ids) else { continue };
        let files = seed.map_or_else(BTreeMap::new, |id| neighborhood(index, id));
        let weight = if seed.is_some() { m.weight } else { 0.5 * m.weight };
        let mut additional = |file, confidence: f64| {
            let peak = strongest.entry(file).or_default();
            let extra = peak.min(confidence);
            *peak = peak.max(confidence);
            extra
        };
        let definition = result.entry(owner).or_default();
        definition[usize::from(m.ids.len() > 1)] += weight;
        definition[7] += additional(owner, weight);
        for (file, s) in files {
            let [caller, provider] = s.direct;
            let row = result.entry(file).or_default();
            row[2] += weight * caller;
            row[3] += weight * provider;
            row[4] += weight * s.authority;
            if caller.max(provider) == 0. {
                row[5] += weight * s.indirect;
            }
            row[6] += weight * s.repeated;
            if caller.max(provider) > 0. {
                row[7] += additional(file, weight * caller.max(provider));
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use repomap_core::BuildOptions;
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    // No source files remain by the time evidence runs.
    fn synthetic(files: &[(&str, &str)]) -> Index {
        static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
        let id = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("ownership-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for (path, body) in files {
            fs::write(root.join(path), body).unwrap();
        }
        let index = Index::build(&root, &BuildOptions { use_cache: false, ..Default::default() });
        fs::remove_dir_all(&root).unwrap();
        index.unwrap()
    }

    #[test]
    fn separate_directions_repetition_authority_and_indirect_use() {
        let index = synthetic(&[
            ("origin.py", "def origin(): return first_user()\n"),
            ("users.py", "def first_user(): return send_packet()\ndef second_user(): return send_packet()\n"),
            ("route.py", "def send_packet(): return deliver()\n"),
            ("delivery.py", "def deliver(): return finish()\n"),
            ("end.py", "def finish(): pass\n"),
        ]);
        let scores = evidence(&index, "send_packet");
        let row = |path: &str| scores[&index.path_ix[path]];
        assert_eq!(scores.len(), 5);
        assert!(row("route.py")[0] > 0. && row("route.py")[4] > 0.);
        assert!(row("users.py")[2] > 0. && row("users.py")[4] > 0. && row("users.py")[6] > 0.);
        assert_eq!(row("users.py")[3], 0.);
        assert!(row("delivery.py")[3] > 0.);
        assert_eq!(row("delivery.py")[2], 0.);
        assert!(row("origin.py")[5] > 0. && row("end.py")[5] > 0.);
        assert!(scores.values().flatten().all(|v| v.is_finite() && *v >= 0.));
    }

    #[test]
    fn abstain_on_ties_but_use_owner_path_or_graph_context() {
        let index = synthetic(&[
            ("one.py", "class Upper:\n    def decode(self): return unwrap_box()\n"),
            ("two.py", "class Lower:\n    def decode(self): pass\n"),
            ("utils.py", "def unwrap_box(): pass\n"),
        ]);
        assert!(evidence(&index, "decode").is_empty());
        assert!(evidence(&index, "Upper.decode")[&index.path_ix["one.py"]][1] > 0.);
        assert!(evidence(&index, "two.py decode")[&index.path_ix["two.py"]][1] > 0.);
        let scores = evidence(&index, "unwrap_box decode");
        assert!(scores[&index.path_ix["one.py"]][1] > 0.);
        assert!(!scores.contains_key(&index.path_ix["two.py"]));
    }

    #[test]
    fn same_file_overloads_do_not_leak_body_votes() {
        let index = synthetic(&[
            ("types.py", "class Left:\n    def zap(self): return only_left()\nclass Right:\n    def zap(self): pass\n"),
            ("leaf.py", "def only_left(): pass\n"),
        ]);
        let scores = evidence(&index, "zap");
        assert_eq!(scores.len(), 1);
        assert!(scores[&index.path_ix["types.py"]][1] > 0.);
        assert!(evidence(&index, "Left.zap")[&index.path_ix["leaf.py"]][3] > 0.);
    }

    #[test]
    fn reward_selective_edges_and_distinct_anchors_not_query_duplicates() {
        let index = synthetic(&[
            ("single.py", "def single(): return red_item() + red_item()\n"),
            ("many.py", "def many(): return red_item() + blue_item()\n"),
            ("red.py", "def red_item(): pass\n"),
            ("blue.py", "def blue_item(): pass\n"),
        ]);
        let single = index.path_ix["single.py"];
        let many = index.path_ix["many.py"];
        let rows = evidence(&index, "red_item red_item");
        assert!(rows[&single][2] > rows[&many][2]);
        assert_eq!(rows[&single][6], 0.);
        assert_eq!(rows[&many][7], 0.);
        assert!(evidence(&index, "red_item blue_item")[&many][7] > 0.);
        let rows = evidence(&index, "many");
        assert!(rows[&index.path_ix["blue.py"]][3] > rows[&index.path_ix["red.py"]][3]);
    }

    #[test]
    fn bound_fanout_and_utf8_and_reject_case_ties() {
        let mut calls = String::new();
        for i in 0..=DIRECT {
            calls.push_str(&format!("def caller_{i}(): return hot_target()\n"));
        }
        let index = synthetic(&[("hub.py", "def hot_target(): pass\nclass Wire: pass\nclass WIRE: pass\n"), ("calls.py", &calls)]);
        assert!(evidence(&index, "").is_empty());
        assert!(evidence(&index, "wire").is_empty());
        let q = format!("hot_target {}", "€".repeat(QUERY_BYTES));
        let rows = evidence(&index, &q);
        assert_eq!(rows.len(), 1);
        assert!(rows[&index.path_ix["hub.py"]][4] > 0.);
    }
}
