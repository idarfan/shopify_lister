//! web-fill S3 單元測試：61 欄覆寫值（裁示 5）、狀態列文字、待清理筆數。

use super::tests::sample_product;
use super::*;
use std::collections::BTreeMap;

fn with_overrides(pairs: &[(usize, &str)]) -> ListedProduct {
    let overrides: BTreeMap<usize, String> =
        pairs.iter().map(|(k, v)| (*k, (*v).to_owned())).collect();
    ListedProduct { shopify_field_overrides: overrides, ..sample_product() }
}

#[test]
fn payload_without_overrides_uses_product_values() {
    let (p, failed) = build_fill_payload(&sample_product());
    assert!(failed.is_empty(), "{:?}", failed);
    assert_eq!(p.title.as_deref(), Some("測試商品 web-fill S1（請勿儲存）"));
    assert_eq!(p.price.as_deref(), Some("1234"));
    assert_eq!(p.weight.as_deref(), Some("0.35"));
    assert_eq!(p.html, Some(markdown_to_shopify_html(&sample_product().description_text)));
}

#[test]
fn payload_applies_title_body_price_grams_overrides() {
    let product = with_overrides(&[
        (OVERRIDE_TITLE, "  覆寫標題  "),
        (OVERRIDE_BODY, "覆寫描述\n\n- 一"),
        (OVERRIDE_PRICE, "1,580"),
        (OVERRIDE_GRAMS, "800 g"),
    ]);
    let (p, failed) = build_fill_payload(&product);
    assert!(failed.is_empty(), "{:?}", failed);
    assert_eq!(p.title.as_deref(), Some("覆寫標題"));
    assert_eq!(p.html, Some(markdown_to_shopify_html("覆寫描述\n\n- 一")));
    assert_eq!(p.price.as_deref(), Some("1580"));
    assert_eq!(p.weight.as_deref(), Some("0.8"));
}

#[test]
fn invalid_inventory_is_reported() {
    let (p, failed) = build_fill_payload(&with_overrides(&[(FIELD_INVENTORY, "-1")]));
    assert_eq!(p.inventory, None);
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].field, "庫存");
}

#[test]
fn html_body_override_is_used_as_is() {
    let product = with_overrides(&[(OVERRIDE_BODY, "<p>已是 HTML</p>")]);
    let (p, _) = build_fill_payload(&product);
    assert_eq!(p.html.as_deref(), Some("<p>已是 HTML</p>"));
}

#[test]
fn invalid_overrides_are_reported_not_filled() {
    let product = with_overrides(&[
        (OVERRIDE_TITLE, "   "),
        (OVERRIDE_PRICE, "免費"),
        (OVERRIDE_GRAMS, "0 g"),
    ]);
    let (p, failed) = build_fill_payload(&product);
    assert_eq!((p.title, p.price, p.weight), (None, None, None));
    let names: Vec<&str> = failed.iter().map(|f| f.field.as_str()).collect();
    assert_eq!(names, ["標題", "售價", "重量"]);
    assert!(failed[1].detail.contains("免費"), "{:?}", failed[1]);
    assert!(failed[2].detail.contains("0 g"), "{:?}", failed[2]);
}

fn field(name: &str, ok: bool, detail: &str) -> FieldFillResult {
    FieldFillResult { field: name.to_owned(), ok, detail: detail.to_owned() }
}

#[test]
fn status_message_counts_page_fields_only() {
    let report = FillReport {
        fields: vec![
            field("標題", true, ""),
            field("描述", true, ""),
            field("售價", true, ""),
            field("重量", true, ""),
            field("圖片", true, "已上傳 3 張"),
            field(CLEANUP_FIELD, true, "已記錄 3 個上傳檔案"),
        ],
    };
    assert_eq!(report.status_message(), "✅ 已填好 5 欄，請到 Chrome 分頁檢查後按儲存");
}

