//! Offline candidate capture. Search decides which files are eligible and in
//! what order. Only the leading distinct files pay for source-level features.
mod lines;
mod cohesion;
mod positions;
mod ownership;
mod terms;

use repomap_core::{graph::parent_dir, index::Role, query::SearchHit, BuildOptions, Index, SearchOptions};
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use terms::Terms;

const HITS: usize = 100;
const DETAILED: usize = 10;
const RECORD_LIMIT: u64 = 1 << 20;

type Hit<'a> = (usize, &'a SearchHit);
struct File<'a> {
    id: u32,
    hits: Vec<Hit<'a>>,
}

impl File<'_> {
    fn score(&self) -> f64 {
        self.hits[0].1.score as f64
    }
}

fn ratio(a: f64, b: f64) -> f64 {
    if b == 0.0 {
        0.0
    } else {
        (1e6 * a / b).round() / 1e6
    }
}

fn file_features(index: &Index, files: &[File], rank: usize, q: &Terms) -> Value {
    let file = &files[rank];
    let id = file.id as usize;
    let f = &index.files[id];
    let (first, best) = file.hits[0];
    let path = q.scan(&f.path);
    let leaf = f.path.rsplit('/').next().unwrap();
    let stem = leaf.rsplit_once('.').map_or(leaf, |p| p.0);
    let mut names = 0;
    let mut best_name = 0.0_f64;
    let mut exact_name = false;
    let mut content = 0;
    let mut matched = 0;
    let mut best_line = 0.0_f64;
    let mut mass = 0.0;
    for &(_, h) in &file.hits {
        mass += h.score as f64;
        for word in &h.matched {
            matched |= q.term(word);
        }
        if let Some(s) = &h.symbol {
            names |= q.scan(&s.name);
            exact_name |= q.term(&s.name.to_ascii_lowercase()) != 0;
        }
        for (_, line) in &h.snippet {
            let bits = q.scan(line);
            content |= bits;
            best_line = best_line.max(q.weight(bits));
        }
    }
    let hit_names = names;
    for i in index.file_symbols(file.id).take(512) {
        let name = &index.symbols[i].name;
        let bits = q.scan(name);
        names |= bits;
        best_name = best_name.max(q.weight(bits));
        exact_name |= q.term(&name.to_ascii_lowercase()) != 0;
    }
    let mut links_in = 0.0;
    let mut links_out = 0.0;
    let mut links_first = 0.0;
    let mut community = 0.0;
    let mut directory = 0.0;
    let leaders = &files[..files.len().min(5)];
    for (i, leader) in leaders.iter().enumerate() {
        if leader.id == file.id {
            continue;
        }
        let other = leader.id as usize;
        let w = 1.0 / (i + 1) as f64;
        if index.community[id] == index.community[other] {
            community += w;
        }
        if parent_dir(&f.path) == parent_dir(&index.files[other].path) {
            directory += w;
        }
    }
    for &e in index.file_in[id].iter().chain(&index.file_out[id]) {
        let edge = &index.file_edges[e as usize];
        let outgoing = edge.from == file.id;
        let other = if outgoing { edge.to } else { edge.from };
        if other == file.id {
            continue;
        }
        if let Some(i) = leaders.iter().position(|l| l.id == other) {
            let strength = (edge.weight() as f64).ln_1p() / (i + 1) as f64;
            if outgoing {
                links_out += strength;
            } else {
                links_in += strength;
            }
            if i == 0 {
                links_first += strength;
            }
        }
    }
    let score = file.score();
    json!({
        "rank": rank + 1, "hit_rank": first + 1, "rr": ratio(1., (rank + 1) as f64),
        "score": score, "score_ratio": ratio(score, files[0].score()),
        "prev_ratio": ratio(score, files[rank.saturating_sub(1)].score()),
        "next_ratio": files.get(rank+1).map_or(0., |v| ratio(v.score(), score)),
        "mass_ratio": ratio(mass, files[0].score()), "hits": file.hits.len(),
        "first_span": best.end.saturating_sub(best.start) + 1,
        "query_terms": q.count(), "path": q.weight(path), "stem": q.weight(q.scan(stem)),
        "path_literal": q.literal(&f.path) as u8, "leaf_literal": q.literal(leaf) as u8,
        "symbol": q.weight(names), "symbol_best": best_name, "hit_symbol": q.weight(hit_names),
        "symbol_exact": exact_name as u8, "matched": q.weight(matched),
        "content": q.weight(content), "best_line": best_line,
        "body_only": q.weight(content & !(path | names)), "coverage": q.weight(path | names | matched | content),
        "from_leaders": links_in, "to_leaders": links_out, "first_link": links_first,
        "same_dir": directory, "community": community,
        "in_degree": index.file_in[id].len(), "out_degree": index.file_out[id].len(),
        "pagerank": index.file_rank[id] as f64 * index.files.len() as f64,
        "lines": f.lines, "bytes": f.bytes, "symbols": f.sym_end - f.sym_start,
        "depth": f.path.matches('/').count(), "code": f.lang.is_some() as u8,
        "test": f.is_test as u8, "core": (f.role == Role::Core) as u8, "doc": (f.role == Role::Doc) as u8
    })
}

