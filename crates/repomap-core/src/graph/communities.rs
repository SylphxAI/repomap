use super::*;
use crate::fast_hash::{fast_map_with_capacity, pack_pair, FastMap};

/// Louvain modularity communities over the undirected, weighted file graph.
pub fn louvain(n: usize, edges: &[(u32, u32, f32)]) -> Vec<u32> {
    let mut cur_n = n;
    let mut cur_edges = std::borrow::Cow::Borrowed(edges);
    let mut mapping: Vec<u32> = (0..n as u32).collect(); // original -> current node
    for _level in 0..10 {
        let mut deg = vec![0u32; cur_n];
        let mut k = vec![0f64; cur_n];
        let mut m2 = 0f64;
        for &(a, b, w) in cur_edges.iter() {
            if a != b {
                deg[a as usize] += 1;
                deg[b as usize] += 1;
            }
            let wf = w as f64;
            k[a as usize] += wf;
            k[b as usize] += wf;
            m2 += 2.0 * wf;
        }
        if m2 == 0.0 {
            break;
        }
        let mut off = vec![0u32; cur_n + 1];
        for i in 0..cur_n {
            off[i + 1] = off[i] + deg[i];
        }
        let mut cursor = off[..cur_n].to_vec();
        let mut adj = vec![(0u32, 0f32); off[cur_n] as usize];
        for &(a, b, w) in cur_edges.iter() {
            if a != b {
                let wf = (w as f64) as f32;
                adj[cursor[a as usize] as usize] = (b, wf);
                cursor[a as usize] += 1;
                adj[cursor[b as usize] as usize] = (a, wf);
                cursor[b as usize] += 1;
            }
        }
        let mut comm: Vec<u32> = (0..cur_n as u32).collect();
        let mut tot: Vec<f64> = k.clone();
        let mut improved = false;
        // Community ids remain dense within a level. Reset only the touched
        // entries. A separate flag handles zero-weight and cancelling edges.
        let mut w_to = vec![0.0f64; cur_n];
        let mut present = vec![false; cur_n];
        let mut touched = Vec::new();
        for _pass in 0..20 {
            let mut moved = 0;
            for i in 0..cur_n {
                let ci = comm[i] as usize;
                for &(j, w) in &adj[off[i] as usize..off[i + 1] as usize] {
                    let c = comm[j as usize] as usize;
                    if !present[c] {
                        present[c] = true;
                        touched.push(c);
                    }
                    w_to[c] += w as f64;
                }
                let ki = k[i];
                let kim2 = ki / m2;
                tot[ci] -= ki;
                let mut best = ci;
                let mut best_gain = w_to[ci] - tot[ci] * kim2;
                // Retain the old tie break by considering lower ids first.
                touched.sort_unstable();
                for c in touched.drain(..) {
                    present[c] = false;
                    let w = std::mem::take(&mut w_to[c]);
                    let gain = w - tot[c] * kim2;
                    if gain > best_gain + 1e-12 {
                        best_gain = gain;
                        best = c;
                    }
                }
                tot[best] += ki;
                if best != ci {
                    comm[i] = best as u32;
                    moved += 1;
                    improved = true;
                }
            }
            if moved == 0 {
                break;
            }
        }
        if !improved {
            break;
        }
        // Renumber densely and aggregate via packed u64 keys (no SipHash).
        let mut renum = vec![u32::MAX; cur_n];
        let mut next_id = 0u32;
        for c in comm.iter_mut() {
            let slot = &mut renum[*c as usize];
            if *slot == u32::MAX {
                *slot = next_id;
                next_id += 1;
            }
            *c = *slot;
        }
        for m in mapping.iter_mut() {
            *m = comm[*m as usize];
        }
        let mut agg: FastMap<u64, f32> = fast_map_with_capacity(cur_edges.len());
        for &(a, b, w) in cur_edges.iter() {
            let (x, y) = (comm[a as usize], comm[b as usize]);
            let key = if x <= y { pack_pair(x, y) } else { pack_pair(y, x) };
            *agg.entry(key).or_insert(0.0) += w;
        }
        cur_n = next_id as usize;
        let mut next: Vec<(u32, u32, f32)> = agg.into_iter().map(|(key, w)| ((key >> 32) as u32, key as u32, w)).collect();
        next.sort_unstable_by_key(|a| (a.0, a.1));
        cur_edges = std::borrow::Cow::Owned(next);
    }
    mapping
}

