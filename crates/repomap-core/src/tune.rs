//! Search ranking knobs. `REPOMAP_TUNE="name=value,..."` overrides them for
//! experiments; the defaults are the shipped values.

use std::sync::OnceLock;

#[derive(Debug, Clone, Copy)]
pub struct Tune {
    /// Candidates per ranked list.
    pub cand: usize,
    /// Reciprocal-rank-fusion constant.
    pub k: f32,
    /// Weight of the whole-query embedding list.
    pub wd: f32,
    /// Weight of the title embedding list (0 = off).
    pub wh: f32,
    /// Weight of the identifiers-and-code-spans embedding list (0 = off).
    pub wc: f32,
    /// Weight of the exact-identifier symbol list (0 = off).
    pub wi: f32,
    /// BM25 weight of a query term that comes from an extracted identifier.
    pub wt: f32,
    /// Weight of the file-level BM25 list (0 = off).
    pub wf: f32,
    /// BM25 k1 at file level.
    pub k1f: f32,
    /// Weight of a file's further chunks (decayed sum); the previous rule when `agg` is 0.
    pub lam: f32,
    /// 1 = max plus decayed sum, 0 = previous coherence boost.
    pub agg: f32,
    /// Decay of a file's further result chunks.
    pub dec: f32,
    /// Boost for query words in a file's name or folder.
    pub pw: f32,
    /// Boost for a file path or module the query names.
    pub mw: f32,
    /// Keep this many query terms with the largest weight times idf (0 = all).
    pub qcap: usize,
    /// An identifier naming more symbols than this is too common to count.
    pub symcap: usize,
}

impl Default for Tune {
    fn default() -> Self {
        // Frozen on the disjoint 300-instance tuning split, before Verified.
        Tune {
            cand: 200,
            k: 20.0,
            wd: 1.0,
            wh: 1.0,
            wc: 1.0,
            wi: 1.0,
            wt: 2.0,
            wf: 2.0,
            k1f: 1.5,
            lam: 0.5,
            agg: 1.0,
            dec: 0.4,
            pw: 1.5,
            mw: 1.0,
            qcap: 48,
            symcap: 4,
        }
    }
}

// Keep the public Tune struct exhaustively constructible by existing callers.
// These additional knobs are internal to the query planner.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Profile {
    pub weights: Tune,
    pub lines: u8,
    pub intent: u8,
    pub depth: f32,
    pub flatten: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Self { weights: Tune::default(), lines: 3, intent: 0, depth: 0.0, flatten: false }
    }
}

pub fn get() -> &'static Tune {
    &settings().weights
}

fn settings() -> &'static Profile {
    static T: OnceLock<Profile> = OnceLock::new();
    T.get_or_init(|| {
        let mut p = Profile::default();
        let t = &mut p.weights;
        if let Ok(s) = std::env::var("REPOMAP_TUNE") {
            // Legacy manual weight configurations use their own within-file
            // decay. Explicit report and request options can still opt in.
            if overrides_search(&s) {
                p.intent = 0;
                p.lines = 0;
                p.depth = 0.0;
                p.flatten = false;
            }
            for kv in s.split(',') {
                let Some((k, v)) = kv.split_once('=') else { continue };
                let Ok(v) = v.trim().parse::<f32>() else { continue };
                match k.trim() {
                    "cand" => t.cand = v as usize,
                    "k" => t.k = v,
                    "wd" => t.wd = v,
                    "wh" => t.wh = v,
                    "wc" => t.wc = v,
                    "wi" => t.wi = v,
                    "wt" => t.wt = v,
                    "wf" => t.wf = v,
                    "k1f" => t.k1f = v,
                    "lam" => t.lam = v,
                    "agg" => t.agg = v,
                    "dec" => t.dec = v,
                    "intent" => p.intent = v as u8,
                    "lines" => p.lines = v as u8,
                    "depth" => p.depth = v,
                    "flatten" => p.flatten = v > 0.,
                    "pw" => t.pw = v,
                    "mw" => t.mw = v,
                    "qcap" => t.qcap = v as usize,
                    "symcap" => t.symcap = v as usize,
                    _ => {}
                }
            }
        }
        p
    })
}

