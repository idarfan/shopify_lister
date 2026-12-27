use super::*;
use std::collections::BTreeMap;

fn table_with_three_images() -> CsvTable {
    let imgs: Vec<String> = (1..=3).map(|i| format!("https://m.media-amazon.com/images/I/img{i}.jpg")).collect();
    let mut ov = BTreeMap::new();
    ov.insert(4usize, "三菱電機".to_owned());
    crate::models::shopify_csv_table_with_seo(
        "測試牙刷",
        "說明",
        500.0,
        0.2,
        &imgs,
        "https://www.amazon.co.jp/dp/B0ABC12345",
        &ov,
        &Default::default(),
    )
}

fn col<'a>(t: &'a CsvTable, h: &str) -> Option<&'a str> {
    t.headers.iter().position(|x| x == h).map(|i| t.rows[0][i].as_str())
}

#[test]
fn overwrite_csv_has_no_image_columns_or_rows() {
    let full = table_with_three_images();
    assert_eq!(full.rows.len(), 3, "新商品 CSV 照舊每張圖一列");
    let t = overwrite_table(&full, "store-handle");
    assert_eq!(t.rows.len(), 1, "覆寫 CSV 只有主列");
    for h in IMAGE_HEADERS {
        assert!(!t.headers.iter().any(|x| x == h), "不帶 {h}");
    }
    assert!(t.url_columns.is_empty());
    assert_eq!(full.rows.len(), 3, "原表格不變");
}

#[test]
fn overwrite_csv_drops_blank_columns_keeps_values() {
    let full = table_with_three_images();
    let t = overwrite_table(&full, "store-handle");
    assert_eq!(t.headers.len(), t.rows[0].len());
    assert_eq!(t.headers.len(), t.raw_main.len());
    for (h, v) in t.headers.iter().zip(&t.rows[0]) {
        assert!(!v.trim().is_empty(), "空白欄 {h} 要整欄拿掉");
    }
    let blank_in_full = full.headers.iter().zip(&full.rows[0]).filter(|(_, v)| v.trim().is_empty()).count();
    assert!(blank_in_full > 0, "測試表格本來就有空白欄");
    assert_eq!(col(&t, "Vendor"), Some("三菱電機"));
    assert_eq!(col(&t, "Status"), Some("draft"), "照 P4 裁示寫草稿");
    assert!(col(&t, "Title").is_some_and(|v| !v.is_empty()));
}

#[test]
fn overwrite_csv_leaves_sales_channels_and_inventory_alone() {
    // 實測：Published=FALSE 把商品從線上商店管道拿掉；庫存數量會蓋掉後台庫存
    let full = table_with_three_images();
    assert_eq!(col(&full, "Published"), Some("FALSE"), "新商品 CSV 照舊");
    assert!(col(&full, "Variant Inventory Qty").is_some_and(|v| !v.is_empty()), "新商品 CSV 照舊帶庫存");
    let t = overwrite_table(&full, "store-handle");
    for h in STORE_STATE_HEADERS {
        assert!(col(&t, h).is_none(), "覆寫 CSV 不帶 {h}");
    }
    assert_eq!(col(&t, "Status"), Some("draft"));
}

#[test]
fn overwrite_csv_uses_verified_store_handle_as_is() {
    // 舊商品的網址代碼可能含編號；覆寫要用商店裡的原樣，不能被來源字樣清理改掉（會變成新商品）
    let full = table_with_three_images();
    let t = overwrite_table(&full, "old-item-b0abc12345");
    assert_eq!(t.headers[0], "Handle");
    assert_eq!(t.rows[0][0], "old-item-b0abc12345");
    assert_eq!(t.raw_main[0], "old-item-b0abc12345");
}

#[test]
fn overwrite_csv_check_does_not_see_image_alt_text() {
    // 覆寫 CSV 不帶替代文字欄：送出前檢查看的格子裡沒有圖片欄，描述等文字欄照查
    let t = overwrite_table(&table_with_three_images(), "store-handle");
    let fields: Vec<String> = crate::shopify::presend_csv::csv_texts(&t).into_iter().map(|s| s.field).collect();
    assert!(!fields.iter().any(|f| f.contains("Image") || f.contains("張圖")), "{fields:?}");
    assert!(fields.iter().any(|f| f == "CSV Body (HTML)"), "{fields:?}");
}

#[test]
fn overwrite_csv_only_carries_allowed_columns() {
    // T9：程式固定的預設值欄不帶，避免蓋掉後台改過的設定（例如缺貨時繼續販售、重量、原產地）
    let full = table_with_three_images();
    let t = overwrite_table(&full, "store-handle");
    for h in &t.headers {
        assert!(ALLOWED_HEADERS.contains(&h.as_str()), "{h} 不在允許清單");
    }
    for h in [
        "Variant Inventory Tracker", "Variant Inventory Policy", "Variant Fulfillment Service", "Variant Requires Shipping",
        "Variant Taxable", "Variant Grams", "Variant Weight Unit", "Gift Card", "Google Shopping / Condition",
        "Google Shopping / Custom Product", "Country/Region of Origin", "Metafield: custom.shipping_note [single_line_text_field]",
    ] {
        assert!(col(&full, h).is_some_and(|v| !v.is_empty()), "新商品 CSV 照舊帶 {h}");
        assert!(col(&t, h).is_none(), "覆寫 CSV 不帶 {h}");
    }
    // 測試商品沒有 SEO 資料，標籤／SEO 欄空白會照 T8 不帶；有值的文字與售價欄要帶
    for h in ["Title", "Body (HTML)", "Vendor", "Option1 Name", "Option1 Value", "Variant Price", "Status"] {
        assert!(col(&t, h).is_some_and(|v| !v.is_empty()), "覆寫 CSV 要帶 {h}");
    }
}

#[test]
fn allowed_headers_all_exist_in_new_product_csv() {
    // 允許清單打錯字會讓那一欄悄悄消失
    let full = table_with_three_images();
    for h in ALLOWED_HEADERS {
        assert!(full.headers.iter().any(|x| x == h), "新商品 CSV 沒有 {h}");
    }
}
