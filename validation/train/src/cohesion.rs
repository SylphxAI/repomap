//! Relations among files on the returned slate. Symbols never leave this process.
use repomap_core::Index;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub fn pairs(index: &Index, files: &[Value]) -> Vec<Value> {
    let ids: Vec<_> = files.iter().map(|f| index.path_ix[f["path"].as_str().unwrap()]).collect();
    let members: BTreeMap<_, _> = ids.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let mut links = vec![vec![0.; ids.len()]; ids.len()];
    let mut symbols = Vec::new();
    for (i, &id) in ids.iter().enumerate() {
        let edges = &index.file_out[id as usize];
        if edges.len() <= 1024 {
            for &edge in edges {
                let e = &index.file_edges[edge as usize];
                if let Some(&j) = members.get(&e.to) {
                    links[i][j] += e.weight()
                }
            }
        }
        let names = index
            .file_symbols(id)
            .take(512)
            .map(|k| index.symbols[k].name.as_str())
            .filter(|s| s.len() >= 4 && s.len() <= 128)
            .collect::<BTreeSet<_>>();
        symbols.push(names);
    }
    let mut out = Vec::new();
    for (j, &b) in ids.iter().enumerate() {
        for (i, &a) in ids[..j].iter().enumerate() {
            let community = index.community[a as usize] == index.community[b as usize];
            let rare: f64 =
                symbols[i].intersection(&symbols[j]).map(|s| 1. / index.by_name.get(*s).map_or(1, |v| v.len().max(1)) as f64).sum();
            let x = links[i][j];
            let y = links[j][i];
            if community || rare > 0. || x + y > 0. {
                out.push(json!([i, j, community as u8, x, y, rare]));
            }
        }
    }
    out
}