/// An issue-only experiment keeps both short-query ranking stages active.
pub(crate) fn manual_search() -> bool {
    std::env::var("REPOMAP_TUNE").is_ok_and(|s| overrides_search(&s))
}

pub(crate) fn overrides_search(config: &str) -> bool {
    config
        .split(',')
        .any(|kv| !matches!(kv.split_once('=').map(|(key, _)| key.trim()), Some("issue" | "intent" | "lines" | "depth" | "flatten")))
}

/// Reports often name the relevant file or contain a stack trace. Concise
/// queries give much less context, so put more weight on semantic retrieval.
/// An explicit tuning configuration always selects the experiment verbatim.
pub(crate) fn for_query(query: &str, dense: bool, chunks: usize) -> Profile {
    profile(*settings(), query, dense, chunks, manual_search())
}

fn profile(mut p: Profile, query: &str, dense: bool, chunks: usize, manual: bool) -> Profile {
    if query.len() > 128 || query.contains(['\n', '\r']) {
        if p.depth > 0. {
            p.weights.dec = p.depth.min(1.);
        }
        return p;
    }
    p.flatten = false;
    if dense && !manual && !query.is_empty() {
        // With many competing chunks, a larger reciprocal-rank constant
        // lets several weaker signals outweigh a single top-ranked hit.
        if chunks > 20_000 {
            p.weights.k = 40.;
        } else {
            p.weights.k = 10.;
            p.weights.wd = 2.;
            p.weights.wf = 1.;
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_tune_keeps_legacy_literals_and_patterns() {
        let current: &'static Tune = get();
        let Tune { cand, k, wd, wh, wc, wi, wt, wf, k1f, lam, agg, dec, pw, mw, qcap, symcap } = *current;
        let _ = Tune { cand, k, wd, wh, wc, wi, wt, wf, k1f, lam, agg, dec, pw, mw, qcap, symcap };
    }

    #[test]
    fn issue_only_experiments_keep_short_search_enabled() {
        for config in ["issue=0", "issue=3", "issue=3,lines=1,depth=0.85", "issue=3,intent=2", " issue = 2 ,issue=1"] {
            assert!(!overrides_search(config), "{config}");
        }
        for config in ["", "wd=2", "issue=1,k=10", "wf=0,issue=2", "issue", "issues=0"] {
            assert!(overrides_search(config), "{config}");
        }
    }

    #[test]
    fn default_reports_preserve_file_slot_decay() {
        let t = Profile::default();
        let long = profile(t, "failure\nsteps", true, 5, false);
        assert_eq!(long.weights.dec, Tune::default().dec);
        assert!(!long.flatten);
        assert!(long.lines > 0);
    }

    #[test]
    fn deeper_candidates_only_apply_to_reports() {
        let t = Profile { depth: 0.85, flatten: true, ..Profile::default() };
        let short = profile(t, "find this", true, 5, false);
        let long = profile(t, "failure\nsteps", true, 5, false);
        assert_eq!(short.weights.dec, t.weights.dec);
        assert!(!short.flatten);
        assert!(long.flatten);
        assert_eq!(long.weights.dec, t.depth);
    }

    #[test]
    fn short_search_leaves_reports_and_explicit_profiles_unchanged() {
        let t = Profile::default();
        let weights = |v: Profile| (v.weights.k, v.weights.wd, v.weights.wf);
        for q in ["stack\ntrace", "summary\rbody", &"x".repeat(129), ""] {
            assert_eq!(weights(profile(t, q, true, 20_000, false)), weights(t));
        }
        let q = "where are routes registered";
        assert_eq!(weights(profile(t, q, false, 20_000, false)), weights(t));
        assert_eq!(weights(profile(t, q, true, 20_000, true)), weights(t));
        assert_eq!(weights(profile(t, q, true, 20_000, false)), (10., 2., 1.));
        assert_eq!(weights(profile(t, q, true, 20_001, false)), (40., 1., 2.));
        assert_eq!(weights(profile(t, q, true, 20_001, true)), weights(t));
    }
}
