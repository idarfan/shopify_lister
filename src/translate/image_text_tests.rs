//! P5 圖片文字翻譯測試：假的 claude 腳本（P3 沙盒）＋暫存 SQLite＋程式產生的 PNG。

use super::*;
use crate::db::image_text_store::upsert_image;
use crate::db::translation_store::{load_translations, upsert_product};
use crate::models::ProductIds;
use crate::translate::cli::tests::{echo, Sandbox, AUTH};
use std::io::Cursor;

const URL: &str = "https://www.amazon.co.jp/dp/B0IMAGE001";

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x % 251) as u8, (y % 241) as u8, 90]));
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
    buf.into_inner()
}

fn envelope(blocks: serde_json::Value) -> String {
    serde_json::json!({
        "type": "result", "subtype": "success", "is_error": false, "api_error_status": null,
        "result": "", "total_cost_usd": 0.1, "structured_output": { "image_kind": "圖文說明", "reason": "測試", "blocks": blocks }
    })
    .to_string()
}

/// 跨段重疊時模型重複輸出同一句（ja 相同），程式要再去重一次
fn blocks_with_overlap_repeat() -> serde_json::Value {
    serde_json::json!([
        {"role": "標題", "ja": "ブリタ ポット型浄水器", "zh": "BRITA 濾水壺"},
        {"role": "規格", "ja": "容量２．４Ｌ", "zh": "容量 2.4L"},
        {"role": "規格", "ja": "容量 2.4L", "zh": "容量 2.4L"},
        {"role": "注意事項", "ja": "熱湯は入れないでください", "zh": "請勿倒入熱水"}
    ])
}

/// 腳本：記下這次工作目錄的檔案清單，再回傳 `json`
fn body(sb: &Sandbox, json: &str) -> String {
    format!("ls \"$PWD\" | tr '\\n' ' ' >> '{}/ls.txt'; echo >> '{}/ls.txt'\n{}", sb.root.display(), sb.root.display(), echo(json))
}

struct Fixture {
    db: std::path::PathBuf,
    urls: Vec<String>,
    paths: Vec<std::path::PathBuf>,
}

/// 建商品與圖片列；`sizes` 為 None 的圖只寫 DB、不建檔（檔案不存在）
fn fixture(sb: &Sandbox, sizes: &[Option<(u32, u32)>]) -> Fixture {
    let db = sb.root.join("t.db");
    let conn = crate::db::open_db(&db).unwrap();
    upsert_product(&conn, URL, URL, &ProductIds::default()).unwrap();
    let (mut urls, mut paths) = (Vec::new(), Vec::new());
    for (i, size) in sizes.iter().enumerate() {
        let url = format!("https://m.media-amazon.com/images/I/img{}.png", i + 1);
        let path = sb.root.join(format!("store_{:02}.png", i + 1));
        if let Some((w, h)) = size {
            std::fs::write(&path, png(*w, *h)).unwrap();
        }
        upsert_image(&conn, URL, i + 1, &url, &path.to_string_lossy()).unwrap();
        urls.push(url);
        paths.push(path);
    }
    Fixture { db, urls, paths }
}

async fn run(cfg: &CliConfig, f: &Fixture, force: bool) -> ImageOutcome {
    let job = ImageJob { source_url: format!("{}?th=1", URL), image_urls: f.urls.clone(), force, only: None };
    translate_images(&f.db, cfg, &job, |_| {}).await.unwrap()
}

fn stored_blocks(f: &Fixture) -> Vec<StoredBlock> {
    let conn = crate::db::open_db(&f.db).unwrap();
    let images = store::list_images(&conn, URL, &f.urls).unwrap();
    store::load_blocks(&conn, &images).unwrap()
}

fn image_text_row(f: &Fixture) -> Option<crate::db::translation_store::StoredTranslation> {
    let conn = crate::db::open_db(&f.db).unwrap();
    load_translations(&conn, URL).unwrap().into_iter().find(|r| r.section == "image_text")
}

#[test]
fn duplicate_detection_contains_or_similar() {
    let texts = vec!["- BRITA 濾水壺，容量 2.4L\n- 1 個濾芯約省下 1 萬日圓".to_owned()];
    assert!(is_duplicate("容量2.4L", &texts), "被包含");
    assert!(is_duplicate("1個濾芯約可省下1萬日圓", &texts), "相似度高（多一個字）");
    assert!(!is_duplicate("請勿倒入熱水", &texts));
    assert!(!is_duplicate("壺", &texts), "太短不判斷");
    assert!((similarity("abcd", "abcd") - 1.0).abs() < 1e-9);
}

