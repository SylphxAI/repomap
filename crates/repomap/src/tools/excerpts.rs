//! Compact CLI view of already ranked search hits. Snippet text can be
//! truncated, so use its line numbers only and copy from verified source.
use repomap_core::{query::SearchResult, Index};
use std::collections::HashSet;
use std::fmt::Write;

pub(super) fn render(index: &Index, result: &SearchResult, tokens: usize) -> Result<String, String> {
    let budget = tokens.saturating_mul(4);
    let mut out = String::new();
    let mut shown = HashSet::new();
    if result.deferred_files > 0 {
        let note = format!("{} files deferred\n", result.deferred_files);
        if note.len() <= budget {
            out.push_str(&note);
        }
    }
    if result.hits.is_empty() && out.len() + "No matches.\n".len() <= budget {
        out.push_str("No matches.\n");
    }
    for (rank, hit) in result.hits.iter().enumerate() {
        let remaining = budget - out.len();
        let mut header = format!("{}:{}-{}", hit.file, hit.start, hit.end);
        let (start, end) = if let Some(sym) = &hit.symbol {
            let _ = write!(header, " {}", sym.name);
            (sym.line, sym.end)
        } else {
            (hit.start, hit.end)
        };
        header.push('\n');
        if header.len() > remaining {
            break;
        }
        // Share space across hits, giving the top hit up to 64 tokens even
        // when an even split would leave nothing but headings.
        let share = remaining / (result.hits.len() - rank).min(3);
        let mut room = share.max(256).min(remaining).saturating_sub(header.len());
        let file = index.path_ix[&hit.file];
        let source = index.verified_source(file).map_err(|e| e.to_string())?;
        let lines: Vec<_> = source.lines().take(end as usize).skip(start.saturating_sub(1) as usize).map(str::trim_end).collect();
        // A narrowed site takes precedence over term counts. Expand within
        // its owning declaration, not just the original one-line match.
        let focus = if (start, end) == (hit.start, hit.end) { hit.snippet.get(1).map_or(hit.start, |s| s.0) } else { hit.start };
        let mut selected = Vec::new();
        for i in around(focus.saturating_sub(start) as usize, lines.len()) {
            let n = start + i as u32;
            let line = lines[i];
            if line.is_empty() || shown.contains(&(file, n)) {
                continue;
            }
            let cost = line.len() + n.ilog10() as usize + 3; // digits, separator and newline
            if cost > room {
                // Skip an oversized match or declaration, but don't fill
                // spare bytes with unrelated short lines far from the match.
                if i != 0 && n != focus {
                    break;
                }
                continue;
            }
            selected.push((n, line));
            shown.insert((file, n));
            room -= cost;
        }
        // Keep at least the first location for e.g. a minified one-liner.
        if rank == 0 || !selected.is_empty() {
            out.push_str(&header);
            selected.sort_unstable_by_key(|&(n, _)| n);
            for (n, line) in selected {
                let _ = writeln!(out, "{n}|{line}");
            }
        }
    }
    Ok(out)
}

/// Try the match, the declaration, then alternate above and below the match.
fn around(center: usize, len: usize) -> impl Iterator<Item = usize> {
    let neighbors = (1..len).flat_map(move |d| [center.checked_sub(d), Some(center + d)]).flatten();
    [center, 0].into_iter().chain(neighbors).filter(move |&i| i < len)
}
