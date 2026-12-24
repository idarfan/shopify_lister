//! P6 審閱流程測試：修改即存、P2 驗證決定狀態、送出條件、圖片區塊勾選與上傳翻譯圖。

use super::*;
use crate::db::image_text_store::{replace_blocks, upsert_image, NewBlock};
use crate::db::translation_store::{has_text_edits, save_translation, upsert_product, TranslationRecord};
use crate::db::open_db;
use crate::models::ProductIds;
use std::path::{Path, PathBuf};

const KEY: &str = "https://www.amazon.co.jp/dp/B0TEST0001";

fn record<'a>(section: &'a str, source: &'a str, raw: &'a str, status: &'a str) -> TranslationRecord<'a> {
    TranslationRecord {
        product_key: KEY,
        section,
        source_hash: "h",
        source_text: source,
        raw_translation: Some(raw),
        status,
        warnings_json: "[]",
        error: None,
        model: "test",
    }
}

fn seed(conn: &Connection) {
    upsert_product(conn, KEY, KEY, &ProductIds::default()).unwrap();
    save_translation(conn, &record("features", "容量 2.4L", "容量 2.4L", "draft")).unwrap();
    save_translation(conn, &record("specs", "重量 500g", "重量 500 克", "failed")).unwrap();
}

fn row(conn: &Connection, section: &str) -> SectionRow {
    load_sections(conn, KEY).unwrap().into_iter().find(|r| r.section == section).unwrap()
}

/// 暫存 DB 檔（關閉再開用）；結束時刪除
struct TempDb(PathBuf);
impl TempDb {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("p6_{}_{}.db", name, crate::test_dirs::run_id()));
        let _ = std::fs::remove_file(&path);
        Self(path)
    }
}
impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn edit_revalidates_and_survives_reopen() {
    let db = TempDb::new("edit");
    {
        let conn = open_db(&db.0).unwrap();
        seed(&conn);
        let specs = row(&conn, "specs");
        let report = edit_text(&conn, KEY, &specs, "重量 50 克").unwrap();
        assert!(report.has_errors(), "數字不符仍是 error");
        assert_eq!(row(&conn, "specs").status, "failed");
        assert!(row(&conn, "specs").error.unwrap().contains("500"));
        edit_text(&conn, KEY, &specs, "重量 500g").unwrap();
    }
    // 關閉再開，修改仍在
    let conn = open_db(&db.0).unwrap();
    let specs = row(&conn, "specs");
    assert_eq!((specs.status.as_str(), specs.edited_translation.as_deref(), specs.error.as_deref()), ("draft", Some("重量 500g"), None));
    assert!(has_text_edits(&conn, KEY).unwrap());
    // 改回機器譯文＝還原（edited 為 NULL）
    edit_text(&conn, KEY, &specs, "重量 500 克").unwrap();
    assert_eq!(row(&conn, "specs").edited_translation, None);
    assert!(!has_text_edits(&conn, KEY).unwrap());
}

#[test]
fn submit_requires_no_errors_then_approves_and_composes() {
    let conn = open_db(Path::new(":memory:")).unwrap();
    seed(&conn);
    let err = submit(&conn, KEY).unwrap_err();
    assert!(err.contains("商品規格"), "{}", err);
    assert_eq!(row(&conn, "features").status, "draft", "被擋下時狀態不變");

    let specs = row(&conn, "specs");
    edit_text(&conn, KEY, &specs, "重量 500g").unwrap();
    let md = submit(&conn, KEY).unwrap();
    assert_eq!(md, "## 商品特色\n容量 2.4L\n\n## 商品規格\n重量 500g");
    assert!(load_sections(&conn, KEY).unwrap().iter().all(|r| r.status == "approved"));

    // 已送出後再修改：回到 draft
    let features = row(&conn, "features");
    edit_text(&conn, KEY, &features, "容量為 2.4L").unwrap();
    assert_eq!(row(&conn, "features").status, "draft");
}

