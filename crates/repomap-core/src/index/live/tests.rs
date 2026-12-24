use super::*;
use std::fs;

#[test]
fn overlay_equals_clean_rebuild_and_never_escapes_request() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("store.ts");
    let src = "export function refundInvoice() { return lookupInvoice(); }";
    fs::write(&path, src).unwrap();
    fs::write(root.join("db.ts"), "export function lookupInvoice() { return 1; }").unwrap();
    fs::write(root.join("client.ts"), "import { refundInvoice } from './store';\nrefundInvoice();").unwrap();
    fs::write(root.join("cli.py"), "requests.get('/v1/invoices')").unwrap();
    let mut live = LiveIndex::build(root).unwrap();
    let query = "refundInvoice";
    let original = live.query(query, 10, None).unwrap();
    assert_eq!(original.hits[0].file, "store.ts");
    assert_eq!(original.hits[0].impact[0].line, 2);
    assert_eq!(original.hits[0].uses[0].file, "db.ts");
    for edit in [
        "\n\nexport function sendReceipt() { return '💳'; }",
        "function lookupInvoice() {}",
        "app.get('/v1/invoices', handler)",
        "/* utf8 付款 */",
    ] {
        fs::write(&path, edit).unwrap();
        let mut fresh = LiveIndex::build(root).unwrap();
        fs::write(&path, src).unwrap();
        for q in [query, "lookupInvoice", "sendReceipt", "get invoices", "store.ts"] {
            let edited = live.query(q, 10, Some(("store.ts", edit))).unwrap();
            assert_eq!(edited, fresh.query(q, 10, None).unwrap());
            assert_eq!(live.query(query, 10, None).unwrap(), original);
        }
    }
    for bad in ["../store.ts", "./store.ts", "missing", ""] {
        assert!(live.query(query, 1, Some((bad, src))).is_err());
    }
    assert_eq!(live.query(query, 10, None).unwrap(), original);
}
