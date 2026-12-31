//! 裁示 44：直書區塊不擦不畫、譯文放圖下白底區；升版重畫只做一次。

use super::*;
use crate::db::image_text_store::{replace_blocks, upsert_image, NewBlock};
use crate::db::open_db;
use crate::db::translation_store::upsert_product;
use crate::models::ProductIds;
use crate::retext::files::BlockStyle;
use crate::retext::typeset::Align;
use crate::retext::Face;
use crate::translate::image_retext::resolve;
use crate::translate::schema::{ImageBlock, LineSpan};
use image::{Rgba, RgbaImage};
use std::path::Path;

const KEY: &str = "https://www.amazon.co.jp/dp/B0VERTIC01";

/// 一欄直書 4 個字（x 160～184，y 20～124）
const OCR_JSON: &str = "[{\"id\":1,\"words\":[{\"t\":\"肌\",\"x0\":160,\"y0\":20,\"x1\":184,\"y1\":44},{\"t\":\"に\",\"x0\":160,\"y0\":46,\"x1\":184,\"y1\":70},{\"t\":\"触\",\"x0\":160,\"y0\":74,\"x1\":184,\"y1\":98},{\"t\":\"れ\",\"x0\":160,\"y0\":100,\"x1\":184,\"y1\":124}]}]";

fn write_original(dir: &Path) -> String {
    let mut img = RgbaImage::from_pixel(200, 160, Rgba([235, 235, 235, 255]));
    for y in 20..124 {
        for x in 164..180 {
            if y % 6 < 3 {
                img.put_pixel(x, y, Rgba([20, 20, 20, 255]));
            }
        }
    }
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("04.png");
    img.save(&path).unwrap();
    path.to_string_lossy().into_owned()
}

/// 第 4 個值是暫存資料夾：測試結束才刪（原圖、換字圖都在裡面）
fn setup(name: &str) -> (Connection, StoredImage, String, crate::test_dirs::TestDir) {
    let tmp = crate::test_dirs::TestDir::new(&format!("p11_{name}"));
    let original = write_original(tmp.path());
    let conn = open_db(Path::new(":memory:")).unwrap();
    upsert_product(&conn, KEY, KEY, &ProductIds::default()).unwrap();
    let url = "https://m/vertical.jpg".to_owned();
    upsert_image(&conn, KEY, 4, &url, &original).unwrap();
    let image = store::list_images(&conn, KEY, std::slice::from_ref(&url)).unwrap().remove(0);
    (conn, image, original, tmp)
}

fn vertical_block() -> ImageBlock {
    ImageBlock {
        role: "特色".into(),
        ja: "肌に触れ".into(),
        zh: "接觸肌膚".into(),
        lines: vec![LineSpan { line: 1, from: 0, to: 3 }],
        align: Some(Align::Left),
        face: Some(Face::Sans),
        bold: Some(false),
        region: vec![],
        cells: vec![],
        region_ocr: false,
    }
}

fn size(path: &str) -> (u32, u32) {
    image::image_dimensions(path).unwrap()
}

#[test]
fn vertical_block_keeps_japanese_and_goes_to_band_below() {
    let (conn, image, original, _tmp) = setup("band");
    let style = resolve(&vertical_block(), &crate::retext::ocr::parse(OCR_JSON).unwrap()).unwrap().unwrap();
    assert_eq!(style.vertical, Some(true), "OCR 框窄高＝直書");
    let block = NewBlock { role: "特色".into(), ja: "肌に触れ".into(), zh: "接觸肌膚".into(), duplicate_of_text: false, retext: Some(style) };
    replace_blocks(&conn, KEY, &image, &[block], "圖文說明：測試").unwrap();

    let composite = build_image(&conn, &image, &[]).unwrap().composite.expect("有區塊");
    let fresh = store::get_image(&conn, image.id).unwrap();
    let (w, h) = size(&composite);
    assert_eq!(w, 200, "與圖等寬");
    assert!(h > 160, "下方加白底區：{}", h);
    assert_eq!(size(fresh.retext_bg_path.as_deref().unwrap()), (200, 160), "背景圖層維持原尺寸");
    let out = image::open(&composite).unwrap().to_rgba8();
    let orig = image::open(&original).unwrap().to_rgba8();
    let column_same = (20..124).all(|y| (160..184).all(|x| out.get_pixel(x, y) == orig.get_pixel(x, y)));
    assert!(column_same, "直書原文不擦不畫");
    let blocks = store::load_blocks(&conn, std::slice::from_ref(&fresh)).unwrap();
    let saved = blocks[0].retext.clone().unwrap();
    assert_eq!((saved.vertical, saved.overflow, saved.rendered.as_deref()), (Some(true), false, Some("接觸肌膚")));
    assert!(review_has_no_issue(&conn), "直書不算排不下");
}

fn review_has_no_issue(conn: &Connection) -> bool {
    let data = crate::review::load(conn, KEY, &["https://m/vertical.jpg".to_owned()]).unwrap();
    crate::review::issues(&data).is_empty()
}

/// 舊資料：框已被撐寬、沒有 vertical 欄位
fn old_style() -> BlockStyle {
    let json = r#"{"boxes":[{"x0":120,"y0":20,"x1":190,"y1":124},{"x0":100,"y0":20,"x1":190,"y1":110}],"align":"left","face":"sans","bold":false,"color":[20,20,20],"rendered":"接觸肌膚"}"#;
    serde_json::from_str(json).unwrap()
}