#[test]
fn approved_description_only_when_every_section_was_submitted() {
    // 使用者 2026-12-17：送出過的譯文，下次載入自動帶入說明；沒送出／送出後又改過就不帶
    let conn = open_db(Path::new(":memory:")).unwrap();
    assert_eq!(approved_description(&conn, KEY).unwrap(), None, "沒有譯文");
    seed(&conn);
    assert_eq!(approved_description(&conn, KEY).unwrap(), None, "還沒送出");
    let specs = row(&conn, "specs");
    edit_text(&conn, KEY, &specs, "重量 500g").unwrap();
    let md = submit(&conn, KEY).unwrap();
    assert_eq!(approved_description(&conn, KEY).unwrap().as_deref(), Some(md.as_str()), "跟按送出帶入的一模一樣");
    let features = row(&conn, "features");
    edit_text(&conn, KEY, &features, "容量為 2.4L").unwrap();
    assert_eq!(approved_description(&conn, KEY).unwrap(), None, "送出後又改過、回到待審就不自動帶");
}

#[test]
fn pending_blocks_submit() {
    let conn = open_db(Path::new(":memory:")).unwrap();
    upsert_product(&conn, KEY, KEY, &ProductIds::default()).unwrap();
    save_translation(&conn, &record("features", "a", "", "pending")).unwrap();
    assert!(submit(&conn, KEY).unwrap_err().contains("尚未翻譯"));
    assert!(submit(&open_db(Path::new(":memory:")).unwrap(), KEY).unwrap_err().contains("還沒有譯文"));
}

fn block(role: &str, ja: &str, zh: &str, dup: bool) -> NewBlock {
    NewBlock { role: role.into(), ja: ja.into(), zh: zh.into(), duplicate_of_text: dup, retext: None }
}

fn seed_images(conn: &Connection) -> Vec<String> {
    upsert_product(conn, KEY, KEY, &ProductIds::default()).unwrap();
    let urls = vec!["https://m/1.jpg".to_owned(), "https://m/2.jpg".to_owned()];
    for (i, u) in urls.iter().enumerate() {
        upsert_image(conn, KEY, i + 1, u, &format!("image_store/B0TEST0001/0{}.jpg", i + 1)).unwrap();
    }
    let images = images_db::list_images(conn, KEY, &urls).unwrap();
    let blocks0 = [block("特色", "日本製", "日本製造", false), block("規格", "容量 2.4L", "容量 2.4L", true)];
    replace_blocks(conn, KEY, &images[0], &blocks0, "圖文說明：測試").unwrap();
    replace_blocks(conn, KEY, &images[1], &[block("注意事項", "熱湯禁止", "請勿倒入熱水", false)], "圖文說明：測試").unwrap();
    refresh_image_text(conn, KEY, &images, "test", &[]).unwrap();
    urls
}

#[test]
fn image_blocks_edit_include_and_replacement_rebuild_image_text() {
    let conn = open_db(Path::new(":memory:")).unwrap();
    let urls = seed_images(&conn);
    let image_md = |c: &Connection| row(c, IMAGE_SECTION).raw_translation;
    assert_eq!(image_md(&conn), "### 商品特色\n- 日本製造\n### 注意事項\n- 請勿倒入熱水", "重複的區塊預設不併入");

    let data = load(&conn, KEY, &urls).unwrap();
    assert_eq!(data.images.len(), 2);
    let dup = data.images[0].blocks[1].clone();
    set_include(&conn, &data, dup.id, true).unwrap();
    assert!(image_md(&conn).contains("### 規格\n- 容量 2.4L"), "勾選後併入");

    let first = data.images[0].blocks[0].clone();
    edit_block(&conn, &data, &first, "日本製ブリタ").unwrap();
    assert_eq!(row(&conn, IMAGE_SECTION).status, "failed", "區塊殘留假名 → failed");
    edit_block(&conn, &data, &first, "日本製").unwrap();
    assert_eq!(row(&conn, IMAGE_SECTION).status, "draft");

    // 第 2 張上傳翻譯圖：它的區塊不併入
    set_replacement(&conn, &data, data.images[1].image.id, Some("image_store/B0TEST0001/replaced/img02.jpg")).unwrap();
    assert!(!image_md(&conn).contains("請勿倒入熱水"));
    // 全部不併入 → image_text 列刪除（P5 質詢 2）
    set_replacement(&conn, &data, data.images[0].image.id, Some("image_store/B0TEST0001/replaced/img01.jpg")).unwrap();
    assert!(load_sections(&conn, KEY).unwrap().iter().all(|r| r.section != IMAGE_SECTION));
    // 取消上傳 → 恢復
    set_replacement(&conn, &data, data.images[1].image.id, None).unwrap();
    assert!(image_md(&conn).contains("請勿倒入熱水"));
}

