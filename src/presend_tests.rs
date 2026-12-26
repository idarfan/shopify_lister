use super::*;
use crate::source_scrub::scrub;

const ASIN: &str = "B07WPDDKGT";

fn text(field: &str, raw: &str) -> SentText {
    SentText { field: field.into(), raw: raw.into(), sent: scrub(raw, Some(ASIN)).text }
}

fn ok_texts() -> Vec<SentText> {
    vec![text("標題", "LED露營燈 三菱電機"), text("描述", "<p>150 流明</p>")]
}

#[test]
fn vendor_blank_or_forbidden_is_blocked_with_field() {
    // 規格 P4 表格第 1 列
    let p = check(vec!["廠商（61 欄 #04）：「我的商店」是店名預設值，不是品牌".into()], true, &ok_texts(), Some(ASIN), None);
    let msg = p.block_message().unwrap();
    assert!(msg.contains("#04") && msg.contains("沒有連到 Shopify"), "{msg}");
}

#[test]
fn category_not_chosen_is_blocked_with_field() {
    // 規格 P4 表格第 2 列
    let p = check(vec![], false, &ok_texts(), Some(ASIN), None);
    assert_eq!(p.blocks, [MSG_NO_CATEGORY]);
    assert!(p.block_message().unwrap().contains("#05"));
    assert!(!has_category(None));
}

#[test]
fn amazon_image_in_description_is_blocked_with_position() {
    // 規格 P4 表格第 3 列（P4 決定 1）：P3 會把網址刪掉留下 src=""，所以擋下並列出位置
    let raw = r#"<p>說明</p><img src="https://m.media-amazon.com/images/I/x.jpg">"#;
    let p = check(vec![], true, &[text("描述", raw)], Some(ASIN), None);
    assert_eq!(p.blocks.len(), 1, "{:?}", p.blocks);
    assert!(p.blocks[0].starts_with("「描述」第 15 字有 Amazon 網址的圖片"), "{}", p.blocks[0]);
}

#[test]
fn leftover_source_word_after_scrub_is_blocked_with_position() {
    // 清理後仍有字樣（例如清理規則漏掉的寫法）一樣擋；這裡直接給「送出值」模擬
    let t = SentText { field: "SEO 標題".into(), raw: "x".into(), sent: "露營燈 Amazon 限定".into() };
    let p = check(vec![], true, &[t], Some(ASIN), None);
    assert_eq!(p.blocks, ["「SEO 標題」第 5 字仍有來源字樣（Amazon 限定…）"]);
}

#[test]
fn source_words_removed_by_scrub_do_not_block() {
    // P3 自動刪得乾淨的（編號、字樣、純文字網址）不擋
    let p = check(vec![], true, &[text("描述", "Amazon 限定 B07WPDDKGT https://amzn.asia/d/abc 好用")], Some(ASIN), None);
    assert!(p.blocks.is_empty(), "{:?}", p.blocks);
}

#[test]
fn bad_barcode_warns_without_blocking() {
    // 規格 P4 表格第 4 列
    let p = check(vec![], true, &ok_texts(), Some(ASIN), Some("4573564248614"));
    assert!(p.blocks.is_empty());
    assert_eq!(p.warnings, ["條碼「4573564248614」檢查碼不對，CSV 已留空（61 欄 #29）"]);
    assert_eq!(p.into_result().unwrap().len(), 1);
}

#[test]
fn all_problems_are_listed_at_once() {
    let raw = r#"<a href="https://www.amazon.co.jp/dp/B07WPDDKGT">買</a>"#;
    let p = check(vec!["廠商（61 欄 #04）：廠商是空白".into()], false, &[text("描述", raw)], Some(ASIN), None);
    assert_eq!(p.blocks.len(), 3, "{:?}", p.blocks);
    let msg = p.into_result().unwrap_err();
    assert!(msg.contains("共 3 項") && msg.contains("1. ") && msg.contains("3. "), "{msg}");
}

#[test]
fn japanese_title_blocked() {
    // T2 裁示 4：中文標題沒產生成功時 61 欄是日文原標題 → 擋下
    let t = |field: &str, v: &str| SentText { field: field.into(), raw: v.into(), sent: v.into() };
    let jp = "BAL(大橋産業) バッテリー 充電器 12V 24V 25A";
    for field in TITLE_FIELDS {
        let p = check(vec![], true, &[t(field, jp)], None, None);
        assert_eq!(p.blocks.len(), 1, "{field}: {:?}", p.blocks);
        assert!(p.blocks[0].contains("還是日文") && p.blocks[0].contains("重翻"), "{}", p.blocks[0]);
    }
    let ok = check(vec![], true, &[t("標題", "BAL 汽車電瓶充電器 12V/24V 25A")], None, None);
    assert!(ok.blocks.is_empty(), "中文標題不擋：{:?}", ok.blocks);
    assert!(has_kana("ｱ") && has_kana("ー") && !has_kana("BRITA・濾水壺"));
}

#[test]
fn japanese_body_fields_blocked() {
    // T3 決定 1、2：顧客看得到的說明、SEO 描述、標籤、圖片替代文字，網頁與 CSV 都擋
    let t = |field: &str, v: &str| SentText { field: field.into(), raw: v.into(), sent: v.into() };
    let jp = "<p>本製品は12V・24Vのバッテリーに対応した充電器です。</p>";
    for field in BODY_FIELDS_SAMPLE {
        let p = check(vec![], true, &[t(field, jp)], None, None);
        assert_eq!(p.blocks.len(), 1, "{field}: {:?}", p.blocks);
        let b = &p.blocks[0];
        assert!(b.contains(field) && b.contains("還是日文"), "{b}");
        assert!(b.contains("「送出」") && b.contains("「重翻」"), "T3 決定 3：{b}");
        assert!(b.contains("のバッテリーに対応した充電器です"), "要列出位置：{b}");
    }
}

const BODY_FIELDS_SAMPLE: [&str; 9] = [
    "描述",
    "SEO 描述",
    "標籤",
    "第 3 張圖的替代文字",
    "CSV Body (HTML)",
    "CSV SEO Description",
    "CSV Tags",
    "CSV Image Alt Text",
    "CSV 第 2 張圖 Image Alt Text",
];

#[test]
fn japanese_body_lists_first_three_spots_and_total() {
    let t = SentText { field: "描述".into(), raw: String::new(), sent: "電池ア 充電イ 電壓ウ 電流エ".into() };
    let p = check(vec![], true, &[t], None, None);
    assert_eq!(p.blocks.len(), 1, "{:?}", p.blocks);
    let b = &p.blocks[0];
    assert!(b.contains("共 4 處") && b.contains("電池ア") && b.contains("電壓ウ") && !b.contains("電流エ"), "{b}");
}

#[test]
fn kana_in_fields_outside_scope_not_blocked() {
    // T3 決定 2：廠商、類型、網址代碼不在範圍；中點不算假名
    let t = |field: &str, v: &str| SentText { field: field.into(), raw: v.into(), sent: v.into() };
    let texts = [t("廠商", "アイリスオーヤマ"), t("類型", "バッテリー"), t("CSV Vendor", "アイリスオーヤマ"), t("描述", "BRITA・濾水壺")];
    let p = check(vec![], true, &texts, None, None);
    assert!(p.blocks.is_empty(), "{:?}", p.blocks);
}
