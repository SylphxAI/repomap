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
