//! Agent-readiness score: how easy is this repository for an AI agent to
//! work in? Eight checks, 100 points, each with concrete fixes.

use crate::index::{Index, Role};
use crate::lang::Lang;
use serde::Serialize;
use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;

pub const BADGE_BASE: &str = "https://mark.sylphx.com/badge/";
pub const BADGE_LINK: &str = "https://github.com/SylphxAI/repomap#agent-readiness-score";

#[derive(Debug, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub name: &'static str,
    pub score: u32,
    pub max: u32,
    pub detail: String,
    /// (points this fix would add, what to do)
    pub fixes: Vec<(u32, String)>,
}

#[derive(Debug, Serialize)]
pub struct Score {
    pub score: u32,
    pub color: &'static str,
    pub badge_url: String,
    pub badge_markdown: String,
    pub checks: Vec<Check>,
}

fn read(root: &Path, rel: &str) -> Option<String> {
    std::fs::read_to_string(root.join(rel)).ok()
}

fn exists(root: &Path, rel: &str) -> bool {
    root.join(rel).exists()
}

pub fn color_for(score: u32) -> &'static str {
    match crate::policy_kernels::color_tier(score) {
        4 => "brightgreen",
        3 => "green",
        2 => "yellow",
        1 => "orange",
        _ => "red",
    }
}

fn color_hex(color: &str) -> &'static str {
    match color {
        "brightgreen" => "#4c1",
        "green" => "#97ca00",
        "yellow" => "#dfb317",
        "orange" => "#fe7d37",
        _ => "#e05d44",
    }
}

/// A self-contained, shields-style SVG badge (no network needed to render).
pub fn badge_svg(score: u32) -> String {
    let label = "agent-ready";
    let value = format!("{score}/100");
    // Verdana 11px averages about 6.5px per character in these strings.
    let w = |t: &str| crate::policy_kernels::badge_width(t.len());
    let (lw, vw) = (w(label), w(&value));
    let total = lw + vw;
    let color = color_hex(color_for(score));
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{total}" height="20" role="img" aria-label="{label}: {value}"><title>{label}: {value}</title><linearGradient id="s" x2="0" y2="100%"><stop offset="0" stop-color="#bbb" stop-opacity=".1"/><stop offset="1" stop-opacity=".1"/></linearGradient><clipPath id="r"><rect width="{total}" height="20" rx="3" fill="#fff"/></clipPath><g clip-path="url(#r)"><rect width="{lw}" height="20" fill="#555"/><rect x="{lw}" width="{vw}" height="20" fill="{color}"/><rect width="{total}" height="20" fill="url(#s)"/></g><g fill="#fff" text-anchor="middle" font-family="Verdana,Geneva,DejaVu Sans,sans-serif" font-size="11"><text x="{lx}" y="15" fill="#010101" fill-opacity=".3">{label}</text><text x="{lx}" y="14">{label}</text><text x="{vx}" y="15" fill="#010101" fill-opacity=".3">{value}</text><text x="{vx}" y="14">{value}</text></g></svg>"##,
        lx = lw / 2,
        vx = lw + vw / 2,
    )
}

/// Markdown for a badge image (hosted on mark.sylphx.com, or a committed SVG file).
pub fn badge_markdown(score: u32, image: &str) -> String {
    format!("[![agent-ready {score}/100]({image})]({BADGE_LINK})")
}

pub fn badge_url(score: u32) -> String {
    format!("{BADGE_BASE}agent--ready-{score}%2F100-{}", color_for(score))
}

