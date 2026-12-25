use super::super::tests::sample_product;
use super::super::{build_fill_payload, FillReport};
use super::*;
use crate::models::{build_shopify_official_csv_with_seo, ListedProduct, SeoInputs};
use std::collections::BTreeMap;

/// 規格 P3 驗證的 4 筆：露營燈、防熊噴霧、化妝刷、偵測器。標題、描述、覆寫的標籤與 handle 都故意塞進編號與 Amazon 字樣
const FOUR: [(&str, &str); 4] = [
    ("B07WPDDKGT", "三菱 LED 露營燈 IPX4"),
    ("B0HFJBNHFL", "Vireon 防熊噴霧 300ml"),
    ("B0DGLNL2H1", "熊野筆 化妝刷 晃祐堂"),
    ("B0G2HHNF2D", "Sensereo Bastion 一氧化碳偵測器"),
];

fn product(asin: &str, name: &str) -> ListedProduct {
    let mut overrides = BTreeMap::new();
    overrides.insert(1, format!("camping-lantern-{}", asin.to_lowercase()));
    overrides.insert(7, format!("露營, {}, Amazon限定", asin));
    ListedProduct {
        amazon_url: format!("https://www.amazon.co.jp/dp/{}", asin),
        title: format!("{} {}", name, asin),
        description_text: format!(
            "{name}\n\n- 型號 {asin}\n- アマゾン 限定\n- 詳見 https://www.amazon.co.jp/dp/{asin}?th=1\n- 亞馬遜 熱賣"
        ),
        shopify_field_overrides: overrides,
        ..sample_product()
    }
}

fn count_ci(haystack: &str, needle: &str) -> usize {
    haystack.to_lowercase().matches(&needle.to_lowercase()).count()
}

#[test]
fn four_products_payload_has_no_asin() {
    for (asin, name) in FOUR {
        let p = product(asin, name);
        let (raw, _) = build_fill_payload(&p);
        let raw_json = serde_json::to_string(&raw).unwrap();
        assert!(count_ci(&raw_json, asin) > 0, "測試資料要先真的含 {asin}");
        let alts = vec![format!("{} 主圖 {}", name, asin)];
        let (clean, alts, note) = scrub_payload(raw, alts, Some(asin));
        let json = serde_json::to_string(&clean).unwrap() + &alts.join(" ");
        assert_eq!(count_ci(&json, asin), 0, "{asin} 還在：{json}");
        for word in ["amazon", "アマゾン", "亞馬遜"] {
            assert_eq!(count_ci(&json, word), 0, "{word} 還在：{json}");
        }
        assert_eq!(clean.handle.as_deref(), Some("camping-lantern"));
        assert!(!clean.tags.is_empty() && clean.tags.iter().all(|t| !t.trim().is_empty()), "{:?}", clean.tags);
        let note = note.expect("有刪東西要說明");
        assert!(note.ok && note.detail.contains(&format!("商品編號 {}", asin)), "{}", note.detail);
    }
}

#[test]
fn four_products_csv_has_no_asin_or_source_url_column() {
    for (asin, name) in FOUR {
        let p = product(asin, name);
        let urls = vec!["https://m.media-amazon.com/images/I/71abc.jpg".to_owned()];
        let csv = build_shopify_official_csv_with_seo(
            &p.title, &p.description_text, 1000.0, 0.3, &urls, &p.amazon_url, &p.shopify_field_overrides,
            &SeoInputs::default(),
        );
        assert_eq!(count_ci(&csv, asin), 0, "{asin} 還在 CSV：{csv}");
        assert!(!csv.contains("source_url"), "P3 決定 4：整欄拿掉");
        assert!(csv.contains("https://m.media-amazon.com/images/I/71abc.jpg"), "圖片網址欄不清理（Shopify 要靠它下載）");
    }
}

#[test]
fn clean_payload_has_no_note() {
    let (raw, _) = build_fill_payload(&sample_product());
    let (_, _, note) = scrub_payload(raw, vec!["主圖".to_owned()], Some("B0ABC12345"));
    assert!(note.is_none());
}

#[test]
fn status_message_says_what_was_removed_without_counting_it() {
    let report = FillReport {
        fields: vec![
            FieldFillResult { field: "標題".into(), ok: true, detail: String::new() },
            FieldFillResult { field: "狀態".into(), ok: true, detail: "狀態：草稿".into() },
            FieldFillResult { field: SCRUB_FIELD.into(), ok: true, detail: "送到 Shopify 前已刪掉：商品編號 B0ABC12345".into() },
        ],
    };
    assert_eq!(report.status_message(), "✅ 已填好 2 欄，請到 Chrome 分頁檢查後按儲存；送到 Shopify 前已刪掉：商品編號 B0ABC12345");
}
