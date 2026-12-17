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

fn sp(status: &str) -> StoreProduct {
    StoreProduct { gid: "gid://shopify/Product/9".into(), title: "店裡的新名稱".into(), handle: "h".into(), status: status.into() }
}

#[test]
fn only_a_draft_can_be_activated() {
    // 使用者 2026-12-17：下架＝改成草稿；重新上架＝用網址代碼找到同一件、改回上架中（名稱可能改過，不比對名稱）
    assert_eq!(draft_to_activate("h", Some(sp("DRAFT"))).unwrap().title, "店裡的新名稱");
    let active = draft_to_activate("h", Some(sp("ACTIVE"))).unwrap_err();
    assert!(active.contains("已經是上架中"), "{}", active);
    let archived = draft_to_activate("h", Some(sp("ARCHIVED"))).unwrap_err();
    assert!(archived.contains("封存"), "{}", archived);
    let gone = draft_to_activate("gone-h", None).unwrap_err();
    assert!(gone.contains("gone-h") && gone.contains("找不到"), "{}", gone);
}

#[test]
fn activation_target_must_still_be_the_same_draft() {
    // 確認框開著時商品被改：按確定前再查一次，不是同一件或已不是草稿就不改
    assert!(same_draft_still(&sp("DRAFT"), "gid://shopify/Product/9").is_ok());
    assert!(same_draft_still(&sp("DRAFT"), "gid://shopify/Product/1").is_err());
    assert!(same_draft_still(&sp("ACTIVE"), "gid://shopify/Product/9").is_err());
}