impl Score {
    pub fn text(&self) -> String {
        let mut o = String::new();
        let _ = writeln!(o, "# Agent-readiness: {}/100 ({})\n", self.score, self.color);
        for c in &self.checks {
            let mark = if c.score == c.max {
                "✓"
            } else if c.score * 2 >= c.max {
                "~"
            } else {
                "✗"
            };
            let _ = writeln!(o, "  {mark} {:<22} {:>2}/{:<2}  {}", c.name, c.score, c.max, c.detail);
        }
        let mut fixes: Vec<&(u32, String)> = self.checks.iter().flat_map(|c| c.fixes.iter()).collect();
        fixes.sort_by_key(|a| std::cmp::Reverse(a.0));
        if !fixes.is_empty() {
            let _ = writeln!(o, "\n## Fixes (most points first)");
            for (i, (p, f)) in fixes.iter().enumerate() {
                let _ = writeln!(o, "{}. +{p}  {f}", i + 1);
            }
        }
        let _ = writeln!(o, "\n## Badge\n{}", self.badge_markdown);
        o
    }
}

/// Replace an existing agent-ready badge in `readme` (between
/// `<!-- repomap:agent-ready -->` markers, or any mark.sylphx.com agent-ready
/// badge). Returns the new text, or None when nothing was found to replace.
pub fn update_badge(readme: &str, markdown: &str, insert: bool) -> Option<String> {
    let start = "<!-- repomap:agent-ready -->";
    let end = "<!-- /repomap:agent-ready -->";
    if let (Some(a), Some(b)) = (readme.find(start), readme.find(end)) {
        if a < b {
            return Some(format!("{}{start}{markdown}{end}{}", &readme[..a], &readme[b + end.len()..]));
        }
    }
    let re = regex::Regex::new(
        r"\[!\[agent-ready[^\]]*\]\((?:https://mark\.sylphx\.com/badge/agent--ready-[^)]*|[^)]*agent-ready\.svg)\)\]\([^)]*\)",
    )
    .unwrap();
    if re.is_match(readme) {
        return Some(re.replace(readme, regex::NoExpand(markdown)).to_string());
    }
    if insert {
        return Some(insert_badge(readme, &format!("{start}{markdown}{end}")));
    }
    None
}

/// A badge is a linked image (`[![..](..)](..)` or `<a ..><img ..></a>`); a bare
/// image such as a hero banner is not.
fn is_badge_line(line: &str) -> bool {
    let l = line.trim_start();
    l.starts_with("[![") || (l.starts_with("<a ") && l.contains("<img"))
}

