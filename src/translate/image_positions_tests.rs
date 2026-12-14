//! P18（裁示 55）：位置來源存起來，重畫時用現行程式重算字框；舊翻譯沒存就沿用舊框。

use super::*;
use crate::db::image_text_store::{list_images, load_blocks, replace_blocks, save_sources, upsert_image, NewBlock};
use crate::db::open_db;
use crate::db::translation_store::upsert_product;
use crate::models::ProductIds;
use crate::retext::ocr;
use crate::retext::typeset::Align;
use crate::retext::Face;
use crate::translate::schema::LineSpan;
use std::path::Path;

const KEY: &str = "https://www.amazon.co.jp/dp/B0POSITION1";
const OCR_JSON: &str = "[{\"id\":1,\"words\":[{\"t\":\"野\",\"x0\":20,\"y0\":20,\"x1\":50,\"y1\":50},{\"t\":\"菜\",\"x0\":52,\"y0\":20,\"x1\":82,\"y1\":50}]},{\"id\":2,\"words\":[{\"t\":\"長\",\"x0\":20,\"y0\":70,\"x1\":50,\"y1\":100},{\"t\":\"期\",\"x0\":52,\"y0\":70,\"x1\":82,\"y1\":100}]}]";

fn block(ja: &str, zh: &str, line: u32) -> ImageBlock {
    let lines = vec![LineSpan { line, from: 0, to: 1 }];
    ImageBlock { role: "特色".into(), ja: ja.into(), zh: zh.into(), lines, align: Some(Align::Justify), face: Some(Face::Sans), bold: Some(true), region: vec![], cells: vec![], region_ocr: false }
}

/// 一張圖、兩個區塊；回傳（連線, 圖片 id, 區塊來源, OCR）
fn setup() -> (Connection, i64, Vec<ImageBlock>, Vec<OcrLine>) {
    let conn = open_db(Path::new(":memory:")).unwrap();
    upsert_product(&conn, KEY, KEY, &ProductIds::default()).unwrap();
    let url = "https://m/pos.jpg".to_owned();
    upsert_image(&conn, KEY, 1, &url, "no-file.jpg").unwrap();
    let image = list_images(&conn, KEY, std::slice::from_ref(&url)).unwrap().remove(0);
    let lines = ocr::parse(OCR_JSON).unwrap();
    let raw = vec![block("野菜", "蔬菜", 1), block("長期", "長時", 2)];
    let styles = styles_for(&raw, &lines, |_, _| {});
    let blocks: Vec<NewBlock> = raw
        .iter()
        .zip(&styles)
        .map(|(b, s)| NewBlock { role: b.role.clone(), ja: b.ja.clone(), zh: b.zh.clone(), duplicate_of_text: false, retext: s.clone() })
        .collect();
    replace_blocks(&conn, KEY, &image, &blocks, "圖文說明：測試").unwrap();
    (conn, image.id, raw, lines)
}

fn stored_boxes(conn: &Connection, image_id: i64) -> Vec<Option<Vec<crate::retext::mask::Rect>>> {
    let image = crate::db::image_text_store::get_image(conn, image_id).unwrap();
    load_blocks(conn, std::slice::from_ref(&image)).unwrap().into_iter().map(|b| b.retext.map(|s| s.boxes)).collect()
}

#[test]
fn old_translation_without_sources_keeps_its_boxes() {
    let (conn, id, _, _) = setup();
    let before = stored_boxes(&conn, id);
    assert_eq!(recompute(&conn, id).unwrap(), Positions::NoSource);
    assert_eq!(stored_boxes(&conn, id), before, "沒有位置來源：不動");
}