pub(super) fn communities(index: &Index) -> (Vec<u32>, Vec<Community>) {
    use crate::index::Role;
    let n = index.files.len();
    let code: Vec<u32> = index.code_files().filter(|(_, f)| f.role == Role::Core).map(|(i, _)| i).collect();
    let mut local = vec![u32::MAX; n];
    for (k, &f) in code.iter().enumerate() {
        local[f as usize] = k as u32;
    }
    let mut und: FastMap<u64, f32> = fast_map_with_capacity(index.file_edges.len());
    for e in &index.file_edges {
        let (a, b) = (local[e.from as usize], local[e.to as usize]);
        if a == u32::MAX || b == u32::MAX {
            continue;
        }
        let key = if a <= b { pack_pair(a, b) } else { pack_pair(b, a) };
        *und.entry(key).or_insert(0.0) += e.weight();
    }
    let mut edges: Vec<(u32, u32, f32)> = und.into_iter().map(|(key, w)| ((key >> 32) as u32, key as u32, w)).collect();
    edges.sort_unstable_by_key(|a| (a.0, a.1));
    let raw = louvain(code.len(), &edges);

    // Group, then fold tiny groups into their directory's dominant community.
    let mut groups: FastMap<u32, Vec<u32>> = fast_map_with_capacity(raw.len().min(64));
    for (k, &c) in raw.iter().enumerate() {
        groups.entry(c).or_default().push(code[k]);
    }
    let mut assign = vec![u32::MAX; n];
    let mut big: Vec<Vec<u32>> = Vec::new();
    let mut small: Vec<u32> = Vec::new();
    let mut keys: Vec<u32> = groups.keys().copied().collect();
    keys.sort_unstable();
    for key in keys {
        let files = &groups[&key];
        if files.len() >= 3 {
            let id = big.len() as u32;
            for &f in files {
                assign[f as usize] = id;
            }
            big.push(files.clone());
        } else {
            small.extend(files.iter().copied());
        }
    }
    let mut dir_votes: HashMap<&str, FastMap<u32, u32>> = HashMap::new();
    for (f, &c) in assign.iter().enumerate() {
        if c != u32::MAX {
            *dir_votes.entry(parent_dir(&index.files[f].path)).or_default().entry(c).or_insert(0) += 1;
        }
    }
    let mut dir_groups: HashMap<String, Vec<u32>> = HashMap::new();
    small.sort_unstable();
    for f in small {
        let dir = parent_dir(&index.files[f as usize].path);
        if let Some(v) = dir_votes.get(dir) {
            if let Some((&c, _)) = v.iter().max_by_key(|(c, n)| (**n, std::cmp::Reverse(**c))) {
                big[c as usize].push(f);
                assign[f as usize] = c;
                continue;
            }
        }
        // Otherwise join the module it depends on (or is used by) most.
        let mut w: FastMap<u32, f32> = FastMap::default();
        for &e in index.file_out[f as usize].iter().chain(index.file_in[f as usize].iter()) {
            let e = &index.file_edges[e as usize];
            let other = if e.from == f { e.to } else { e.from };
            let c = assign[other as usize];
            if c != u32::MAX {
                *w.entry(c).or_insert(0.0) += e.weight();
            }
        }
        if let Some((&c, _)) = w.iter().max_by(|a, b| a.1.partial_cmp(b.1).unwrap().then(b.0.cmp(a.0))) {
            big[c as usize].push(f);
            assign[f as usize] = c;
            continue;
        }
        let top: String = dir.split('/').take(2).collect::<Vec<_>>().join("/");
        dir_groups.entry(top).or_default().push(f);
    }
    // Unconnected stragglers: real groups if they are a directory's worth,
    // otherwise one "other" bucket.
    let mut dg: Vec<(String, Vec<u32>)> = dir_groups.into_iter().collect();
    dg.sort();
    let mut other: Vec<u32> = Vec::new();
    for (_, files) in dg {
        if files.len() >= 3 {
            big.push(files);
        } else {
            other.extend(files);
        }
    }
    big.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));

    let mut community = vec![u32::MAX; n];
    let mut out = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    let other_group = if other.is_empty() { None } else { Some(other) };
    for files in big {
        let id = out.len() as u32;
        for &f in &files {
            community[f as usize] = id;
        }
        let name = unique_name(index, &files, &mut used);
        out.push(Community { id, name, files, kind: "core".into() });
    }
    if let Some(files) = other_group {
        let id = out.len() as u32;
        for &f in &files {
            community[f as usize] = id;
        }
        let name = if used.contains("other") { "other files".to_string() } else { "other".to_string() };
        out.push(Community { id, name, files, kind: "core".into() });
    }
    // Auxiliary code (tests, examples, docs, benchmarks): one group per role.
    for role in [Role::Test, Role::Example, Role::Doc, Role::Bench] {
        let files: Vec<u32> = index.code_files().filter(|(_, f)| f.role == role).map(|(i, _)| i).collect();
        if files.is_empty() {
            continue;
        }
        let id = out.len() as u32;
        for &f in &files {
            community[f as usize] = id;
        }
        out.push(Community { id, name: role.label().into(), files, kind: role.label().into() });
    }
    (community, out)
}