fn collect(index: &Index, query: &str) -> Value {
    if std::env::var_os("NATIVE").is_some() {
        assert!(repomap_core::semantic::model().is_some());
        if std::env::var_os("FUSION").is_some() {
            use repomap_core::query::signals::{ARM, take};
            let mut orders = Vec::new();
            for include_tests in [true, false] {
                let mut arms = Vec::new();
                for arm in 0..4 {
                    ARM.set(arm);
                    let result = index.search(query, &SearchOptions {limit: HITS, include_tests, snippet_lines: 0, ..Default::default()});
                    let _ = take();
                    let mut seen = std::collections::BTreeSet::new();
                    let paths = result.hits.into_iter().map(|h| h.file).filter(|p| seen.insert(p.clone())).collect::<Vec<_>>();
                    arms.push(paths);
                }
                ARM.set(0);
                orders.push(arms);
            }
            let tests=index.files.iter().filter(|f| f.is_test).map(|f| &f.path).collect::<Vec<_>>();
            return json!({"orders":orders,"tests":tests,"files":[],"raw":[],"positions":[]});
        }
        if std::env::var_os("LENS").is_some() || std::env::var_os("WITNESS").is_some() {
            let result = index.search(query, &SearchOptions { limit: HITS, include_tests: true, snippet_lines: 0, ..Default::default() });
            let _ = repomap_core::query::signals::take();
            let spans = result.hits.iter().map(|h| json!({"path":h.file,"start":h.start,"end":h.end,
                "owner":h.symbol.as_ref().map(|s| (s.line,s.end))})).collect::<Vec<_>>();
            return json!({"files":[],"positions":[],"raw":spans});
        }
        let mut passes=Vec::new();
        let mut pairs=Vec::new();
        for include_tests in [true,false] {
            let result=index.search(query, &SearchOptions{limit:HITS,include_tests,snippet_lines:0,..Default::default()});
            let mut rows=repomap_core::query::signals::take();
            let files=result.hits.iter().filter_map(|h| rows.remove(&index.path_ix[&h.file]).map(|x|json!({"path":h.file,"x":x}))).collect::<Vec<_>>();
            // Site refinement can insert extra spans for existing files and
            // truncate the tail. Compare exactly the returned slate, not a
            // larger pre-refinement superset.
            let distinct = result.hits.iter().map(|h| &h.file).collect::<std::collections::BTreeSet<_>>();
            assert_eq!(files.len(), distinct.len());
            pairs.push(cohesion::pairs(index,&files));
            passes.push(files);
        }
        let tests=index.files.iter().filter(|f| f.is_test).map(|f| &f.path).collect::<Vec<_>>();
        return json!({"files":passes[0],"core":passes[1],"pairs":pairs,"tests":tests,"raw":[],"positions":[]});
    }
    let result = index.search(query, &SearchOptions { limit: HITS, ..Default::default() });
    let mut files: Vec<File> = Vec::new();
    for (i, hit) in result.hits.iter().take(HITS).enumerate() {
        let id = index.path_ix[&hit.file];
        if let Some(file) = files.iter_mut().find(|f| f.id == id) {
            file.hits.push((i, hit));
        } else {
            files.push(File { id, hits: vec![(i, hit)] });
        }
    }
    let q = Terms::new(index, query, &files);
    let evidence = ownership::evidence(index, query);
    let rows = files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let lines = if i < DETAILED { lines::candidates(index, f, &q) } else { vec![] };
            let mut x = file_features(index, &files, i, &q);
            if let Some(row) = evidence.get(&f.id) {
                for (j, v) in row.iter().enumerate() {
                    x[format!("graph_{j}")] = json!(v);
                }
            }
            json!({"path": f.hits[0].1.file, "x": x, "lines": lines})
        })
        .collect::<Vec<_>>();
    let spans = result.hits.iter().take(10).map(|h| json!({"path":h.file,"start":h.start,"end":h.end})).collect::<Vec<_>>();
    let positions = result.hits.iter().take(10).map(|h| {
        let Ok(body) = index.verified_source(index.path_ix[&h.file]) else {return Vec::new()};
        positions::select(h, &body.lines().collect::<Vec<_>>(), query)
    }).collect::<Vec<_>>();
    json!({"files": rows, "raw": spans, "positions":positions})
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let (Some(root), None) = (args.next(), args.next()) else { return Err("usage: repomap-features ROOT".into()) };
    // Set before Index::build starts any worker threads.
    if root=="--model" {
        assert!(repomap_core::semantic::ensure() && repomap_core::semantic::model().is_some());
        return Ok(());
    }
    if std::env::var_os("NATIVE").is_none(){std::env::set_var("REPOMAP_EMBED", "0");}
    let index = Index::build(Path::new(&root), &BuildOptions { use_cache: false, ..Default::default() })?;
    let mut input = io::stdin().lock();
    let mut output = io::BufWriter::new(io::stdout().lock());
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if input.by_ref().take(RECORD_LIMIT + 1).read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        let request = if buf.len() as u64 > RECORD_LIMIT {
            if buf.last() != Some(&b'\n') {
                input.skip_until(b'\n')?;
            }
            None
        } else {
            serde_json::from_slice::<Value>(&buf).ok()
        };
        let response = match request.as_ref().and_then(|v| v["query"].as_str()) {
            Some(query) => collect(&index, query),
            None => json!({"files": []}),
        };
        serde_json::to_writer(&mut output, &response)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}
fn top<T>(rows: &mut Vec<T>, n: usize, cmp: impl Fn(&T, &T) -> std::cmp::Ordering) {
    if n == 0 {
        rows.clear();
        return;
    }
    if rows.len() > n {
        rows.select_nth_unstable_by(n, &cmp);
        rows.truncate(n);
    }
    rows.sort_unstable_by(cmp);
}
const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "do", "does", "for", "from", "has", "have", "how", "if", "in", "is", "it", "not",
    "of", "on", "or", "the", "to", "was", "what", "when", "where", "which", "who", "why", "with", "into", "its", "this", "that",
];
