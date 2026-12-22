//! Standalone Kani crate: compile the same source modules as the indexer,
//! resolver and map renderer, without linking the tree-sitter C grammars.
#![cfg(kani)]

#[path = "query/map/budget.rs"]
mod budget;
#[path = "index/containment.rs"]
mod containment;
#[path = "graph/stem.rs"]
mod stem;

#[kani::proof]
fn exact_map_budget() {
    let (chars, note, tokens): (usize, usize, usize) = kani::any();
    let capacity = 4 * tokens as u128;
    assert_eq!(budget::fits(chars, note, tokens), capacity >= chars as u128 && capacity - chars as u128 >= note as u128);
}

// Arbitrary valid UTF-8 prefixes, including empty strings and embedded slashes.
fn path(bytes: &[u8]) -> &str {
    let n: usize = kani::any();
    kani::assume(n <= bytes.len());
    let s = std::str::from_utf8(&bytes[..n]);
    kani::assume(s.is_ok());
    s.unwrap()
}

#[kani::proof]
#[kani::unwind(8)]
fn fixture_directory_boundary() {
    let a: [u8; 6] = kani::any();
    let b: [u8; 4] = kani::any();
    let (file, dir) = (path(&a), path(&b));
    let expected = file.strip_prefix(dir).is_some_and(|tail| tail.starts_with('/'));
    assert_eq!(containment::under(file, dir), expected);
}

#[kani::proof]
#[kani::unwind(8)]
fn resolver_stem_utf8() {
    let bytes: [u8; 6] = kani::any();
    let file = path(&bytes);
    // Forward byte scan: only the first dot after the last slash counts.
    let mut end = file.len();
    for (i, &byte) in file.as_bytes().iter().enumerate() {
        if byte == b'/' {
            end = file.len();
        } else if byte == b'.' && end == file.len() {
            end = i;
        }
    }
    assert_eq!(stem::strip_ext(file), &file[..end]);
}
