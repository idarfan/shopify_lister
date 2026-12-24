use super::*;

#[test]
fn handle_becomes_the_products_url() {
    assert_eq!(products_url_from(r#"{"store_handle": "example-shop"}"#).unwrap(), "https://admin.shopify.com/store/example-shop/products");
    assert_eq!(products_url_from(r#"{"store_handle": " abc123 "}"#).unwrap(), "https://admin.shopify.com/store/abc123/products");
}

#[test]
fn empty_or_unsafe_handle_is_rejected_with_what_to_fill() {
    for json in [r#"{"store_handle": ""}"#, r#"{}"#, r#"{"store_handle": "a/b"}"#, r#"{"store_handle": "a.b"}"#] {
        let e = products_url_from(json).unwrap_err().to_string();
        assert!(e.contains("store_handle") && e.contains(STORE_CONFIG_FILE), "{json} → {e}");
    }
    assert!(products_url_from("not json").is_err());
}

#[test]
fn missing_file_writes_a_blank_template_and_asks_to_fill_it() {
    let dir = std::env::temp_dir().join(format!("store_cfg_{}", crate::test_dirs::run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let _ = std::fs::remove_file(dir.join(STORE_CONFIG_FILE));
    assert!(products_url_in(&dir).is_err());
    let written: StoreConfig = serde_json::from_str(&std::fs::read_to_string(dir.join(STORE_CONFIG_FILE)).unwrap()).unwrap();
    assert_eq!(written, StoreConfig::default());
    std::fs::write(dir.join(STORE_CONFIG_FILE), r#"{"store_handle": "my-shop"}"#).unwrap();
    assert_eq!(products_url_in(&dir).unwrap(), "https://admin.shopify.com/store/my-shop/products");
    let _ = std::fs::remove_dir_all(&dir);
}
