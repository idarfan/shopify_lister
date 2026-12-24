//! P6b 換字接進流程的測試：OCR 輸出解析、Claude 範圍對回圖上的框、去字重畫存檔、審閱問題與提醒、上架取代圖。

use super::*;
use crate::db::image_text_store::{replace_blocks, replacements, upsert_image, NewBlock};
use crate::db::open_db;
use crate::db::translation_store::upsert_product;
use crate::models::ProductIds;
use crate::review;
use image::{Rgba, RgbaImage};
use sha2::{Digest, Sha256};

const KEY: &str = "https://www.amazon.co.jp/dp/B0RETEXT01";

/// 兩行 OCR：第 1 行 3 個字（黑＋黑＋橘），第 2 行 2 個字
const OCR_JSON: &str = "\u{feff}[{\"id\":1,\"words\":[{\"t\":\"野\",\"x0\":20,\"y0\":20,\"x1\":50,\"y1\":50},{\"t\":\"菜\",\"x0\":52,\"y0\":20,\"x1\":82,\"y1\":50},{\"t\":\"贅\",\"x0\":90,\"y0\":20,\"x1\":120,\"y1\":50}]},{\"id\":2,\"words\":[{\"t\":\"長\",\"x0\":20,\"y0\":70,\"x1\":50,\"y1\":100},{\"t\":\"期\",\"x0\":52,\"y0\":70,\"x1\":82,\"y1\":100}]},{\"id\":3,\"words\":[]}]";

fn block(ja: &str, zh: &str, lines: Vec<LineSpan>) -> ImageBlock {
    ImageBlock { role: "特色".into(), ja: ja.into(), zh: zh.into(), lines, align: Some(Align::Justify), face: Some(Face::Sans), bold: Some(true), region: vec![], cells: vec![], region_ocr: false }
}

#[test]
fn parse_ocr_output_and_budget() {
    let lines = ocr::parse(OCR_JSON).unwrap();
    assert_eq!(lines.len(), 2, "沒有字的行丟掉，BOM 不影響");
    assert_eq!(lines[0].text(), "野菜贅");
    assert_eq!(lines[0].span_rect(0, 1), Some(Rect { x0: 20, y0: 20, x1: 82, y1: 50 }));
    assert_eq!(lines[0].span_rect(2, 3), None, "超出字數");
    assert_eq!(lines[0].budget(), 3, "行寬 100 ÷ 行高 30 ≈ 3 字");
    let listing = ocr::prompt_listing(&lines);
    assert!(listing.contains("行1 「野菜贅」 框(20,20)-(120,50) 約3字 字：0:野@20-50 1:菜@52-82 2:贅@90-120"), "{}", listing);
    assert!(ocr::parse("  ").unwrap().is_empty());
    assert!(ocr::parse("not json").is_err());
}

#[test]
fn prompt_section_without_ocr_asks_for_empty_lines() {
    assert!(prompt_section(&[], None).contains("lines 一律回空陣列"));
    let lines = ocr::parse(OCR_JSON).unwrap();
    let with = prompt_section(&lines, Some((1500, 1500)));
    assert!(with.contains("OCR 文字行") && with.contains("行2 「長期」"));
    assert!(with.contains("原圖 1500×1500 像素") && !with.contains("切段"));
    let tall = prompt_section(&lines, Some((1000, 3000)));
    assert!(tall.contains("第 1 段＝原圖 y 0～1500"), "{}", tall);
}

#[test]
fn resolve_uses_claude_region_when_ocr_missed() {
    let lines = ocr::parse(OCR_JSON).unwrap();
    let with_region = |r: Vec<i32>| resolve(&ImageBlock { region: r, ..block("大標", "大標", vec![]) }, &lines).unwrap();
    let style = with_region(vec![100, 50, 900, 200]).unwrap();
    assert_eq!((style.boxes, style.region), (vec![Rect { x0: 100, y0: 50, x1: 900, y1: 200 }], true));
    assert_eq!(with_region(vec![1, 2, 3]), None, "不是 4 個數");
    assert_eq!(with_region(vec![500, 50, 100, 200]), None, "顛倒");
}

#[test]
fn resolve_spans_to_boxes_and_rejects_bad_ranges() {
    let lines = ocr::parse(OCR_JSON).unwrap();
    assert_eq!(resolve(&block("x", "y", vec![]), &lines), Ok(None), "沒有範圍＝未換字");
    let style = resolve(&block("野菜", "蔬菜", vec![LineSpan { line: 1, from: 0, to: 1 }, LineSpan { line: 2, from: 0, to: 1 }]), &lines)
        .unwrap()
        .unwrap();
    assert_eq!(style.boxes, vec![Rect { x0: 20, y0: 20, x1: 82, y1: 50 }, Rect { x0: 20, y0: 70, x1: 82, y1: 100 }]);
    assert_eq!((style.align, style.face, style.bold, style.color), (Align::Justify, Face::Sans, true, None));
    let bad = |s: LineSpan| resolve(&block("x", "y", vec![s]), &lines).unwrap_err();
    assert!(bad(LineSpan { line: 9, from: 0, to: 0 }).contains("沒有第 9 行"));
    assert!(bad(LineSpan { line: 1, from: 2, to: 1 }).contains("顛倒"));
    assert!(bad(LineSpan { line: 1, from: 0, to: 5 }).contains("沒有第 0～5 個字"));
}