#[test]
fn status_message_lists_failed_fields() {
    let report = FillReport {
        fields: vec![
            field("標題", true, ""),
            field("重量", false, "商品重量未知（0 kg），未填寫"),
            field("圖片", true, ""),
            field("狀態", true, "狀態：草稿"),
            field(CLEANUP_FIELD, false, "缺少環境變數"),
        ],
    };
    assert_eq!(
        report.status_message(),
        "⚠️ 已填好 3 欄，請到 Chrome 分頁檢查後按儲存；失敗 2 欄：\
         重量（商品重量未知（0 kg），未填寫）、圖片清理（缺少環境變數）"
    );
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("shopify_lister_s3_{}_{}", tag, crate::test_dirs::run_id()));
    std::fs::remove_dir_all(&dir).ok();
    dir
}

#[tokio::test]
async fn pending_count_reflects_list() {
    let dir = temp_dir("count");
    assert_eq!(cleanup::pending_count_in(&dir).await.unwrap(), 0, "沒有清單＝0 筆");
    for id in ["A", "B"] {
        let entry = cleanup::PendingUpload {
            target_id: id.to_owned(),
            file_ids: vec![format!("gid://shopify/MediaImage/{}", id.len())],
            uploaded_at: String::new(),
        };
        cleanup::add_pending(&cleanup::pending_path(&dir), entry).await.unwrap();
    }
    assert_eq!(cleanup::pending_count_in(&dir).await.unwrap(), 2);
    std::fs::write(cleanup::pending_path(&dir), "not json").unwrap();
    assert!(cleanup::pending_count_in(&dir).await.is_err(), "格式錯誤要回報，不當成 0");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn upload_progress_counts_only_new_completed_images() {
    use super::images::{made_progress, MediaState};
    let st = |n: usize, previews: usize| MediaState { uploaded: vec!["x".to_owned(); n], previews };
    assert!(made_progress(None, &st(0, 3)), "第一次讀到算有進度");
    assert!(made_progress(Some(&st(7, 8)), &st(8, 7)), "完成張數增加");
    assert!(!made_progress(Some(&st(7, 8)), &st(7, 8)), "沒變＝沒進度（累計到 60 秒才逾時）");
}

#[test]
fn payload_fills_inventory_default_and_override() {
    let (p, failed) = build_fill_payload(&sample_product());
    assert!(failed.is_empty(), "{:?}", failed);
    assert_eq!(p.inventory.as_deref(), Some("5"), "預填 5（#31 預設）");
    let (p, _) = build_fill_payload(&with_overrides(&[(FIELD_INVENTORY, " 12 ")]));
    assert_eq!(p.inventory.as_deref(), Some("12"));
}

#[test]
fn vendor_is_web_filled_from_brand() {
    // SEO-3（2026-12-13 裁示，推翻 2026-12-03 不填）：廠商=品牌，網頁自動填
    let product = ListedProduct {
        description_text: "- **ブランド**：ブランドA".to_owned(),
        ..sample_product()
    };
    let (p, _) = build_fill_payload(&product);
    assert_eq!(p.vendor.as_deref(), Some("ブランドA"));
    assert_eq!(crate::models::brand_from_description(&product.description_text), "ブランドA");
}

#[test]
fn index_lag_grace_only_for_recent_uploads() {
    use super::cleanup::{uploaded_recently, INDEX_LAG_GRACE};
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-03T21:10:00+08:00").unwrap();
    assert!(uploaded_recently("2026-12-03T21:09:57+08:00", now, INDEX_LAG_GRACE), "3 秒前上傳：不信索引，留待再確認");
    assert!(uploaded_recently("2026-12-03T13:05:00+00:00", now, INDEX_LAG_GRACE), "時區不同也算對");
    assert!(!uploaded_recently("2026-12-03T20:59:00+08:00", now, INDEX_LAG_GRACE), "11 分鐘前：相信索引");
    assert!(!uploaded_recently("", now, INDEX_LAG_GRACE), "讀不懂的舊紀錄");
    assert!(!uploaded_recently("2026-12-03T21:20:00+08:00", now, INDEX_LAG_GRACE), "時間在未來（時鐘不準）不算剛上傳");
}

#[test]
fn vendor_from_translated_label_after_translation() {
    // P1：翻譯後描述的標籤變成「品牌」，廠商照樣帶得出來（舊版只認「ブランド」，留空→Shopify 帶入店名）
    let product = ListedProduct {
        description_text: "- **品牌**：Vireon\n- **製造商**：Vireon".to_owned(),
        ..sample_product()
    };
    let (p, _) = build_fill_payload(&product);
    assert_eq!(p.vendor.as_deref(), Some("Vireon"));
}

#[test]
fn payload_vendor_equals_review_screen_value() {
    // P1：送進網頁的 vendor＝61 欄 #04（審閱畫面顯示的值），預設與覆寫都一樣
    // （描述還沒翻譯，原文標籤ブランド；P1 決定 1：漢字和英文都有 → 漢字）
    let product = ListedProduct {
        description_text: "- **ブランド**：三菱電機(MITSUBISHI ELECTRIC)".to_owned(),
        ..sample_product()
    };
    let screen = |p: &ListedProduct| field_61_value(p, FIELD_VENDOR);
    let (p, _) = build_fill_payload(&product);
    assert_eq!(p.vendor.as_deref(), Some("三菱電機"));
    assert_eq!(p.vendor.as_deref(), Some(screen(&product).as_str()));

    let chosen = ListedProduct {
        shopify_field_overrides: [(FIELD_VENDOR, "晃祐堂".to_owned())].into_iter().collect(),
        ..product
    };
    let (p, _) = build_fill_payload(&chosen);
    assert_eq!(p.vendor.as_deref(), Some("晃祐堂"));
    assert_eq!(p.vendor.as_deref(), Some(screen(&chosen).as_str()));
}

#[test]
fn shop_name_parsed_from_api_response() {
    use super::admin_api::parse_shop_name;
    let ok = serde_json::json!({ "data": { "shop": { "name": " 測試小店 " } } });
    assert_eq!(parse_shop_name(&ok).unwrap(), "測試小店");
    assert!(parse_shop_name(&serde_json::json!({ "data": { "shop": { "name": "" } } })).is_err());
    assert!(parse_shop_name(&serde_json::json!({ "errors": [{ "message": "x" }] })).is_err());
}

#[test]
fn payload_always_asks_for_draft_status() {
    // P2（P0 決定）：建立一律存成草稿
    let (p, _) = build_fill_payload(&sample_product());
    assert_eq!(p.status.as_deref(), Some("DRAFT"));
    assert_eq!(STATUS_DRAFT, "DRAFT", "和頁面狀態選單的 option value 相同（evidence/listing-fields-P2/status-draft-probe.txt）");
}

fn status_row(name: &str, ok: bool) -> FieldFillResult {
    field(name, ok, if ok { "狀態：草稿" } else { "改成「草稿」沒有成功" })
}

#[test]
fn status_failure_is_put_first_in_report() {
    // P2 r1 質詢 2：狀態沒改成草稿，警告放在最前面
    let failed = FillReport { fields: vec![status_row("標題", true), status_row("狀態", false)] };
    let msg = failed.status_message();
    assert!(msg.starts_with(MSG_STATUS_NOT_DRAFT), "{msg}");
    let ok = FillReport { fields: vec![status_row("狀態", true), FieldFillResult { field: "標籤".into(), ok: false, detail: "x".into() }] };
    assert!(!ok.status_message().contains("⛔"), "狀態成功就不出現");
    assert!(status_set_to_draft(&ok.fields));
    assert!(!status_set_to_draft(&[status_row("標題", true)]), "沒有狀態那一欄也算沒改成");
}