#[test]
fn saved_sources_let_redraw_recompute_the_boxes() {
    let (conn, id, raw, lines) = setup();
    let expected = stored_boxes(&conn, id);
    let (ocr_json, sources) = source_json(&raw, &lines).unwrap();
    save_sources(&conn, id, &ocr_json, &sources).unwrap();
    // 模擬舊程式算錯的框：重算後要回到現行程式的結果
    conn.execute("UPDATE image_text_blocks SET retext_json = NULL WHERE image_id = ?1", [id]).unwrap();
    assert!(stored_boxes(&conn, id).iter().all(Option::is_none));
    assert_eq!(recompute(&conn, id).unwrap(), Positions::Recomputed { mismatched: 0, ocr_failed: 0 });
    assert_eq!(stored_boxes(&conn, id), expected);
}

#[test]
fn mismatched_blocks_are_counted_not_silently_dropped() {
    // 位置來源裡有一段對不上 OCR（第 99 行根本不存在）：重算要數出來，不是靜靜丟掉
    let conn = open_db(Path::new(":memory:")).unwrap();
    upsert_product(&conn, KEY, KEY, &ProductIds::default()).unwrap();
    let url = "https://m/mismatch.jpg".to_owned();
    upsert_image(&conn, KEY, 1, &url, "no-file.jpg").unwrap();
    let image = list_images(&conn, KEY, std::slice::from_ref(&url)).unwrap().remove(0);
    let lines = ocr::parse(OCR_JSON).unwrap();
    let raw = vec![block("野菜", "蔬菜", 1), block("不存在", "不存在", 99)];
    let styles = styles_for(&raw, &lines, |_, _| {});
    let blocks: Vec<NewBlock> = raw
        .iter()
        .zip(&styles)
        .map(|(b, s)| NewBlock { role: b.role.clone(), ja: b.ja.clone(), zh: b.zh.clone(), duplicate_of_text: false, retext: s.clone() })
        .collect();
    replace_blocks(&conn, KEY, &image, &blocks, "圖文說明：測試").unwrap();
    let (ocr_json, sources) = source_json(&raw, &lines).unwrap();
    save_sources(&conn, image.id, &ocr_json, &sources).unwrap();
    assert_eq!(recompute(&conn, image.id).unwrap(), Positions::Recomputed { mismatched: 1, ocr_failed: 0 });
    let boxes = stored_boxes(&conn, image.id);
    assert!(boxes[0].is_some() && boxes[1].is_none(), "對得上的留著、對不上的列為未換字：{boxes:?}");
}

#[test]
fn user_edits_and_choices_survive_recompute() {
    let (conn, id, raw, lines) = setup();
    let (ocr_json, sources) = source_json(&raw, &lines).unwrap();
    save_sources(&conn, id, &ocr_json, &sources).unwrap();
    conn.execute("UPDATE image_text_blocks SET zh_edited = '鮮蔬', keep_original = 1, include_in_description = 1, accepted_zh = '鮮蔬' WHERE image_id = ?1 AND sort_order % 1000 = 0", [id]).unwrap();
    recompute(&conn, id).unwrap();
    let row: (String, i64, i64, String) = conn
        .query_row("SELECT zh_edited, keep_original, include_in_description, accepted_zh FROM image_text_blocks WHERE image_id = ?1 ORDER BY sort_order LIMIT 1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap();
    assert_eq!(row, ("鮮蔬".to_owned(), 1, 1, "鮮蔬".to_owned()));
}

#[test]
fn source_count_must_match_blocks_and_retranslate_clears_old_ocr() {
    let (conn, id, raw, lines) = setup();
    let (ocr_json, sources) = source_json(&raw, &lines).unwrap();
    assert!(save_sources(&conn, id, &ocr_json, &sources[..1]).is_err(), "筆數對不上要報錯");
    save_sources(&conn, id, &ocr_json, &sources).unwrap();
    // 重翻（replace_blocks）會清掉舊的 OCR：新區塊沒存來源前，不會拿舊 OCR 配新區塊
    let image = crate::db::image_text_store::get_image(&conn, id).unwrap();
    replace_blocks(&conn, KEY, &image, &[], "圖文說明：測試").unwrap();
    assert_eq!(recompute(&conn, id).unwrap(), Positions::NoSource);
}