fn is_generic_dir(d: &str) -> bool {
    // Kotlin Multiplatform source sets: commonMain, jvmMain, commonJvmAndroid.
    if (d.len() > 4 && d.ends_with("Main") && d.starts_with(|c: char| c.is_ascii_lowercase())) || d == "commonJvmAndroid" {
        return true;
    }
    matches!(
        d,
        "" | "src"
            | "lib"
            | "pkg"
            | "internal"
            | "source"
            | "sources"
            | "packages"
            | "crates"
            | "(root)"
            | "main"
            | "java"
            | "kotlin"
            | "scala"
            | "go"
            | "python"
    )
}

/// `tokio/src/runtime` -> `tokio/runtime`, `src/flask` -> `flask`, `src` -> `` (empty).
pub fn pretty_dir(dir: &str) -> String {
    let segs: Vec<&str> = dir.split('/').filter(|s| !s.is_empty() && !is_generic_dir(s)).collect();
    let s = segs.join("/");
    if segs.len() > 3 {
        format!("…/{}", segs[segs.len() - 3..].join("/"))
    } else {
        s
    }
}

fn weight(index: &Index, f: u32) -> f32 {
    0.05 + index.file_rank.get(f as usize).copied().unwrap_or(0.0)
}

/// Rank-weighted share of `files` under each directory prefix.
fn dir_coverage(index: &Index, files: &[u32]) -> (HashMap<String, f32>, f32) {
    let total: f32 = files.iter().map(|&f| weight(index, f)).sum();
    let mut counts: HashMap<String, f32> = HashMap::new();
    for &f in files {
        let dir = parent_dir(&index.files[f as usize].path);
        let mut acc = String::new();
        for seg in dir.split('/').filter(|s| !s.is_empty()) {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(seg);
            *counts.entry(acc.clone()).or_insert(0.0) += weight(index, f);
        }
    }
    (counts, total)
}

fn deepest_covering(counts: &HashMap<String, f32>, min: f32, under: Option<&str>) -> Option<String> {
    counts
        .iter()
        .filter(|(d, c)| **c >= min && under.is_none_or(|u| d.starts_with(&format!("{u}/"))))
        .max_by(|(da, ca), (db, cb)| {
            (da.matches('/').count(), **ca)
                .partial_cmp(&(db.matches('/').count(), **cb))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(db.cmp(da))
        })
        .map(|(d, _)| d.clone())
}

/// Name a module after its dominant directory (weighted by centrality); on a
/// clash, after the sub-directory that sets it apart, then its central file.
fn unique_name(index: &Index, files: &[u32], used: &mut HashSet<String>) -> String {
    let (counts, total) = dir_coverage(index, files);
    let dominant = deepest_covering(&counts, total * 0.5, None);
    let mut name = dominant.as_deref().map(pretty_dir).unwrap_or_default();
    if name.is_empty() || used.contains(&name) {
        if let Some(sub) = deepest_covering(&counts, total * 0.3, dominant.as_deref()) {
            let p = pretty_dir(&sub);
            if !p.is_empty() && !used.contains(&p) {
                name = p;
            }
        }
    }
    if name.is_empty() || used.contains(&name) {
        let base = if name.is_empty() { None } else { Some(name.clone()) };
        let last = base.as_deref().map(|b| b.rsplit('/').next().unwrap_or(b).to_string()).unwrap_or_default();
        let mut ranked: Vec<u32> = files.to_vec();
        ranked.sort_by(|a, b| index.file_rank[*b as usize].partial_cmp(&index.file_rank[*a as usize]).unwrap_or(std::cmp::Ordering::Equal));
        let stem = ranked.iter().find_map(|f| {
            let p = &index.files[*f as usize].path;
            let st = strip_ext(p.rsplit('/').next().unwrap_or(p));
            let st = st.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
            (!st.is_empty() && !matches!(st, "index" | "mod" | "lib" | "main" | "__init__" | "types" | "utils") && st != last)
                .then(|| st.to_string())
        });
        let stem = stem.unwrap_or_else(|| "misc".into());
        name = match base {
            Some(b) => format!("{b} · {stem}"),
            None => stem,
        };
    }
    let mut candidate = name.clone();
    let mut k = 2;
    while used.contains(&candidate) {
        candidate = format!("{name} {k}");
        k += 1;
    }
    used.insert(candidate.clone());
    candidate
}
