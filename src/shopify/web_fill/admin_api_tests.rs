use super::*;

#[test]
fn shop_base_comes_from_store_products_url() {
    assert_eq!(shop_base_from_admin_url("https://admin.shopify.com/store/example-shop/products").unwrap(), "https://example-shop.myshopify.com");
    assert!(shop_base_from_admin_url("https://admin.shopify.com/products").is_err());
    assert!(shop_base_from_admin_url("https://admin.shopify.com/store/a.b/products").is_err());
}

#[test]
fn gid_number_accepts_only_digits() {
    assert_eq!(gid_number("gid://shopify/MediaImage/47767537156344"), Some("47767537156344"));
    assert_eq!(gid_number("gid://shopify/MediaImage/12 OR id:3"), None);
    assert_eq!(gid_number(""), None);
}

#[test]
fn credentials_debug_never_shows_values() {
    let c = Credentials { client_id: "id-value".into(), client_secret: "secret-value".into() };
    let s = format!("{:?}", c);
    assert!(!s.contains("id-value") && !s.contains("secret-value"), "{}", s);
}

#[test]
fn graphql_errors_are_failures() {
    assert!(check_graphql(true, json!({"errors": [{"message": "x"}]})).is_err());
    assert!(check_graphql(false, json!({"data": null})).is_err());
    assert!(check_graphql(true, json!({"data": {}, "errors": null})).is_ok());
}

#[test]
fn files_nonempty_reads_nodes() {
    assert!(files_nonempty(&json!({"data": {"files": {"nodes": [{"id": "gid://shopify/MediaImage/1"}]}}})).unwrap());
    assert!(!files_nonempty(&json!({"data": {"files": {"nodes": []}}})).unwrap());
    assert!(files_nonempty(&json!({"data": {}})).is_err());
}

#[test]
fn file_delete_reports_user_errors() {
    let ok = json!({"data": {"fileDelete": {"deletedFileIds": ["gid://shopify/MediaImage/1"], "userErrors": []}}});
    assert_eq!(parse_file_delete(&ok).unwrap(), vec!["gid://shopify/MediaImage/1"]);
    let bad = json!({"data": {"fileDelete": {"deletedFileIds": null,
        "userErrors": [{"field": ["fileIds"], "message": "File does not exist", "code": "FILE_DOES_NOT_EXIST"}]}}});
    assert!(parse_file_delete(&bad).is_err());
}

#[test]
fn product_media_ids_are_parsed() {
    let ok = json!({"data": {"product": {"media": {"nodes": [{"id": "gid://shopify/MediaImage/1"}, {"id": "gid://shopify/MediaImage/2"}]}}}});
    assert_eq!(parse_product_media(&ok).unwrap(), vec!["gid://shopify/MediaImage/1", "gid://shopify/MediaImage/2"]);
    assert!(parse_product_media(&json!({"data": {"product": null}})).unwrap().is_empty());
    assert!(parse_product_media(&json!({"data": {}})).is_err());
    assert!(parse_product_media(&json!({"data": {"product": {}}})).is_err());
}

#[test]
fn file_update_parses_per_file_errors() {
    let items = vec![
        ("gid://shopify/MediaImage/1".to_owned(), "a".to_owned()),
        ("gid://shopify/MediaImage/2".to_owned(), "b".to_owned()),
    ];
    let ok = json!({"data": {"fileUpdate": {"files": [], "userErrors": []}}});
    assert!(parse_file_update(&ok, &items).iter().all(|(_, r)| r.is_ok()));
    let bad = json!({"data": {"fileUpdate": {"files": [], "userErrors": [
        {"field": ["files", "1", "alt"], "message": "too long", "code": "TOO_LONG"}]}}});
    let r = parse_file_update(&bad, &items);
    assert!(r[0].1.is_ok() && r[1].1.is_err());
}

