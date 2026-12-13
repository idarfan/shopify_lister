use super::*;

fn config() -> StoreConfig {
    StoreConfig {
        store_handle: "example-shop".to_owned(),
        ga4_property_id: String::new(),
        search_console_site: String::new(),
    }
}

#[test]
fn sections_cover_user_items_with_store_links() {
    let sections = report_sections(&config());
    let titles: Vec<&str> = sections.iter().map(|s| s.title).collect();
    assert_eq!(
        titles,
        [
            "到訪時間與流量總覽",
            "裝置／作業系統／瀏覽器",
            "逐頁停留與到達頁",
            "搜尋字串",
            "社群／參照來源"
        ]
    );
    for section in &sections {
        assert!(!section.links.is_empty(), "{} 沒有連結", section.title);
        for l in &section.links {
            assert!(
                open_link_allowed(&l.url, "example-shop"),
                "連結不在允許清單：{}",
                l.url
            );
        }
    }
    let shopify = &sections[0].links[0].url;
    assert_eq!(
        shopify,
        "https://admin.shopify.com/store/example-shop/analytics/reports"
    );
}

#[test]
fn ga4_link_uses_property_id_when_configured() {
    let mut c = config();
    assert_eq!(ga4_url(&c), "https://analytics.google.com/analytics/web/");
    c.ga4_property_id = "123456789".to_owned();
    assert_eq!(
        ga4_url(&c),
        "https://analytics.google.com/analytics/web/#/p123456789/reports/reportinghub"
    );
    // 非數字（誤填量測 ID 等）不組壞連結，退回首頁
    c.ga4_property_id = "G-ABC123".to_owned();
    assert_eq!(ga4_url(&c), "https://analytics.google.com/analytics/web/");
}

#[test]
fn search_console_link_derives_site_and_encodes() {
    assert_eq!(
        search_console_url(&config()),
        "https://search.google.com/search-console/performance/search-analytics?resource_id=https%3A%2F%2Fexample-shop.myshopify.com%2F"
    );
    let mut c = config();
    c.search_console_site = "sc-domain:example.com".to_owned();
    assert!(search_console_url(&c).ends_with("resource_id=sc-domain%3Aexample.com"));
}

#[test]
fn open_link_allowlist_rejects_other_urls() {
    assert!(open_link_allowed(
        "https://admin.shopify.com/store/example-shop/analytics/reports",
        "example-shop"
    ));
    assert!(!open_link_allowed(
        "https://admin.shopify.com/store/other-shop/analytics/reports",
        "example-shop"
    ));
    assert!(!open_link_allowed("https://example.com/", "example-shop"));
    assert!(!open_link_allowed("javascript:alert(1)", "example-shop"));
}

#[test]
fn utm_link_from_handle_path_and_full_url() {
    let c = config();
    assert_eq!(
        utm_link(&c, "jp-b0abc123", "threads", "", "groupbuy", "").unwrap(),
        "https://example-shop.myshopify.com/products/jp-b0abc123?utm_source=threads&utm_medium=social&utm_campaign=groupbuy"
    );
    assert_eq!(
        utm_link(&c, "/collections/all", "X", "social", "2026-12 groupbuy", "post 1").unwrap(),
        "https://example-shop.myshopify.com/collections/all?utm_source=x&utm_medium=social&utm_campaign=2026-12-groupbuy&utm_content=post-1"
    );
    assert_eq!(
        utm_link(&c, "https://example-shop.myshopify.com/products/jp-1?variant=2", "threads", "", "", "")
            .unwrap(),
        "https://example-shop.myshopify.com/products/jp-1?variant=2&utm_source=threads&utm_medium=social"
    );
    assert_eq!(
        utm_link(&c, "", "threads", "", "", "").unwrap(),
        "https://example-shop.myshopify.com/?utm_source=threads&utm_medium=social"
    );
}

#[test]
fn utm_link_rejects_external_and_missing_source() {
    let c = config();
    assert!(utm_link(&c, "https://example.com/products/x", "threads", "", "", "").is_err());
    assert!(utm_link(&c, "jp-1", "  ", "", "", "").is_err());
}