/// 淺色底、黑字的測試圖；回傳路徑與 sha256
fn write_original(dir: &Path) -> (String, String) {
    let mut img = RgbaImage::from_pixel(200, 130, Rgba([245, 240, 225, 255]));
    for (x0, y0) in [(22, 22), (54, 22), (22, 72), (54, 72)] {
        for y in y0..y0 + 26 {
            for x in x0..x0 + 26 {
                if (x - x0) % 8 < 3 || (y - y0) % 9 < 3 {
                    img.put_pixel(x, y, Rgba([25, 25, 25, 255]));
                }
            }
        }
    }
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("01.png");
    img.save(&path).unwrap();
    let path = path.to_string_lossy().into_owned();
    let sha = sha_of(&path);
    (path, sha)
}

fn sha_of(path: &str) -> String {
    Sha256::digest(std::fs::read(path).unwrap()).iter().map(|b| format!("{:02x}", b)).collect()
}

#[test]
fn build_edit_rerender_and_listing_replacement() {
    let dir = std::env::temp_dir().join(format!("p6b_retext_{}", crate::test_dirs::run_id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (original, original_sha) = write_original(&dir);
    let conn = open_db(Path::new(":memory:")).unwrap();
    upsert_product(&conn, KEY, KEY, &ProductIds::default()).unwrap();
    let url = "https://m/retext.jpg".to_owned();
    upsert_image(&conn, KEY, 1, &url, &original).unwrap();
    let image = store::list_images(&conn, KEY, std::slice::from_ref(&url)).unwrap().remove(0);
    let lines = ocr::parse(OCR_JSON).unwrap();
    let on_image = resolve(&block("野菜", "蔬菜", vec![LineSpan { line: 1, from: 0, to: 1 }]), &lines).unwrap();
    let blocks = [
        NewBlock { role: "特色".into(), ja: "野菜".into(), zh: "蔬菜".into(), duplicate_of_text: false, retext: on_image },
        NewBlock { role: "特色".into(), ja: "長期保存".into(), zh: "長期保存".into(), duplicate_of_text: false, retext: None },
    ];
    replace_blocks(&conn, KEY, &image, &blocks, "圖文說明：測試").unwrap();

    let first = build_image(&conn, &image, &[]).unwrap().composite.expect("有區塊要換字");
    assert!(Path::new(&first).exists() && first.contains("retext"), "合成圖存在 retext/：{}", first);
    let data = review::load(&conn, KEY, std::slice::from_ref(&url)).unwrap();
    let img = &data.images[0];
    assert_eq!(img.image.effective_replacement(), Some(first.as_str()));
    let bg = img.image.retext_bg_path.clone().unwrap();
    assert!(Path::new(&bg).exists());
    let style = img.blocks[0].retext.clone().unwrap();
    assert_eq!(style.rendered.as_deref(), Some("蔬菜"));
    assert_eq!(style.boxes, blocks[0].retext.as_ref().unwrap().boxes, "存回的是換字前的字框，下次重畫從同一個起點算（P30）");
    assert!(style.color.is_some_and(|c| c.iter().all(|v| *v < 80)), "取到黑字顏色：{:?}", style.color);
    assert!(img.blocks.iter().all(|b| !b.included), "換字的圖譯文不併入說明（使用者裁示）");
    assert!(review::issues(&data).is_empty(), "{:?}", review::issues(&data));
    let reminders = review::reminders(&data);
    assert_eq!(reminders.len(), 1, "OCR 沒抓到的區塊列成提醒");
    assert!(reminders[0].detail.contains("長期保存"));
    assert_eq!(replacements(&conn, KEY).unwrap().get(&url), Some(&first), "上架用換字圖");

    // 改譯文 → 圖上是舊字（擋送出）→ 重畫後解除、檔案換新、舊檔刪除
    review::edit_block(&conn, &data, &img.blocks[0], "鮮蔬").unwrap();
    let data = review::load(&conn, KEY, std::slice::from_ref(&url)).unwrap();
    let stale = review::issues(&data);
    assert!(stale.len() == 1 && stale[0].detail.contains("圖上還是舊的字"), "{:?}", stale);
    review::rerender(&conn, &data, image.id).unwrap();
    let data = review::load(&conn, KEY, std::slice::from_ref(&url)).unwrap();
    assert!(review::issues(&data).is_empty(), "{:?}", review::issues(&data));
    let second = data.images[0].image.retext_path.clone().unwrap();
    assert_ne!(second, first, "檔名含內容雜湊，預覽才會更新");
    assert!(!Path::new(&first).exists(), "舊合成圖已刪");
    assert_eq!(data.images[0].image.retext_bg_path.as_deref(), Some(bg.as_str()), "重畫沿用背景圖層");

    // 使用者上傳的優先；取消上傳回到換字圖
    store::set_replacement(&conn, image.id, Some("upload.png")).unwrap();
    assert_eq!(replacements(&conn, KEY).unwrap().get(&url).map(String::as_str), Some("upload.png"));
    store::set_replacement(&conn, image.id, None).unwrap();
    assert_eq!(replacements(&conn, KEY).unwrap().get(&url), Some(&second));

    // 裁示 43：整張改用原圖 → 上架用原圖、不算換字、譯文照原圖規則併入說明；換字圖保留，改回就恢復
    review::set_use_original(&conn, &data, image.id, true).unwrap();
    let data = review::load(&conn, KEY, std::slice::from_ref(&url)).unwrap();
    let img = &data.images[0];
    assert!(img.image.use_original);
    assert!(replacements(&conn, KEY).unwrap().is_empty(), "上架用原圖");
    assert_eq!(img.image.effective_replacement(), None);
    assert!(!review::uses_retext(img));
    assert!(review::reminders(&data).is_empty(), "不換字就沒有未換字提醒");
    assert!(img.blocks.iter().any(|b| b.included), "原圖的譯文照預設併入說明");
    assert_eq!(img.image.retext_path.as_deref(), Some(second.as_str()), "換字圖欄位保留");
    assert!(Path::new(&second).exists(), "換字圖檔案保留");
    review::set_use_original(&conn, &data, image.id, false).unwrap();
    assert_eq!(replacements(&conn, KEY).unwrap().get(&url), Some(&second), "改回換字圖");

    assert_eq!(sha_of(&original), original_sha, "原圖只讀");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn overflow_is_an_issue_and_remove_old_only_touches_retext_dir() {
    let dir = std::env::temp_dir().join(format!("p6b_overflow_{}", crate::test_dirs::run_id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (original, _) = write_original(&dir);
    let conn = open_db(Path::new(":memory:")).unwrap();
    upsert_product(&conn, KEY, KEY, &ProductIds::default()).unwrap();
    let url = "https://m/overflow.jpg".to_owned();
    upsert_image(&conn, KEY, 1, &url, &original).unwrap();
    let image = store::list_images(&conn, KEY, std::slice::from_ref(&url)).unwrap().remove(0);
    let lines = ocr::parse(OCR_JSON).unwrap();
    let retext = resolve(&block("野", "這段譯文遠遠超過原本一個字的空間", vec![LineSpan { line: 1, from: 0, to: 0 }]), &lines).unwrap();
    let zh = "這段譯文遠遠超過原本一個字的空間".to_owned();
    replace_blocks(&conn, KEY, &image, &[NewBlock { role: "特色".into(), ja: "野".into(), zh, duplicate_of_text: false, retext }], "圖文說明：測試").unwrap();
    build_image(&conn, &image, &[]).unwrap();
    let data = review::load(&conn, KEY, std::slice::from_ref(&url)).unwrap();
    let issues = review::issues(&data);
    assert!(issues.len() == 1 && issues[0].detail.contains("太長"), "{:?}", issues);

    files::remove_old(&original);
    assert!(Path::new(&original).exists(), "retext/ 以外的檔案不刪");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 實機：Rust 透過 PowerShell 呼叫 Windows 日文 OCR（只在 Windows 版跑）。
/// 執行：`RETEXT_OCR_IMAGE=<圖> [RETEXT_OCR_EXPECT=<字>] WSLENV=RETEXT_OCR_IMAGE/p:RETEXT_OCR_EXPECT cargo test --target x86_64-pc-windows-gnu ocr_real_windows -- --ignored --nocapture`
#[cfg(windows)]
#[test]
#[ignore = "需要 Windows 與樣品圖（RETEXT_OCR_IMAGE）"]
fn ocr_real_windows() {
    let path = std::env::var("RETEXT_OCR_IMAGE").expect("請設定 RETEXT_OCR_IMAGE");
    let started = std::time::Instant::now();
    let lines = ocr::run(Path::new(&path)).unwrap();
    println!("OCR {} 行，耗時 {:?}", lines.len(), started.elapsed());
    for l in &lines {
        println!("{}", ocr::prompt_listing(std::slice::from_ref(l)).chars().take(80).collect::<String>());
    }
    // RETEXT_OCR_EXPECT：要抓到的字（預設「召」＝お召し上がり方樣品的標題）
    let expect = std::env::var("RETEXT_OCR_EXPECT").unwrap_or_else(|_| "召".into());
    assert!(lines.iter().any(|l| l.text().contains(&expect)), "抓到含「{}」的那一行", expect);
}


/// 使用者對處理不好的那段按「取消（用原圖）」：只有那段保留原字（不擦、不畫），其他段照常換字；
/// 那段不擋送出、不列提醒、不併入；恢復後重新換上；全部取消就沒有換字圖（上架用原圖）
#[test]
fn keep_original_block_leaves_its_region_untouched() {
    let dir = std::env::temp_dir().join(format!("p6b_keep_{}", crate::test_dirs::run_id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (original, original_sha) = write_original(&dir);
    let conn = open_db(Path::new(":memory:")).unwrap();
    upsert_product(&conn, KEY, KEY, &ProductIds::default()).unwrap();
    let url = "https://m/keep.jpg".to_owned();
    upsert_image(&conn, KEY, 1, &url, &original).unwrap();
    let image = store::list_images(&conn, KEY, std::slice::from_ref(&url)).unwrap().remove(0);
    let lines = ocr::parse(OCR_JSON).unwrap();
    let long = "這段譯文遠遠超過原本一個字的空間";
    let top = resolve(&block("野菜", long, vec![LineSpan { line: 1, from: 0, to: 1 }]), &lines).unwrap();
    // 譯文要跟原文不同（相同的不擦不畫）
    let bottom = resolve(&block("長期", "長時", vec![LineSpan { line: 2, from: 0, to: 1 }]), &lines).unwrap();
    let blocks = [
        NewBlock { role: "特色".into(), ja: "野菜".into(), zh: long.into(), duplicate_of_text: false, retext: top },
        NewBlock { role: "特色".into(), ja: "長期".into(), zh: "長時".into(), duplicate_of_text: false, retext: bottom },
        NewBlock { role: "特色".into(), ja: "保存".into(), zh: "保存".into(), duplicate_of_text: false, retext: None },
    ];
    replace_blocks(&conn, KEY, &image, &blocks, "圖文說明：測試").unwrap();
    build_image(&conn, &image, &[]).unwrap().composite.unwrap();
    let load = || review::load(&conn, KEY, std::slice::from_ref(&url)).unwrap();
    let data = load();
    assert_eq!(review::issues(&data).len(), 1, "第 1 段太長擋送出");
    assert_eq!(review::reminders(&data).len(), 1, "第 3 段沒找到位置");
    let ids: Vec<i64> = data.images[0].blocks.iter().map(|b| b.id).collect();

    // 取消第 1 段（太長）與第 3 段（提醒）
    review::set_block_keep_original(&conn, &data, ids[0], true).unwrap();
    let data = load();
    review::set_block_keep_original(&conn, &data, ids[2], true).unwrap();
    let data = load();
    assert!(review::issues(&data).is_empty() && review::reminders(&data).is_empty(), "取消的段不擋送出、不提醒");
    assert!(data.images[0].blocks.iter().all(|b| !b.included), "換字圖的譯文不併入");
    let composite = data.images[0].image.retext_path.clone().expect("第 2 段仍換字");
    let orig = image::open(&original).unwrap().to_rgba8();
    let out = image::open(&composite).unwrap().to_rgba8();
    let same = |x0: u32, y0: u32, x1: u32, y1: u32| (y0..y1).all(|y| (x0..x1).all(|x| orig.get_pixel(x, y) == out.get_pixel(x, y)));
    assert!(same(0, 0, 200, 60), "取消那段的位置保留原圖");
    assert!(!same(20, 70, 82, 100), "第 2 段已換字");

    // 恢復第 1 段：重新換上，又變成太長擋送出
    review::set_block_keep_original(&conn, &data, ids[0], false).unwrap();
    assert_eq!(review::issues(&load()).len(), 1);

    // 三段都取消：沒有換字圖，上架用原圖
    let data = load();
    review::set_block_keep_original(&conn, &data, ids[0], true).unwrap();
    let data = load();
    review::set_block_keep_original(&conn, &data, ids[1], true).unwrap();
    let data = load();
    assert_eq!(data.images[0].image.retext_path, None);
    assert!(replacements(&conn, KEY).unwrap().is_empty(), "上架用原圖");
    assert!(!Path::new(&composite).exists(), "舊換字圖已刪");
    assert_eq!(sha_of(&original), original_sha, "原圖只讀");
    let _ = std::fs::remove_dir_all(&dir);
}


/// 使用者按「確認」接受譯文：驗證 error 不擋送出；改了譯文就失效；可取消確認
#[test]
fn accept_block_clears_validation_issue_until_edited() {
    let dir = std::env::temp_dir().join(format!("p6b_accept_{}", crate::test_dirs::run_id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (original, _) = write_original(&dir);
    let conn = open_db(Path::new(":memory:")).unwrap();
    upsert_product(&conn, KEY, KEY, &ProductIds::default()).unwrap();
    let url = "https://m/accept.jpg".to_owned();
    upsert_image(&conn, KEY, 1, &url, &original).unwrap();
    let image = store::list_images(&conn, KEY, std::slice::from_ref(&url)).unwrap().remove(0);
    let lines = ocr::parse(OCR_JSON).unwrap();
    let retext = resolve(&block("Point 01 野菜", "蔬菜", vec![LineSpan { line: 1, from: 0, to: 1 }]), &lines).unwrap();
    let nb = NewBlock { role: "特色".into(), ja: "Point 01 野菜".into(), zh: "蔬菜".into(), duplicate_of_text: false, retext };
    replace_blocks(&conn, KEY, &image, &[nb], "圖文說明：測試").unwrap();
    build_image(&conn, &image, &[]).unwrap().composite.unwrap();
    let load = || review::load(&conn, KEY, std::slice::from_ref(&url)).unwrap();
    let data = load();
    assert_eq!(review::issues(&data).len(), 1, "缺少數字 1 擋送出");
    let id = data.images[0].blocks[0].id;

    review::set_block_accepted(&conn, &data, id, true).unwrap();
    let data = load();
    assert!(data.images[0].blocks[0].accepted);
    assert!(review::issues(&data).is_empty(), "確認後不擋送出");

    review::edit_block(&conn, &data, &data.images[0].blocks[0], "鮮蔬").unwrap();
    let data = load();
    assert!(!data.images[0].blocks[0].accepted, "改了譯文確認失效");
    review::rerender(&conn, &data, image.id).unwrap();
    assert_eq!(review::issues(&load()).len(), 1, "又擋送出");

    let data = load();
    review::set_block_accepted(&conn, &data, id, true).unwrap();
    let data = load();
    review::set_block_accepted(&conn, &data, id, false).unwrap();
    assert_eq!(review::issues(&load()).len(), 1, "取消確認");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 縮小版補抓大字：座標乘回原尺寸、同列相鄰的段合成一行、與原尺寸重疊的不重複加、行號重編
#[test]
fn merge_passes_adds_large_text_from_small_pass() {
    let w = |t: &str, x0, y0, x1, y1| ocr::OcrWord { t: t.into(), x0, y0, x1, y1 };
    let full = vec![ocr::OcrLine { id: 1, words: vec![w("手", 833, 548, 890, 606), w("軽", 898, 548, 956, 606)] }];
    let small = vec![
        ocr::OcrLine { id: 1, words: vec![w("お", 97, 44, 142, 93), w("に", 218, 44, 249, 92)] },
        ocr::OcrLine { id: 2, words: vec![w("手", 416, 274, 445, 303), w("軽", 449, 274, 478, 303)] },
        ocr::OcrLine { id: 3, words: vec![w("く", 264, 44, 285, 88), w("す", 601, 42, 653, 99)] },
    ];
    let merged = ocr::merge_passes(full, small, ocr::SMALL_SCALE);
    assert_eq!(merged.len(), 2, "{:?}", merged);
    assert_eq!(merged[0].text(), "手軽");
    assert_eq!(merged[1].id, 2);
    assert_eq!(merged[1].text(), "おにくす", "同列兩段合成一行");
    assert_eq!(merged[1].span_rect(0, 3), Some(Rect { x0: 194, y0: 84, x1: 1306, y1: 198 }));
}


#[test]
fn span_missing_the_last_or_first_word_is_widened_to_match_ja() {
    // 實例：「温めても常温でも」Claude 只指到「で」（第 0～6 個字），最後的「も」沒擦掉
    let json = "[{\"id\":1,\"words\":[{\"t\":\"ロ\",\"x0\":0,\"y0\":0,\"x1\":10,\"y1\":10},{\"t\":\"温\",\"x0\":20,\"y0\":0,\"x1\":30,\"y1\":10},{\"t\":\"め\",\"x0\":30,\"y0\":0,\"x1\":40,\"y1\":10},{\"t\":\"て\",\"x0\":40,\"y0\":0,\"x1\":50,\"y1\":10},{\"t\":\"も\",\"x0\":50,\"y0\":0,\"x1\":60,\"y1\":10},{\"t\":\"常\",\"x0\":60,\"y0\":0,\"x1\":70,\"y1\":10},{\"t\":\"温\",\"x0\":70,\"y0\":0,\"x1\":80,\"y1\":10},{\"t\":\"で\",\"x0\":80,\"y0\":0,\"x1\":90,\"y1\":10},{\"t\":\"も\",\"x0\":90,\"y0\":0,\"x1\":100,\"y1\":10},{\"t\":\"お\",\"x0\":110,\"y0\":0,\"x1\":120,\"y1\":10}]}]";
    let lines = ocr::parse(json).unwrap();
    let at = |from, to| resolve(&block("温めても常温でも", "加熱或常溫", vec![LineSpan { line: 1, from, to }]), &lines).unwrap().unwrap().boxes;
    assert_eq!(at(1, 7), vec![Rect { x0: 20, y0: 0, x1: 100, y1: 10 }], "尾端補上「も」，不吃到下一段「お」");
    assert_eq!(at(2, 8), vec![Rect { x0: 20, y0: 0, x1: 100, y1: 10 }], "開頭補上「温」，不吃到勾選框「ロ」");
    assert_eq!(at(1, 8), vec![Rect { x0: 20, y0: 0, x1: 100, y1: 10 }], "範圍正確就不動");
}

#[test]
fn tilted_ocr_boxes_are_turned_back_onto_the_image() {
    // 裁示 56 實例：B0HFJBNHFL 圖 10（1940×1200），Windows OCR 判斷斜 3.4°，標題「製品仕様」的框一路往上斜（y0 102→74），原圖標題是水平的
    let json = r#"[{"angle":3.4,"lines":[{"id":1,"words":[{"t":"製","x0":119,"y0":102,"x1":246,"y1":236},{"t":"品","x0":270,"y0":94,"x1":391,"y1":226},{"t":"仕","x0":407,"y0":87,"x1":542,"y1":217},{"t":"様","x0":555,"y0":74,"x1":696,"y1":209}]}]},{"angle":null,"lines":[]}]"#;
    let mut passes = ocr::parse_passes(json).unwrap().into_iter();
    let full = passes.next().unwrap();
    assert_eq!(full.angle, Some(3.4));
    assert!(passes.next().unwrap().lines.is_empty(), "沒有字的那次 angle 是 null");
    let lines = ocr::unrotate(full.lines, full.angle, 1940, 1200);
    let centers: Vec<i32> = lines[0].words.iter().map(|w| (w.y0 + w.y1) / 2).collect();
    assert!(centers.iter().max().unwrap() - centers.iter().min().unwrap() <= 3, "轉回後四個字在同一水平線：{:?}", centers);
    // 實際筆畫：「製」約 x 145～250、y 55～190（原圖量得），轉回後框中心要落在字上
    let first = &lines[0].words[0];
    assert!((first.x0 + first.x1) / 2 > 185 && (first.x0 + first.x1) / 2 < 215 && centers[0] > 110 && centers[0] < 135, "{:?}", first);
    assert_eq!(first.x1 - first.x0, 127, "大小不變");
}

#[test]
fn untilted_ocr_boxes_are_left_alone() {
    let w = ocr::OcrWord { t: "野".into(), x0: 20, y0: 20, x1: 50, y1: 50 };
    let lines = vec![ocr::OcrLine { id: 1, words: vec![w.clone()] }];
    assert_eq!(ocr::unrotate(lines.clone(), Some(0.0), 100, 100), lines);
    assert_eq!(ocr::unrotate(lines.clone(), None, 100, 100), lines);
    // 舊版腳本沒有 angle 欄位也讀得進來
    let old = ocr::parse_passes(r#"[{"lines":[{"id":1,"words":[{"t":"野","x0":20,"y0":20,"x1":50,"y1":50}]}]}]"#).unwrap();
    assert_eq!(old[0].angle, None);
}

#[test]
fn untranslated_word_next_to_the_span_is_kept() {
    // 裁示 56 實例：B0HFJBNHFL 圖 9「2026改良モデル」，Claude 只取「改良モデル」（第 1～5 個字），「2026」不在任何區塊
    let json = r#"[{"id":5,"words":[{"t":"2026","x0":1023,"y0":96,"x1":1141,"y1":138},{"t":"改","x0":1148,"y0":98,"x1":1181,"y1":132},{"t":"良","x0":1184,"y0":96,"x1":1215,"y1":132},{"t":"モ","x0":1222,"y0":98,"x1":1251,"y1":127},{"t":"テ","x0":1257,"y0":95,"x1":1286,"y1":127},{"t":"ル","x0":1289,"y0":95,"x1":1323,"y1":124}]}]"#;
    let lines = ocr::parse(json).unwrap();
    let style = resolve(&block("改良モデル", "改良款", vec![LineSpan { line: 5, from: 1, to: 5 }]), &lines).unwrap().unwrap();
    assert_eq!(style.keep, vec![Rect { x0: 1023, y0: 96, x1: 1141, y1: 138 }, Rect { x0: 1141, y0: 96, x1: 1143, y1: 138 }], "「2026」與到「改」之間的空隙列為不可擦（字、空隙兩塊邊貼邊）");
    // 原文含它的就不保護（整行都要換）
    let whole = resolve(&block("2026改良モデル", "2026改良款", vec![LineSpan { line: 5, from: 1, to: 5 }]), &lines).unwrap().unwrap();
    assert!(whole.keep.is_empty(), "{:?}", whole.keep);
}

#[test]
fn single_percent_sign_next_to_the_span_is_kept() {
    // 裁示 57 實例：B0HFJBNHFL 圖 9「2%配合」，Claude 只取「配合」（第 2～3 個字）：「%」被擦掉、沒重畫，變成「2 添加」
    let json = r#"[{"id":83,"words":[{"t":"2","x0":934,"y0":1500,"x1":952,"y1":1524},{"t":"%","x0":958,"y0":1500,"x1":982,"y1":1524},{"t":"配","x0":986,"y0":1500,"x1":1008,"y1":1524},{"t":"合","x0":1010,"y0":1500,"x1":1032,"y1":1524}]}]"#;
    let lines = ocr::parse(json).unwrap();
    let style = resolve(&block("配合", "添加", vec![LineSpan { line: 83, from: 2, to: 3 }]), &lines).unwrap().unwrap();
    assert_eq!(style.keep, vec![Rect { x0: 958, y0: 1500, x1: 982, y1: 1524 }]);
}

#[test]
fn gap_before_an_untranslated_unit_is_kept_too() {
    // 實例：B0HFJBNHFL 圖 10「内容量：300ml」，Claude 只取「内容量：300」，OCR 只認出「ml」的「l」：「m」在空隙裡，也不可擦
    let json = r#"[{"id":4,"words":[{"t":"内","x0":100,"y0":170,"x1":124,"y1":194},{"t":"300","x0":180,"y0":166,"x1":240,"y1":196},{"t":"l","x0":262,"y0":176,"x1":268,"y1":196}]}]"#;
    let lines = ocr::parse(json).unwrap();
    let style = resolve(&block("内容量：300", "容量:300", vec![LineSpan { line: 4, from: 0, to: 1 }]), &lines).unwrap().unwrap();
    assert_eq!(style.keep, vec![Rect { x0: 262, y0: 176, x1: 268, y1: 196 }, Rect { x0: 245, y0: 176, x1: 262, y1: 196 }]);
}

#[test]
fn unit_after_a_number_that_ocr_missed_is_carried() {
    // 實例：B0HFJBNHFL 圖 10「内容量：300ml」，OCR 這行只到「300」，Claude 原文也只到「300」。
    // 裁示 59：「ml」一起擦、搬到畫好的數字後面，整列照原本對齊連著排（以前保留原位，標籤和數字中間空一大段）
    let json = r#"[{"id":4,"words":[{"t":"内","x0":258,"y0":492,"x1":284,"y1":522},{"t":"容","x0":290,"y0":491,"x1":316,"y1":521},{"t":"量","x0":323,"y0":492,"x1":350,"y1":521},{"t":":","x0":363,"y0":496,"x1":370,"y1":518},{"t":"300","x0":385,"y0":483,"x1":466,"y1":525}]}]"#;
    let lines = ocr::parse(json).unwrap();
    let span = vec![LineSpan { line: 4, from: 0, to: 4 }];
    let style = resolve(&block("内容量：300", "容量:300", span.clone()), &lines).unwrap().unwrap();
    assert_eq!(style.carry, Some(Rect { x0: 471, y0: 483, x1: 534, y1: 525 }));
    assert!(style.keep.is_empty(), "{:?}", style.keep);
    assert_ne!(style.align, Align::ValueEnd, "不再貼到單位左邊");
    // 譯文自己帶單位（重畫一份）就照常擦
    let with_unit = resolve(&block("内容量：300ml", "容量:300ml", span), &lines).unwrap().unwrap();
    assert!(with_unit.keep.is_empty(), "{:?}", with_unit.keep);
}

/// 審查 P21 r1 問題 1：裁切重跑 OCR 失敗時，重畫照舊用大約範圍完成，不標成已跑過（下次再試）
#[test]
fn redraw_completes_when_region_ocr_fails() {
    let dir = std::env::temp_dir().join(format!("p21_region_fail_{}", crate::test_dirs::run_id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (original, _) = write_original(&dir);
    let conn = open_db(Path::new(":memory:")).unwrap();
    upsert_product(&conn, KEY, KEY, &ProductIds::default()).unwrap();
    let url = "https://m/region.jpg".to_owned();
    upsert_image(&conn, KEY, 1, &url, &original).unwrap();
    let image = store::list_images(&conn, KEY, std::slice::from_ref(&url)).unwrap().remove(0);
    let lines = ocr::parse(OCR_JSON).unwrap();
    let raw = vec![ImageBlock { region: vec![15, 65, 90, 105], ..block("長期", "長時", vec![]) }];
    let styles = super::super::image_positions::styles_for(&raw, &lines, |_, _| {});
    let blocks = [NewBlock { role: "特色".into(), ja: "長期".into(), zh: "長時".into(), duplicate_of_text: false, retext: styles[0].clone() }];
    replace_blocks(&conn, KEY, &image, &blocks, "圖文說明：測試").unwrap();
    let (ocr_json, sources) = super::super::image_positions::source_json(&raw, &lines).unwrap();
    store::save_sources(&conn, image.id, &ocr_json, &sources).unwrap();

    let filled = super::super::region_ocr::fill_with(&conn, image.id, |_| Err(anyhow::anyhow!("PowerShell 逾時"))).unwrap();
    assert_eq!(filled.found, 0);
    assert!(filled.failed.len() == 1 && filled.failed[0].contains("PowerShell 逾時"), "{:?}", filled.failed);
    let (_, rows) = store::load_sources(&conn, image.id).unwrap().unwrap();
    assert!(!rows[0].1.contains("region_ocr"), "失敗不標成已跑過，下次重畫再試");

    let (out, positions) = redraw_after_fill(&conn, &image, filled).unwrap();
    assert!(out.composite.is_some_and(|p| Path::new(&p).exists()), "照舊用大約範圍畫完");
    assert_eq!(positions, super::super::image_positions::Positions::Recomputed { mismatched: 0, ocr_failed: 1 });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn span_with_no_matching_characters_keeps_the_japanese() {
    // 裁示 59 實例：B0HFJBNHFL 圖 9「万本」指到「第〇」（麥穗、盾牌）：不擦不畫，不可畫在錯的位置
    let json = r#"[{"id":56,"words":[{"t":"も","x0":53,"y0":955,"x1":99,"y1":994},{"t":"10","x0":116,"y0":926,"x1":201,"y1":989},{"t":"第","x0":332,"y0":891,"x1":407,"y1":989},{"t":"〇","x0":438,"y0":885,"x1":527,"y1":993}]}]"#;
    let lines = ocr::parse(json).unwrap();
    let style = resolve(&block("万本", "万瓶", vec![LineSpan { line: 56, from: 2, to: 3 }]), &lines).unwrap().unwrap();
    assert!(style.unchanged);
    // 有一個字相同就照常換字
    let style = resolve(&block("10万本", "10万瓶", vec![LineSpan { line: 56, from: 1, to: 3 }]), &lines).unwrap().unwrap();
    assert!(!style.unchanged);
}
#[test]
fn misplaced_block_is_not_drawn_but_a_stale_unchanged_mark_is_ignored() {
    let lines = ocr::parse(r#"[{"id":56,"words":[{"t":"第","x0":332,"y0":891,"x1":407,"y1":989}]}]"#).unwrap();
    let misplaced = resolve(&block("万本", "万瓶", vec![LineSpan { line: 56, from: 0, to: 0 }]), &lines).unwrap().unwrap();
    let stored = |zh: &str, s: BlockStyle| crate::db::image_text_store::StoredBlock {
        id: 1, image_idx: 9, role: "特色".into(), ja: "万本".into(), zh: zh.into(), zh_raw: zh.into(), edited: false,
        duplicate_of_text: false, include_choice: None, included: false, retext: Some(s), keep_original: false, accepted: false,
    };
    assert!(items(&[stored("万瓶", misplaced.clone())])[0].2.unchanged, "位置不可信：保留日文");
    // 上次譯文跟原文一樣存下的 unchanged，改了譯文後不可沿用
    let stale = BlockStyle { misplaced: false, unchanged: true, ..misplaced };
    assert!(!items(&[stored("万瓶", stale)])[0].2.unchanged);
}

/// P30：存回只更新換字的結果（顏色、畫上的譯文、排不下、直書），字框與其他排字依據照換字前
#[test]
fn saved_style_keeps_input_layout_and_takes_results() {
    let input = BlockStyle { region: true, bold: false, ink_height: None, box_colors: vec![], ..style(&block("野", "蔬", vec![]), vec![Rect { x0: 20, y0: 20, x1: 50, y1: 50 }], true) };
    let built = BlockStyle {
        boxes: vec![Rect { x0: 16, y0: 18, x1: 58, y1: 52 }],
        region: false,
        bold: true,
        ink_height: Some(28.0),
        ink_center: Some(35.0),
        box_colors: vec![[1, 2, 3]],
        color: Some([10, 20, 30]),
        rendered: Some("蔬".into()),
        overflow: true,
        vertical: Some(false),
        ..input.clone()
    };
    let saved = saved_style(&input, &built);
    assert_eq!(saved, BlockStyle { color: Some([10, 20, 30]), rendered: Some("蔬".into()), overflow: true, vertical: Some(false), ..input });
}

/// P43：告訴 Claude 的原圖寬高要跟 OCR 字框同一個方向（轉正後）
#[test]
fn image_size_is_upright() {
    use crate::image_upright::test_exif::jpeg_bytes;
    assert_eq!(image_size(&jpeg_bytes(400, 100, 6)), Some((100, 400)));
    assert_eq!(image_size(&jpeg_bytes(400, 100, 1)), Some((400, 100)));
}
