use super::wire::{Document, Multi, Occurrence, Single, Typed};
use super::*;
use crate::BuildOptions;
use prost::Message;
use std::fs;

const DECL: &str = "export function save() {}\n";
const CLIENT: &str = "export function run() {\n  /* 😀 */ persist();\n}\n";

fn occ(id: &str, roles: i32, range: &[i32]) -> Occurrence {
    Occurrence { symbol: id.into(), roles, legacy: range.to_vec(), typed: None }
}

fn payload(embedded: bool, ambiguous: bool) -> Vec<u8> {
    let decl = occ("id/save", 1, &[0, 16, 20]);
    let mut uses = vec![
        occ("id/run", 1, &[0, 16, 0, 19]),
        occ("local 7", 0, &[0, 16, 19]),
        occ("id/save", 64, &[0, 0, 1]),
        Occurrence { typed: Some(Typed::Single(Single { line: 1, start: 11, end: 18 })), ..occ("id/save", 8, &[0, 99, 100]) },
    ];
    if ambiguous {
        uses.push(occ("id/save", 1, &[1, 11, 18]));
    }
    let mut bytes = vec![10, 0, 26, 0];
    for (path, src, occurrences) in [("client.ts", CLIENT, uses), ("api.ts", DECL, vec![decl])] {
        bytes.push(18);
        Document { path: path.into(), text: if embedded { src.into() } else { String::new() }, encoding: 2, occurrences }
            .encode_length_delimited(&mut bytes)
            .unwrap();
    }
    bytes
}

fn fixture(root: &Path) -> Index {
    fs::write(root.join("api.ts"), DECL).unwrap();
    fs::write(root.join("client.ts"), CLIENT).unwrap();
    Index::build(root, &BuildOptions { use_cache: false, ..Default::default() }).unwrap()
}

#[test]
fn role_preserving_references_recheck_source_on_both_sides() {
    let temp = tempfile::tempdir().unwrap();
    let idx = fixture(temp.path());
    let id = idx.by_name["save"][0];
    let run = idx.by_name["run"][0];
    let db = Database::load(payload(true, false).as_slice(), &HashMap::new()).unwrap();
    let refs = db.lookup(&idx, id, 10).unwrap();
    assert_eq!(refs.definition.file, "api.ts");
    assert_eq!(refs.incoming.len(), 1);
    assert_eq!(refs.incoming[0].roles, 8);
    assert_eq!(refs.incoming[0].at.column, "  /* 😀 */ ".len() + 1);
    assert!(refs.render().contains("client.ts:2:"));
    let client = db.lookup(&idx, run, 10).unwrap();
    assert_eq!(client.outgoing.len(), 1);
    assert_eq!(client.outgoing[0].definition, refs.definition);
    assert_eq!(client.outgoing[0].site.at, refs.incoming[0].at);
    assert!(db.lookup(&idx, id, 0).unwrap().incoming.is_empty());
    fs::write(temp.path().join("client.ts"), CLIENT.replace("persist", "another")).unwrap();
    assert!(db.lookup(&idx, id, 10).unwrap().incoming.is_empty());
    assert!(db.lookup(&idx, run, 10).is_none());
    fs::write(temp.path().join("api.ts"), DECL.replace("save", "load")).unwrap();
    assert!(db.lookup(&idx, id, 10).is_none());
}

#[test]
fn malformed_ambiguous_and_unverified_inputs_are_not_resolved() {
    let temp = tempfile::tempdir().unwrap();
    let idx = fixture(temp.path());
    let id = idx.by_name["save"][0];
    let mut malformed = payload(true, false);
    malformed.pop();
    assert!(Database::load(malformed.as_slice(), &HashMap::new()).is_err());
    for bytes in [payload(true, true), payload(false, false)] {
        assert!(Database::load(bytes.as_slice(), &HashMap::new()).unwrap().lookup(&idx, id, 10).is_none());
    }
    let mut bytes = vec![18];
    Document { path: "../escape".into(), ..Default::default() }.encode_length_delimited(&mut bytes).unwrap();
    assert!(Database::load(bytes.as_slice(), &HashMap::new()).is_err());
}

#[test]
fn sidecar_is_bound_to_artifact_and_cache_invalidation() {
    let temp = tempfile::tempdir().unwrap();
    let idx = fixture(temp.path());
    let id = idx.by_name["save"][0];
    let bytes = payload(false, false);
    let path = temp.path().join("index.scip");
    let side = temp.path().join("index.scip.sha256");
    fs::write(&path, &bytes).unwrap();
    let sidecar =
        format!("{:x}  index.scip\n{:x}  api.ts\n{:x}  client.ts\n", Sha256::digest(&bytes), Sha256::digest(DECL), Sha256::digest(CLIENT));
    fs::write(&side, sidecar).unwrap();
    let db = store::cached(&path).unwrap();
    assert_eq!(db.lookup(&idx, id, 10).unwrap().incoming.len(), 1);
    fs::write(&path, payload(true, false)).unwrap();
    assert!(store::cached(&path).is_err());
    fs::remove_file(side).unwrap();
    assert!(store::cached(&path).unwrap().lookup(&idx, id, 10).is_some());
}

#[test]
fn typed_ranges_override_legacy_and_respect_unicode_boundaries() {
    let mut o = occ("id", 1, &[0, 1, 3]);
    o.typed = Some(Typed::Multi(Multi { line: 1, start: 3, end_line: 1, end: 4 }));
    assert_eq!(o.identifier(), Some((2, 3, 4)));
    assert_eq!(byte_at("😀z", 1, 1), None);
    assert_eq!(byte_at("😀z", 1, 2), None);
    assert_eq!(byte_at("😀z", 2, 2), Some(4));
    assert_eq!(byte_at("😀z", 1, 3), Some(4));
    assert_eq!(byte_at("😀z", 1, 0), None);
    assert_eq!(occ("id", 1, &[-1, 2, 3]).identifier(), None);
    assert_eq!(occ("id", 1, &[0, 3, 3]).identifier(), None);
}
