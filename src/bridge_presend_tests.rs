//! 上架欄位 P4 驗證：CSV 兩個入口（新匯出、重新上架的覆寫 CSV）被擋下時對 Shopify 0 次呼叫、不產生檔案。

use super::*;
use crate::shopify::presend_entry_tests::{assert_three_problems, blocked_product};
use crate::shopify::test_calls;

fn csv_files() -> usize {
    std::fs::read_dir("shopify_csv_exports").map(|d| d.count()).unwrap_or(0)
}

#[tokio::test]
async fn new_csv_export_is_checked_before_any_shopify_call() {
    let (before, files) = (test_calls::count(), csv_files());
    let err = export_csv(None, blocked_product(), false).await.unwrap_err();
    assert_three_problems(&err);
    assert_eq!(test_calls::count(), before, "擋下時對 Shopify 0 次呼叫");
    assert_eq!(csv_files(), files, "不產生 CSV 檔");
}

#[tokio::test]
async fn relist_overwrite_csv_is_checked_before_any_shopify_call() {
    // T8：覆寫 CSV 接回；不連線的檢查擋下時對 Shopify 0 次呼叫、不產生檔案
    let mut p = blocked_product();
    p.shopify_field_overrides.insert(1, "store-handle".into());
    let (before, files) = (test_calls::count(), csv_files());
    let err = export_csv(None, p, true).await.unwrap_err();
    assert_three_problems(&err);
    assert_eq!(test_calls::count(), before, "擋下時對 Shopify 0 次呼叫");
    assert_eq!(csv_files(), files, "不產生 CSV 檔");
}

#[tokio::test]
async fn relist_overwrite_csv_without_handle_is_refused_offline() {
    // 沒有 #01、也沒存網址代碼：重算的網址代碼可能和商店不同，不匯出、不連線
    let mut p = blocked_product();
    p.id = "t8-no-stored-handle".into();
    let before = test_calls::count();
    let err = export_csv(None, p, true).await.unwrap_err();
    assert!(err.contains("沒有存網址代碼"), "{err}");
    assert_eq!(test_calls::count(), before);
}

#[test]
fn csv_check_uses_final_cells_and_warns_on_bad_barcode() {
    // 實際匯出（export_shopify_csv_and_open_import）用的同一個檢查：看最後要寫進檔案的每一格
    let mut p = blocked_product();
    p.shopify_field_overrides.insert(29, "4573564248614".into());
    let err = crate::shopify::presend_csv(&p).unwrap_err();
    assert!(err.contains("CSV Body (HTML)") && err.contains("Amazon 網址的圖片"), "{err}");
    let mut ok = p.clone();
    ok.shopify_field_overrides.insert(3, "<p>說明</p>".into());
    ok.shopify_field_overrides.insert(4, "三菱電機".into());
    let seo = crate::models::SeoInputs {
        category: Some(crate::listing_sync_fixture::category("ha-15-16-1-3")),
        ..Default::default()
    };
    let (table, warnings) = crate::shopify::presend_csv_with(&ok, &seo, &ok.shopify_field_overrides).unwrap();
    assert_eq!(warnings, ["條碼「4573564248614」檢查碼不對，CSV 已留空（61 欄 #29）"]);
    let barcode_col = table.headers.iter().position(|h| h == "Variant Barcode").unwrap();
    assert_eq!(table.rows[0][barcode_col], "");
}

#[test]
fn csv_is_always_exported_as_draft() {
    // P4 審查 r1 裁示 2：照原樣匯入不可直接上架；#08／#09 的覆寫也不改變
    let mut p = blocked_product();
    p.shopify_field_overrides.insert(8, "TRUE".into());
    p.shopify_field_overrides.insert(9, "active".into());
    let t = crate::shopify::presend_csv_with(&p, &crate::models::SeoInputs::default(), &p.shopify_field_overrides).err();
    assert!(t.is_some(), "測試商品本身會被擋，改用表格直接看");
    let table = crate::models::shopify_csv_table_with_seo(&p.title, &p.description_text, 1.0, 0.1, &p.image_urls, &p.amazon_url, &p.shopify_field_overrides, &Default::default());
    let col = |h: &str| table.headers.iter().position(|x| x == h).unwrap();
    assert_eq!(table.rows[0][col("Status")], "draft");
    assert_eq!(table.rows[0][col("Published")], "FALSE");
}