#[test]
fn tags_add_user_errors_are_failures() {
    assert!(parse_tags_add(&json!({"data": {"tagsAdd": {"node": {"id": "gid://shopify/Product/1"}, "userErrors": []}}})).is_ok());
    assert!(parse_tags_add(&json!({"data": {"tagsAdd": {"node": null, "userErrors": [{"field": ["id"], "message": "not found"}]}}})).is_err());
    assert!(parse_tags_add(&json!({"data": {}})).is_err(), "格式不符不可當成功");
}

#[test]
fn product_tags_are_read_back() {
    let body = json!({"data": {"product": {"tags": ["精選團購", "測試標籤乙"]}}});
    assert_eq!(parse_product_tags(&body).unwrap(), vec!["精選團購".to_owned(), "測試標籤乙".to_owned()]);
    assert!(parse_product_tags(&json!({"data": {"product": null}})).is_err(), "商品不存在要報錯");
}

/// 實機：讀這個 App 目前有哪些權限（只讀）。`cargo test e2e_print_access_scopes -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn e2e_print_access_scopes() {
    let api = AdminApi::from_env().await.unwrap();
    println!("scopes: {:?}", api.access_scopes().await.unwrap());
}

#[test]
fn product_identity_is_read_or_error() {
    let body = json!({"data": {"product": {"handle": "jp-b0hfjbnhfl", "createdAt": "2026-12-17T02:05:00Z"}}});
    assert_eq!(parse_product_identity(&body).unwrap(), ("jp-b0hfjbnhfl".to_owned(), "2026-12-17T02:05:00Z".to_owned()));
    assert!(parse_product_identity(&json!({"data": {"product": null}})).is_err(), "商品不存在不可當成通過");
    assert!(parse_product_identity(&json!({"data": {"product": {"handle": "x"}}})).is_err());
}

#[test]
fn product_by_handle_found_missing_or_bad_reply() {
    let found = json!({"data": {"productByIdentifier": {"id": "gid://shopify/Product/1", "title": "鈦杯", "handle": "ti-cup", "status": "DRAFT"}}});
    let p = parse_product_by_handle(&found).unwrap().unwrap();
    assert_eq!((p.gid.as_str(), p.title.as_str(), p.handle.as_str(), p.status.as_str()), ("gid://shopify/Product/1", "鈦杯", "ti-cup", "DRAFT"));
    assert!(parse_product_by_handle(&json!({"data": {"productByIdentifier": {"id": "x"}}})).is_err(), "缺欄位要報錯");
    let missing = json!({"data": {"productByIdentifier": null}});
    assert_eq!(parse_product_by_handle(&missing).unwrap(), None);
    assert!(parse_product_by_handle(&json!({"errors": [{"message": "x"}]})).is_err(), "回應格式不符不可當成找不到");
}

#[test]
fn activate_reply_must_say_active() {
    let ok = json!({"data": {"productUpdate": {"product": {"id": "gid://shopify/Product/1", "status": "ACTIVE"}, "userErrors": []}}});
    assert!(parse_activate(&ok, "gid://shopify/Product/1").is_ok());
    let err = json!({"data": {"productUpdate": {"product": null, "userErrors": [{"field": ["status"], "message": "不可"}]}}});
    assert!(parse_activate(&err, "gid://shopify/Product/1").unwrap_err().to_string().contains("不可"));
    let still_draft = json!({"data": {"productUpdate": {"product": {"id": "gid://shopify/Product/1", "status": "DRAFT"}, "userErrors": []}}});
    assert!(parse_activate(&still_draft, "gid://shopify/Product/1").is_err(), "回傳不是 ACTIVE 不算成功");
    let other = json!({"data": {"productUpdate": {"product": {"id": "gid://shopify/Product/2", "status": "ACTIVE"}, "userErrors": []}}});
    assert!(parse_activate(&other, "gid://shopify/Product/1").is_err(), "改到別件不算成功");
}