/// Place a new badge line: at the end of the first badge row (a run of
/// badge lines, e.g. inside a centered `<div>` header), else right under the
/// first H1, else at the top.
fn insert_badge(readme: &str, block: &str) -> String {
    let lines: Vec<&str> = readme.lines().collect();
    let head = lines.len().min(60);
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 2);
    if let Some(first) = (0..head).find(|&i| is_badge_line(lines[i])) {
        let mut last = first;
        while last + 1 < lines.len() && is_badge_line(lines[last + 1]) {
            last += 1;
        }
        out.extend(lines[..=last].iter().map(|l| l.to_string()));
        out.push(block.to_string());
        out.extend(lines[last + 1..].iter().map(|l| l.to_string()));
    } else if let Some(h1) = (0..head).find(|&i| {
        let t = lines[i].trim_start();
        (t.starts_with("# ") || t.to_ascii_lowercase().starts_with("<h1")) && !t.starts_with("##")
    }) {
        out.extend(lines[..=h1].iter().map(|l| l.to_string()));
        out.push(String::new());
        out.push(block.to_string());
        let rest = &lines[h1 + 1..];
        let skip = rest.iter().take_while(|l| l.trim().is_empty()).count();
        if skip < rest.len() {
            out.push(String::new());
        }
        out.extend(rest[skip..].iter().map(|l| l.to_string()));
    } else {
        out.push(block.to_string());
        out.push(String::new());
        out.extend(lines.iter().map(|l| l.to_string()));
    }
    let mut text = out.join("\n");
    if readme.ends_with('\n') {
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserts_into_the_badge_row_or_under_the_title() {
        let b = "<!-- repomap:agent-ready -->X<!-- /repomap:agent-ready -->";
        let centered = "<div align=\"center\">\n\n# tool\n\n**One line.**\n\n[![npm](n.svg)](n)\n[![CI](c.svg)](c)\n\n[Docs](d)\n</div>\n";
        assert_eq!(
            insert_badge(centered, b),
            "<div align=\"center\">\n\n# tool\n\n**One line.**\n\n[![npm](n.svg)](n)\n[![CI](c.svg)](c)\n<!-- repomap:agent-ready -->X<!-- /repomap:agent-ready -->\n\n[Docs](d)\n</div>\n"
        );
        // A hero image is not a badge row.
        let hero = "<div align=\"center\">\n\n<img src=\"hero.png\" width=\"820\" />\n\n<h1 hidden>tool</h1>\n\nLead.\n\n[![npm](n.svg)](n)\n[![license](l.svg)](LICENSE)\n\n[Install](#install)\n</div>\n";
        assert!(insert_badge(hero, b).contains("[![license](l.svg)](LICENSE)\n<!-- repomap:agent-ready -->X"));
        assert_eq!(insert_badge("# tool\n\nText.\n", b), "# tool\n\n<!-- repomap:agent-ready -->X<!-- /repomap:agent-ready -->\n\nText.\n");
        assert_eq!(insert_badge("Plain text.\n", b), "<!-- repomap:agent-ready -->X<!-- /repomap:agent-ready -->\n\nPlain text.\n");
    }

    #[test]
    fn badge_helpers() {
        assert_eq!(badge_url(87), "https://mark.sylphx.com/badge/agent--ready-87%2F100-brightgreen");
        assert_eq!(color_for(60), "yellow");
        let md = "[![agent-ready 90/100](https://mark.sylphx.com/badge/agent--ready-90%2F100-brightgreen)](x)";
        let r = update_badge("# T\n<!-- repomap:agent-ready -->old<!-- /repomap:agent-ready -->\nbody", md, false).unwrap();
        assert!(r.contains(md) && !r.contains("old"));
        let r2 =
            update_badge("# T\n[![agent-ready 50/100](https://mark.sylphx.com/badge/agent--ready-50%2F100-orange)](y) more", md, false)
                .unwrap();
        assert!(r2.contains("90%2F100") && r2.ends_with(" more"));
        assert!(update_badge("# T\nnothing", md, false).is_none());
        let stat = badge_markdown(91, ".github/agent-ready.svg");
        assert!(update_badge(&r2, &stat, false).unwrap().contains(".github/agent-ready.svg"));
        let svg = badge_svg(91);
        assert!(svg.starts_with("<svg") && svg.contains("91/100") && svg.contains("#4c1"));
        assert!(update_badge("# T\nnothing", md, true).unwrap().starts_with("# T\n\n<!-- repomap:agent-ready -->"));
    }

    #[test]
    fn scores_fixture() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixture");
        let idx = Index::build(&root, &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let s = idx.agent_score();
        assert_eq!(s.checks.len(), 8);
        assert_eq!(s.checks.iter().map(|c| c.max).sum::<u32>(), 100);
        assert!(s.score < 100);
        assert!(s.text().contains("## Fixes"));
    }

    #[test]
    fn silex_policy_kernels_match_spec_across_boundaries() {
        for s in 0..=120 {
            let expected = match s {
                85.. => "brightgreen",
                70..=84 => "green",
                55..=69 => "yellow",
                40..=54 => "orange",
                _ => "red",
            };
            assert_eq!(color_for(s), expected, "score={s}");
            assert_eq!(crate::policy_kernels::clamp_points(s, 100), s.min(100));
        }
        for len in 0..=128usize {
            assert_eq!(crate::policy_kernels::badge_width(len), (len as f32 * 6.5 + 10.0).round() as u32);
        }
        assert!(!crate::policy_kernels::valid_replacement(0, false));
        assert!(!crate::policy_kernels::valid_replacement(10, true));
        assert!(!crate::policy_kernels::valid_replacement(1_000_001, false));
        assert!(crate::policy_kernels::valid_replacement(1_000_000, false));
        assert!(!crate::policy_kernels::valid_byte_range(5, 4, 10));
        assert!(!crate::policy_kernels::valid_byte_range(0, 11, 10));
        assert!(crate::policy_kernels::valid_byte_range(0, 10, 10));
    }
}

mod checks;
