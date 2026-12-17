use super::*;
use std::collections::BTreeMap;

fn ov(h: &str) -> BTreeMap<usize, String> {
    BTreeMap::from([(1, h.to_owned())])
}

#[test]
fn relist_handle_prefers_user_override_then_stored_else_refuses() {
    assert_eq!(relist_handle(Some("stored-h"), &BTreeMap::new()).unwrap(), "stored-h");
    assert_eq!(relist_handle(Some("stored-h"), &ov("my-h")).unwrap(), "my-h");
    assert_eq!(relist_handle(None, &ov("my-h")).unwrap(), "my-h");
    let e = relist_handle(None, &BTreeMap::new()).unwrap_err();
    assert!(e.contains("#01") && e.contains("重複"), "{}", e);
    assert!(relist_handle(None, &ov("  ")).is_err(), "空白不算");
}

#[test]
fn relist_needs_the_product_in_the_store() {
    let ok = relist_lookup_verdict("h", Some("DRAFT")).unwrap();
    assert!(ok.contains("草稿"), "{}", ok);
    assert!(relist_lookup_verdict("h", Some("ACTIVE")).unwrap().contains("上架中"));
    let e = relist_lookup_verdict("gone-h", None).unwrap_err();
    assert!(e.contains("gone-h") && e.contains("建立") && e.contains("#01"), "{}", e);
}
