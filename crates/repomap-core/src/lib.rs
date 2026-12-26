//! repomap core: a map of your codebase for AI agents.
//!
//! Walks a repository (respecting `.gitignore`), parses code with
//! tree-sitter, links imports and calls into a graph, ranks files with
//! PageRank, groups them into Louvain communities, and indexes AST chunks
//! with BM25 and, when the model is installed, a static code embedding. Queries: map, search, context, trace, impact.

pub mod bm25;
pub mod contracts;
pub mod db;
pub mod export;
mod fast_hash;
pub mod graph;
pub mod index;
// Only the compiler-generated ABI boundary needs FFI. Graph code forbids unsafe.
// `damp_bits`/`damp_product` remain linked for `graph.lock` and verified by test against `0.85f32 * r`.
#[cfg_attr(not(test), allow(dead_code))]
mod kernels {
    include!(concat!(env!("OUT_DIR"), "/kernels.rs"));
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[allow(dead_code, unused_unsafe)]
mod policy_abi {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/native/librepomap_policy.rs"));
}
pub(crate) mod policy_kernels {
    #[inline]
    pub(crate) fn color_tier(score: u32) -> u64 {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        // SAFETY: pinned SysV Silex staticlib, pure u64 scalar, total with zero preconditions.
        unsafe {
            crate::policy_abi::repomap_policy_color_tier(u64::from(score))
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            if score >= 85 {
                4
            } else if score >= 70 {
                3
            } else if score >= 55 {
                2
            } else if score >= 40 {
                1
            } else {
                0
            }
        }
    }
    #[inline]
    pub(crate) fn clamp_points(score: u32, max_points: u32) -> u32 {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        // SAFETY: pinned SysV Silex staticlib, pure u64 scalars, total with zero preconditions.
        unsafe {
            crate::policy_abi::repomap_policy_clamp_points(u64::from(score), u64::from(max_points)) as u32
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            score.min(max_points)
        }
    }
    #[inline]
    pub(crate) fn badge_width(char_len: usize) -> u32 {
        assert!(char_len <= 1024);
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        // SAFETY: pinned SysV Silex staticlib, pure u64 scalar, char_len <= 1024 checked above.
        unsafe {
            crate::policy_abi::repomap_policy_badge_width(char_len as u64) as u32
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            (((char_len as u64 * 13) + 1) / 2 + 10) as u32
        }
    }
    #[inline]
    pub(crate) fn valid_replacement(repl_len: usize, has_nul: bool) -> bool {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        // SAFETY: pinned SysV Silex staticlib, pure u64 scalars, has_nul in {0, 1}.
        unsafe {
            crate::policy_abi::repomap_policy_valid_replacement(repl_len as u64, u64::from(has_nul)) == 1
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            repl_len > 0 && repl_len <= 1_000_000 && !has_nul
        }
    }
    #[inline]
    pub(crate) fn valid_byte_range(start: usize, end: usize, source_len: usize) -> bool {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        // SAFETY: pinned SysV Silex staticlib, pure u64 scalars, total with zero preconditions.
        unsafe {
            crate::policy_abi::repomap_policy_valid_byte_range(start as u64, end as u64, source_len as u64) == 1
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            start <= end && end <= source_len
        }
    }
}
pub mod lang;
pub mod multirepo;
pub mod parse;
pub mod qterms;
pub mod query;
pub mod scip;
pub mod score;
pub mod semantic;
pub use mcp_kit::search as tokenize;
pub mod surgery;
pub mod tune;
pub mod workspace_graph;

pub use index::{BuildOptions, Index};
pub use query::{ContextOptions, Direction, ImpactOptions, MapOptions, SearchOptions, TraceOptions};
