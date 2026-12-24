use std::process::Command;
use tempfile::TempDir;

fn search(root: &TempDir, query: &str, flags: &[&str]) -> String {
    let cache = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_repomap"))
        .current_dir(root)
        .env("REPOMAP_EMBED", "0")
        .env("REPOMAP_CACHE_DIR", cache.path())
        .args(["search", query])
        .args(flags)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

fn packages() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    let mut body = String::from("def invoice(parcel, scales):\n    charge = 0\n");
    for i in 0..40 {
        body.push_str(&format!("    charge += scales[{i}]\n"));
    }
    body.push_str("    kg = parcel.grams / 1000\n    if kg > 2:\n        charge += heavy_markup(kg)\n    else:\n        charge = 0\n    return charge\n");
    std::fs::write(root.path().join("parcel.py"), body).unwrap();
    std::fs::write(root.path().join("markup.py"), "def heavy_markup(weight):\n    return 3 * weight\n").unwrap();
    root
}

#[test]
fn compact_search_keeps_hit_order_short_bodies_and_late_guards() {
    let root = packages();
    let query = "invoice heavy_markup";
    let json = search(&root, query, &["--json"]);
    assert_eq!(json, search(&root, query, &["--json", "--tokens", "64"]));
    let ranked: serde_json::Value = serde_json::from_str(&json).unwrap();
    let compact = search(&root, query, &["--tokens", "64"]);
    let regular = search(&root, query, &[]);
    assert!(regular.starts_with("# Search: invoice heavy_markup\n"));
    assert!(compact.len() <= 256 && compact.len() < regular.len());
    assert!(!compact.contains(query));
    assert!(compact.starts_with(ranked["hits"][0]["file"].as_str().unwrap()));
    assert!(compact.contains("markup.py:1-2 heavy_markup\n1|def heavy_markup(weight):\n2|    return 3 * weight\n"));
    assert!(compact.contains("parcel.py:1-48 invoice\n1|def invoice(parcel, scales):\n"));
    assert!(compact.contains("44|    if kg > 2:\n45|        charge += heavy_markup(kg)\n46|    else:\n"));
}

#[test]
fn narrowed_site_retains_surrounding_source_not_the_issue_text() {
    let root = packages();
    let query = "invoice heavy_markup\nSee parcel.py:44. This calculation needs to be corrected for small parcels.";
    let text = search(&root, query, &["--tokens", "64", "--path", "parcel.py"]);
    assert!(text.starts_with("parcel.py:44-44 invoice\n"), "{text}");
    assert!(text.contains("43|    kg = parcel.grams / 1000\n44|    if kg > 2:\n45|        charge += heavy_markup(kg)\n"));
    assert!(!text.contains("calculation") && !text.contains("markup.py:"));
    assert_eq!(search(&root, query, &["--tokens", "64", "--path", "absent.py"]), "No matches.\n");
}

#[test]
fn caps_utf8_bytes_including_the_last_newline_without_splitting_lines() {
    let root = tempfile::tempdir().unwrap();
    let body = format!("def receipt(): return '{}'", "貨".repeat(60));
    std::fs::write(root.path().join("bill.py"), &body).unwrap();
    let header = "bill.py:1-1 receipt\n";
    let full = format!("{header}1|{body}\n");
    for tokens in [0, 3, 32, full.len().div_ceil(4) - 1, full.len().div_ceil(4)] {
        let text = search(&root, "receipt", &["--tokens", &tokens.to_string()]);
        let bytes = tokens * 4;
        assert_eq!(
            text,
            if bytes >= full.len() {
                &full
            } else if bytes >= header.len() {
                header
            } else {
                ""
            }
        );
    }
}
