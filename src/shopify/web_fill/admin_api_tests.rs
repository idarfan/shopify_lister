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