#[test]
fn image_text_groups_by_role_and_skips_duplicates() {
    let b = |idx, role: &str, ja: &str, zh: &str, dup: bool| StoredBlock {
        id: 0,
        image_idx: idx,
        role: role.into(),
        ja: ja.into(),
        zh: zh.into(),
        zh_raw: zh.into(),
        edited: false,
        duplicate_of_text: dup,
        include_choice: None,
        included: !dup,
        retext: None,
        keep_original: false,
        accepted: false,
    };
    let blocks = vec![
        b(1, "注意事項", "熱湯は入れないでください", "請勿倒入熱水", false),
        b(1, "標題", "ブリタ", "BRITA", false),
        b(2, "規格", "容量 2.4L", "容量 2.4L", true),
        b(2, "其他", "日本製", "日本製造", false),
    ];
    let (source, markdown, errors) = build_image_text(&blocks).unwrap();
    assert_eq!(markdown, "### 商品特色\n- BRITA\n- 日本製造\n### 注意事項\n- 請勿倒入熱水");
    assert!(source.starts_with("### 商品特色\n- ブリタ"));
    assert!(errors.is_empty(), "{:?}", errors);
    let only_dup = vec![b(1, "規格", "容量 2.4L", "容量 2.4L", true)];
    assert!(build_image_text(&only_dup).is_none());
    let bad = vec![b(3, "特色", "ブリタ", "ブリタ", false)];
    assert!(build_image_text(&bad).unwrap().2[0].starts_with("圖 3「ブリタ」：譯文殘留日文假名"));
}

#[tokio::test]
async fn long_image_is_one_call_with_three_segments_and_leaves_nothing_behind() {
    let sb = Sandbox::new("p5_long");
    let f = fixture(&sb, &[Some((800, 4000))]);
    let mtime = std::fs::metadata(&f.paths[0]).unwrap().modified().unwrap();
    let cfg = sb.config(&body(&sb, &envelope(blocks_with_overlap_repeat())), 5_000);
    let out = run(&cfg, &f, false).await;
    assert_eq!((out.called, out.translated, out.cached), (1, 1, 0));
    assert_eq!(sb.calls(), 1, "一張原圖的所有切段放在同一次呼叫");
    assert_eq!(sb.read("ls.txt").trim(), "img01_seg01.jpg img01_seg02.jpg img01_seg03.jpg");
    assert!(sb.read("args.txt").contains("--max-turns\n6\n"), "3 段 → 3＋3 回合");

    let blocks = stored_blocks(&f);
    let ja: Vec<&str> = blocks.iter().map(|b| b.ja.as_str()).collect();
    assert_eq!(ja, ["ブリタ ポット型浄水器", "容量２．４Ｌ", "熱湯は入れないでください"], "重疊區重複的區塊只留一個");
    let row = image_text_row(&f).expect("要產生 image_text 翻譯");
    assert_eq!(row.status, "draft");
    assert_eq!(row.raw_translation.as_deref(), Some("### 商品特色\n- BRITA 濾水壺\n### 規格\n- 容量 2.4L\n### 注意事項\n- 請勿倒入熱水"));

    sb.assert_tmp_clean();
    assert_eq!(std::fs::metadata(&f.paths[0]).unwrap().modified().unwrap(), mtime, "原圖不可被修改");

    // 已翻過的圖不再呼叫；重翻才會
    let again = run(&cfg, &f, false).await;
    assert_eq!((again.called, again.cached), (0, 1));
    assert_eq!(sb.calls(), 1);
    run(&cfg, &f, true).await;
    assert_eq!(sb.calls(), 2);
}