fn store_old(conn: &Connection, image: &StoredImage, keep_original: bool) {
    let block = NewBlock { role: "特色".into(), ja: "肌に触れ".into(), zh: "接觸肌膚".into(), duplicate_of_text: false, retext: Some(old_style()) };
    replace_blocks(conn, KEY, image, &[block], "圖文說明：測試").unwrap();
    store::set_retext(conn, image.id, Some(&image.local_path), None).unwrap();
    if keep_original {
        conn.execute("UPDATE image_text_blocks SET keep_original = 1 WHERE image_id = ?1", [image.id]).unwrap();
    }
}

#[test]
fn old_vertical_images_are_redrawn_once() {
    let (conn, image, _, _tmp) = setup("once");
    store_old(&conn, &image, false);
    assert_eq!(old_style().vertical, None);
    assert_eq!(affected(&conn).unwrap().len(), 1, "舊資料依框推估為直書");
    let seen = std::cell::RefCell::new(Vec::new());
    let outcome = run_once(&conn, |i, n| seen.borrow_mut().push((i, n))).unwrap().unwrap();
    assert_eq!(outcome, Outcome { redrawn: 1, failed: vec![], warnings: vec![] });
    assert_eq!(*seen.borrow(), vec![(1, 1)]);
    let fresh = store::get_image(&conn, image.id).unwrap();
    assert!(size(fresh.retext_path.as_deref().unwrap()).1 > 160, "重畫後有白底區");
    assert!(summary(&outcome).contains("已把 1 張"));
    assert_eq!(run_once(&conn, |_, _| ()).unwrap(), None, "只做一次");
}

#[test]
fn cancelled_vertical_blocks_and_failures_are_handled() {
    let (conn, image, _, _tmp) = setup("skip");
    store_old(&conn, &image, true);
    assert!(affected(&conn).unwrap().is_empty(), "「取消（用原圖）」的段不算");
    let outcome = Outcome { redrawn: 2, failed: vec!["圖 3：讀不到原圖".into()], warnings: vec![] };
    assert!(summary(&outcome).starts_with("⚠️") && summary(&outcome).contains("1 張失敗"));
    let (conn, image, original, _tmp) = setup("fail");
    store_old(&conn, &image, false);
    std::fs::remove_file(&original).unwrap();
    let failed = run_once(&conn, |_, _| ()).unwrap().unwrap();
    assert_eq!((failed.redrawn, failed.failed.len()), (0, 1));
    assert!(run_once(&conn, |_, _| ()).unwrap().is_some(), "有失敗不記完成，下次再試");
}

#[test]
fn horizontal_lines_are_not_vertical() {
    let style: BlockStyle = serde_json::from_str(r#"{"boxes":[{"x0":40,"y0":100,"x1":900,"y1":140},{"x0":40,"y0":150,"x1":900,"y1":190}],"align":"left","face":"sans","bold":false}"#).unwrap();
    assert!(!is_vertical(&style));
    assert!(is_vertical(&BlockStyle { vertical: Some(true), ..style.clone() }), "有判斷結果就照用");
}

/// 審查 P11 r1 質詢 1：對真實含直書的圖跑一次完整「翻譯圖片」（OCR＋Claude＋resolve＋換字），印出各區塊判斷結果。
/// 執行（Windows 測試執行檔，cwd＝測試副本資料夾）：`P11_PRODUCT=<商品網址> P11_IMAGE_URL=<圖片網址> <測試執行檔> p11_real_translate_one_image --ignored --nocapture`
#[test]
#[ignore = "真實呼叫 claude（wsl.exe），會用到 Pro 額度；需要 Windows OCR"]
fn p11_real_translate_one_image() {
    use crate::translate::cli::CliConfig;
    use crate::translate::image_text::{translate_images, ImageJob};
    let product = std::env::var("P11_PRODUCT").expect("P11_PRODUCT");
    let image_url = std::env::var("P11_IMAGE_URL").expect("P11_IMAGE_URL");
    let db = Path::new(crate::db::DB_PATH);
    let job = ImageJob { source_url: product.clone(), image_urls: vec![image_url.clone()], force: true, only: None };
    let rt = tokio::runtime::Runtime::new().unwrap();
    let outcome = rt.block_on(translate_images(db, &CliConfig::wsl_default(), &job, |s| println!("狀態：{}", s))).unwrap();
    println!("結果：{}", outcome.status_line());
    let conn = open_db(db).unwrap();
    let image = store::list_images(&conn, &product, &[image_url]).unwrap().remove(0);
    println!("換字圖：{:?}", image.retext_path);
    for b in store::load_blocks(&conn, std::slice::from_ref(&image)).unwrap() {
        let s = b.retext.as_ref();
        println!(
            "區塊 {} role={} vertical={:?} heading={:?} boxes={:?} ja={} zh={}",
            b.id,
            b.role,
            s.map(|s| s.vertical),
            s.map(|s| s.heading),
            s.map(|s| s.boxes.iter().map(|r| (r.x0, r.y0, r.x1, r.y1)).collect::<Vec<_>>()),
            b.ja,
            b.zh
        );
    }
}

#[test]
fn repair_warnings_are_shown_in_the_summary() {
    // 裁示 60：照片大字 AI 修補失敗（已改用一般修補）不算失敗，但要提醒
    let outcome = Outcome { redrawn: 2, failed: vec![], warnings: vec!["圖 7：照片大字的 AI 修補失敗，改用一般修補（x）".into()] };
    let s = summary(&outcome);
    assert!(s.starts_with("✅ 已把 2 張") && s.contains("⚠️ 1 張提醒：圖 7：照片大字的 AI 修補失敗"), "{s}");
}
