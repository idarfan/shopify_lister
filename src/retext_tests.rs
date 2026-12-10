//! P6b 圖片換字測試：遮罩只含筆畫、修補無縫、排版不超出行框；樣品產生（ignored）。

use super::*;
use image::{Luma, Rgba};

fn gradient(w: u32, h: u32) -> RgbaImage {
    // 平滑漸層（實際背景不會有鋸齒狀的突然跳色）
    RgbaImage::from_fn(w, h, |x, y| Rgba([180 + (x / 2) as u8, 170 + y as u8, 150, 255]))
}

/// 在 (x0..x1, y0..y1) 畫一條黑色「筆畫」
fn stroke(img: &mut RgbaImage, x0: u32, x1: u32, y0: u32, y1: u32) {
    for y in y0..y1 {
        for x in x0..x1 {
            img.put_pixel(x, y, Rgba([20, 20, 20, 255]));
        }
    }
}

fn fonts() -> Fonts {
    Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型")
}

#[test]
fn mask_marks_only_strokes_not_whole_box() {
    let mut img = gradient(120, 60);
    stroke(&mut img, 30, 36, 20, 40);
    stroke(&mut img, 60, 90, 28, 32);
    let rect = Rect { x0: 25, y0: 15, x1: 95, y1: 45 };
    let mut m = GrayImage::new(120, 60);
    let info = mask::mark_text(&img, &rect, &mut m);
    assert_eq!(info.text_color, [20, 20, 20]);
    // 筆畫與其 2px 邊都標到
    assert_eq!(m.get_pixel(33, 30), &Luma([255]));
    assert_eq!(m.get_pixel(29, 30), &Luma([255]), "擴張 2px");
    // 框內、離筆畫遠的背景不標（不是整塊框）
    assert_eq!(m.get_pixel(50, 18), &Luma([0]));
    assert_eq!(m.get_pixel(75, 42), &Luma([0]));
    let marked = m.pixels().filter(|p| p.0[0] == 255).count();
    let box_area = (rect.width() * rect.height()) as usize;
    assert!(marked < box_area / 3, "只標筆畫：{} / {}", marked, box_area);
}

#[test]
fn inpaint_continues_background_without_block() {
    let clean = gradient(120, 60);
    let mut img = clean.clone();
    stroke(&mut img, 30, 36, 20, 40);
    let mut m = GrayImage::new(120, 60);
    let rect = Rect { x0: 25, y0: 15, x1: 45, y1: 45 };
    mask::mark_text(&img, &rect, &mut m);
    let out = inpaint::inpaint(&img, &m, &[rect]);
    let mut worst = 0i32;
    for (x, y, p) in m.enumerate_pixels() {
        if p.0[0] == 255 {
            let (a, b) = (out.get_pixel(x, y).0, clean.get_pixel(x, y).0);
            worst = worst.max((0..3).map(|c| (a[c] as i32 - b[c] as i32).abs()).max().unwrap());
        } else {
            assert_eq!(out.get_pixel(x, y), img.get_pixel(x, y), "遮罩外的像素不動");
        }
    }
    assert!(worst <= 24, "修補後與原背景差距 {}", worst);
}

#[test]
fn layout_stays_inside_boxes_and_shrinks_when_needed() {
    let f = fonts();
    let font = f.get(Face::Sans, true).unwrap();
    let boxes = [Rect { x0: 100, y0: 500, x1: 1000, y1: 536 }, Rect { x0: 100, y0: 556, x1: 900, y1: 592 }];
    let text = "請勿剪開袋子（調理包）的封口，直接放入熱水中煮沸3～5分鐘後，再倒入盤子等容器中食用。";
    let lay = typeset::layout(&font, text, &boxes, Align::Left).unwrap();
    assert_eq!(lay.glyphs.iter().map(|g| g.ch).collect::<String>(), text, "一個字都不少");
    for g in &lay.glyphs {
        assert!(g.x >= 100.0 && g.x < 1000.0 + lay.px * 0.6, "{:?}", g);
    }
    assert!((lay.px - 36.0 / 0.88).abs() < 0.01 || lay.px < 36.0 / 0.88, "字高對齊原行高");
    // 太長放不下時縮小，仍放不下就回 None（列給使用者）
    let tiny = [Rect { x0: 0, y0: 0, x1: 120, y1: 30 }];
    assert!(typeset::layout(&font, text, &tiny, Align::Left).is_none());
}

#[test]
fn justify_fills_single_line_box() {
    let f = fonts();
    let font = f.get(Face::Sans, true).unwrap();
    let rect = Rect { x0: 1010, y0: 899, x1: 1329, y1: 961 };
    let lay = typeset::layout(&font, "奢華食譜", &[rect], Align::Justify).unwrap();
    let last = lay.glyphs.last().unwrap();
    assert!((last.x + lay.px - 1329.0).abs() < 1.0, "最後一字貼齊框右緣：{} + {}", last.x, lay.px);
    assert!(lay.glyphs.windows(2).all(|w| w[1].x - w[0].x > lay.px), "字距有加寬");
}

/// P6b 樣品：`RETEXT_POC_DIR` 內有 `original.png` 與 `groups.json`，輸出各圖層與左右對照圖。
/// 執行：`RETEXT_POC_DIR=<資料夾> cargo test p6b_poc -- --ignored --nocapture`
#[test]
#[ignore = "需要樣品資料夾（RETEXT_POC_DIR）"]
fn p6b_poc() {
    let dir = std::path::PathBuf::from(std::env::var("RETEXT_POC_DIR").expect("請設定 RETEXT_POC_DIR"));
    let original = image::open(dir.join("original.png")).unwrap().to_rgba8();
    let groups: Vec<Group> = serde_json::from_str(&std::fs::read_to_string(dir.join("groups.json")).unwrap()).unwrap();
    for (g, r) in groups.iter().zip(refine(&original, &groups)) {
        println!("{} {:?} → {:?}", g.zh, g.boxes, r.boxes);
    }
    let started = std::time::Instant::now();
    let layers = retext(&original, &groups, &fonts()).unwrap();
    println!("groups {}  耗時 {:?}  排不下 {:?}", groups.len(), started.elapsed(), layers.overflow);
    layers.mask.save(dir.join("layer_mask.png")).unwrap();
    layers.background.save(dir.join("layer_background.png")).unwrap();
    layers.text.save(dir.join("layer_text.png")).unwrap();
    layers.composite.save(dir.join("composite.png")).unwrap();
    let (w, h) = original.dimensions();
    let mut side = RgbaImage::from_pixel(w * 2 + 20, h, Rgba([255, 255, 255, 255]));
    image::imageops::overlay(&mut side, &original, 0, 0);
    image::imageops::overlay(&mut side, &layers.composite, (w + 20) as i64, 0);
    side.save(dir.join("side_by_side.png")).unwrap();
}

#[test]
fn punctuation_never_starts_a_line() {
    let f = fonts();
    let font = f.get(Face::Sans, true).unwrap();
    // 第一行剛好放到「傷」，「。」放不下 → 「傷。」一起到第二行
    let boxes = [Rect { x0: 136, y0: 650, x1: 1005, y1: 683 }, Rect { x0: 173, y0: 692, x1: 620, y1: 725 }];
    let lay = typeset::layout(&font, "▼隔水加熱後開封時，內容物很燙，請小心避免燙傷。", &boxes, Align::Left).unwrap();
    let line2: String = lay.glyphs.iter().filter(|g| g.baseline > 690.0).map(|g| g.ch).collect();
    assert!(!line2.starts_with(['，', '。']), "第二行：{}", line2);
}