#[tokio::test]
async fn missing_file_is_a_warning_and_other_images_finish() {
    let sb = Sandbox::new("p5_missing");
    let f = fixture(&sb, &[Some((970, 600)), None, Some((970, 300))]);
    let cfg = sb.config(&body(&sb, &envelope(serde_json::json!([{"role": "特色", "ja": "日本製", "zh": "日本製造"}]))), 5_000);
    let out = run(&cfg, &f, false).await;
    assert_eq!((out.called, out.translated), (2, 2));
    assert_eq!(out.warnings.len(), 1);
    assert!(out.warnings[0].starts_with("圖 2：檔案不存在或讀不到"), "{}", out.warnings[0]);
    assert!(out.status_line().contains("⚠️ 圖 2"));
    let row = image_text_row(&f).unwrap();
    assert!(row.warnings_json.unwrap().contains("圖 2：檔案不存在"));
    assert_eq!(sb.read("ls.txt").lines().map(str::trim).collect::<Vec<_>>(), ["img01_seg01.png", "img03_seg01.png"]);
}

#[tokio::test]
async fn block_repeating_text_translation_is_marked_and_not_merged() {
    let sb = Sandbox::new("p5_dup");
    let f = fixture(&sb, &[Some((970, 600))]);
    {
        let conn = crate::db::open_db(&f.db).unwrap();
        crate::db::translation_store::save_translation(&conn, &crate::db::translation_store::TranslationRecord {
            product_key: URL,
            section: "features",
            source_hash: "h",
            source_text: "- 容量２．４Ｌ",
            raw_translation: Some("- BRITA 濾水壺，容量 2.4L"),
            status: "draft",
            warnings_json: "[]",
            error: None,
            model: "m",
        })
        .unwrap();
    }
    let cfg = sb.config(&body(&sb, &envelope(blocks_with_overlap_repeat())), 5_000);
    let out = run(&cfg, &f, false).await;
    assert_eq!((out.blocks, out.duplicates), (3, 2));
    let blocks = stored_blocks(&f);
    let dup: Vec<(&str, bool)> = blocks.iter().map(|b| (b.zh.as_str(), b.duplicate_of_text)).collect();
    assert_eq!(dup, [("BRITA 濾水壺", true), ("容量 2.4L", true), ("請勿倒入熱水", false)]);
    assert_eq!(image_text_row(&f).unwrap().raw_translation.as_deref(), Some("### 注意事項\n- 請勿倒入熱水"));
}

#[tokio::test]
async fn auth_error_stops_remaining_images() {
    let sb = Sandbox::new("p5_auth");
    let f = fixture(&sb, &[Some((970, 600)), Some((970, 600))]);
    let out = run(&sb.config(&echo(AUTH), 5_000), &f, false).await;
    assert_eq!(sb.calls(), 1, "登入錯誤後不再呼叫");
    assert!(out.status_line().starts_with("❌ 圖片翻譯中止"));
    assert!(image_text_row(&f).is_none());
    sb.assert_tmp_clean();
}

/// 真實呼叫（會用到 Claude Pro 額度）：工作目錄要有 `p5_long.png`（800x4000，日文 6 行，2 行在重疊區）。
/// 預先存一段 P4 文字譯文，檢查重複區塊會被標記。
/// 執行：在放了圖的目錄跑 `p5_real_call --ignored --nocapture`
#[tokio::test]
#[ignore = "真實呼叫 claude（wsl.exe），會用到 Pro 額度"]
async fn p5_real_call_long_image() {
    let image = std::path::absolute("p5_long.png").unwrap();
    let mtime = std::fs::metadata(&image).expect("工作目錄要有 p5_long.png").modified().unwrap();
    let db = std::env::temp_dir().join(format!("shopify_lister_p5_real_{}.db", crate::test_dirs::run_id()));
    let _ = std::fs::remove_file(&db);
    let url = "https://m.media-amazon.com/images/I/p5long.png".to_owned();
    {
        let conn = crate::db::open_db(&db).unwrap();
        upsert_product(&conn, URL, URL, &ProductIds::default()).unwrap();
        upsert_image(&conn, URL, 1, &url, &image.to_string_lossy()).unwrap();
        crate::db::translation_store::save_translation(&conn, &crate::db::translation_store::TranslationRecord {
            product_key: URL, section: "features", source_hash: "h", source_text: "- カートリッジ１個で約１万円お得",
            raw_translation: Some("- 1 個濾芯約省下 1 萬日圓"), status: "draft", warnings_json: "[]", error: None, model: "m",
        })
        .unwrap();
    }
    let config = CliConfig::wsl_default();
    let job = ImageJob { source_url: URL.into(), image_urls: vec![url], force: false, only: None };
    let started = std::time::Instant::now();
    let out = translate_images(&db, &config, &job, |s| println!("status: {}", s)).await.unwrap();
    println!("outcome: {:?}  elapsed_ms: {}", out, started.elapsed().as_millis());
    println!("status_line: {}", out.status_line());
    let conn = crate::db::open_db(&db).unwrap();
    let images = store::list_images(&conn, URL, &job.image_urls).unwrap();
    let blocks = store::load_blocks(&conn, &images).unwrap();
    for b in &blocks {
        println!("[{}] dup={} ja={} | zh={}", b.role, b.duplicate_of_text, b.ja, b.zh);
    }
    let row = load_translations(&conn, URL).unwrap().into_iter().find(|r| r.section == "image_text");
    println!("image_text: {:?}", row);
    let left: Vec<_> = std::fs::read_dir(&config.tmp_root).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    println!("translate_tmp 剩餘：{:?}", left);
    let unique: HashSet<String> = blocks.iter().map(|b| compact(&b.ja)).collect();
    drop(conn);
    let _ = std::fs::remove_file(&db);
    assert_eq!(out.called, 1);
    assert_eq!(unique.len(), blocks.len(), "不可有重複的區塊");
    assert!(left.is_empty());
    assert_eq!(std::fs::metadata(&image).unwrap().modified().unwrap(), mtime, "原圖不可被修改");
}