#[test]
fn image_text_list_shrinks_to_nothing_deletes_stale_row() {
    let conn = open_db(Path::new(":memory:")).unwrap();
    let urls = seed_images(&conn);
    assert!(load_sections(&conn, KEY).unwrap().iter().any(|r| r.section == IMAGE_SECTION));
    // 使用者把兩張圖都從清單移除後再按「翻譯圖片」：清單內沒有任何區塊
    let none = images_db::list_images(&conn, KEY, &urls[..0]).unwrap();
    refresh_image_text(&conn, KEY, &none, "test", &[]).unwrap();
    assert!(load_sections(&conn, KEY).unwrap().iter().all(|r| r.section != IMAGE_SECTION));
}

#[test]
fn unchanged_refresh_keeps_approved() {
    let conn = open_db(Path::new(":memory:")).unwrap();
    let urls = seed_images(&conn);
    submit(&conn, KEY).unwrap();
    let images = images_db::list_images(&conn, KEY, &urls).unwrap();
    refresh_image_text(&conn, KEY, &images, "test", &[]).unwrap();
    assert_eq!(row(&conn, IMAGE_SECTION).status, "approved", "內容沒變不改狀態");
}

#[test]
fn issues_say_where_what_and_how_to_fix() {
    let conn = open_db(Path::new(":memory:")).unwrap();
    let urls = seed_images(&conn);
    let data = load(&conn, KEY, &urls).unwrap();
    assert!(issues(&data).is_empty());
    let first = data.images[0].blocks[0].clone();
    edit_block(&conn, &data, &first, "日本製ブリタ").unwrap();
    let data = load(&conn, KEY, &urls).unwrap();
    let found = issues(&data);
    assert_eq!(found.len(), 1, "{:?}", found);
    let issue = &found[0];
    assert_eq!(issue.at, IssueAt::Image(data.images[0].image.id));
    assert_eq!(issue.block, Some(first.id), "「跳到」要知道是哪一段");
    assert_eq!(issue.place, "圖 1［特色］");
    assert!(issue.detail.starts_with("原文「日本製」→ 譯文「日本製ブリタ」：譯文殘留日文假名"), "{}", issue.detail);
    assert!(issue.fix.contains("取消勾選"));
    // 不併入說明的區塊不算問題
    set_include(&conn, &data, first.id, false).unwrap();
    assert!(issues(&load(&conn, KEY, &urls).unwrap()).is_empty());
}

#[test]
fn text_issue_points_to_section() {
    let conn = open_db(Path::new(":memory:")).unwrap();
    seed(&conn);
    let specs = row(&conn, "specs");
    edit_text(&conn, KEY, &specs, "重量 50 克").unwrap();
    let data = load(&conn, KEY, &[]).unwrap();
    let found = issues(&data);
    assert!(found.iter().any(|i| i.at == IssueAt::Text(1) && i.place == "文字「商品規格」" && i.detail.contains("500")), "{:?}", found);
}

/// 手動檢查：DESC_DB=<products.db 副本> DESC_KEY=<商品網址>，以 --include-ignored --nocapture 執行
#[test]
#[ignore]
fn print_real_db_description() {
    let db = std::env::var("DESC_DB").expect("DESC_DB");
    let key = std::env::var("DESC_KEY").expect("DESC_KEY");
    let conn = open_db(Path::new(&db)).unwrap();
    let rows = load_sections(&conn, &key).unwrap();
    let md = compose_description(&rows.iter().collect::<Vec<_>>());
    println!("=====MD=====\n{}\n=====HTML=====\n{}", md, crate::models::markdown_to_shopify_html(&md));
}