/// P6 使用者裁示：以圖為主的圖不取文字（即使模型回了區塊），判斷與理由存 DB；舊 image_text 列跟著刪除
#[tokio::test]
async fn photo_image_keeps_no_blocks_and_records_judgement() {
    let sb = Sandbox::new("p6_photo");
    let f = fixture(&sb, &[Some((400, 400))]);
    let json = serde_json::json!({
        "type": "result", "subtype": "success", "is_error": false, "api_error_status": null,
        "result": "", "total_cost_usd": 0.1,
        "structured_output": { "image_kind": "以圖為主", "reason": "包裝盒照片，文字只是包裝印刷",
            "blocks": [{"role": "其他", "ja": "水ぬれ注意", "zh": "小心潮濕"}] }
    })
    .to_string();
    let cfg = sb.config(&body(&sb, &json), 5_000);
    let out = run(&cfg, &f, false).await;
    assert_eq!((out.translated, out.photos, out.blocks), (1, 1, 0));
    assert!(out.status_line().contains("1 張以圖為主"), "{}", out.status_line());
    assert!(stored_blocks(&f).is_empty());
    assert!(image_text_row(&f).is_none());
    let conn = crate::db::open_db(&f.db).unwrap();
    let images = store::list_images(&conn, URL, &f.urls).unwrap();
    assert_eq!(images[0].text_judgement.as_deref(), Some("以圖為主：包裝盒照片，文字只是包裝印刷"));
}

/// 裁示 55「🔁 重翻這張」：只呼叫一次、只換那一張；其他圖的區塊與說明譯文都還在
#[tokio::test]
async fn retranslate_one_image_leaves_the_others_alone() {
    let sb = Sandbox::new("p18_one");
    let f = fixture(&sb, &[Some((300, 300)), Some((300, 300))]);
    let first = sb.config(&body(&sb, &envelope(serde_json::json!([{"role": "特色", "ja": "日本製", "zh": "日本製造"}]))), 5_000);
    run(&first, &f, false).await;
    assert_eq!(sb.calls(), 2);
    let again = sb.config(&body(&sb, &envelope(serde_json::json!([{"role": "特色", "ja": "国産", "zh": "國產"}]))), 5_000);
    let job = ImageJob { source_url: URL.into(), image_urls: f.urls.clone(), force: true, only: Some(f.urls[1].clone()) };
    let out = translate_images(&f.db, &again, &job, |_| {}).await.unwrap();
    assert_eq!(sb.calls(), 3, "只多呼叫一次");
    assert_eq!((out.translated, out.cached), (1, 1));
    let zh: Vec<(i64, String)> = stored_blocks(&f).into_iter().map(|b| (b.image_idx, b.zh)).collect();
    assert_eq!(zh, vec![(1, "日本製造".to_owned()), (2, "國產".to_owned())], "圖 1 不動、圖 2 換成新譯文");
    let text = image_text_row(&f).expect("說明譯文仍依整份清單重建").raw_translation.unwrap_or_default();
    assert!(text.contains("日本製造") && text.contains("國產"), "{text}");
}
