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
    assert!(lay.px <= 36.0 / 0.95 + 0.01, "字高對齊原行高（實測墨跡比 0.95）：{}", lay.px);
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
    // 字距加寬有上限（0.15 字級）：譯文比原文短很多時不可把字距撐散（底部橫幅實例）
    assert!(lay.glyphs.windows(2).all(|w| w[1].x - w[0].x <= lay.px * 1.16), "字距不散：{:?}", lay.glyphs.iter().map(|g| g.x).collect::<Vec<_>>());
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

#[test]
fn long_spec_row_shrinks_to_one_line_instead_of_wrapping() {
    // 實例：規格最後一列譯文較長，一個字掉到第二行壓在圖上；
    // 應縮字級塞進同一行
    let f = fonts();
    let font = f.get(Face::Sans, false).unwrap();
    let boxes = [Rect { x0: 120, y0: 240, x1: 460, y1: 266 }, Rect { x0: 120, y0: 310, x1: 460, y1: 336 }];
    let lay = typeset::layout(&font, "產品尺寸(參考):直徑約5cm×高約22cm", &boxes, Align::Left).unwrap();
    assert_eq!(lay.lines_used, 1, "整行在一行內");
    assert!(lay.glyphs.iter().all(|g| g.baseline < 300.0), "不可掉到第二行");
}

#[test]
fn numbers_are_drawn_in_the_original_orange() {
    // 裁示：原本字是什麼色就應該是什麼色（白標籤＋橘數字，不要全白）
    let f = fonts();
    let font = f.get(Face::Sans, false).unwrap();
    let rect = Rect { x0: 0, y0: 0, x1: 500, y1: 40 };
    let lay = typeset::layout(&font, "內容量:300 ml", &[rect], Align::Left).unwrap();
    let mut layer = RgbaImage::new(500, 80);
    typeset::draw_colored(&mut layer, (&font, &font), &lay, [245, 245, 240], Some([245, 130, 20]));
    let orange = layer.pixels().filter(|p| p.0[3] > 128 && p.0[0] > 200 && p.0[1] > 90 && p.0[1] < 180).count();
    let white = layer.pixels().filter(|p| p.0[3] > 128 && p.0[0] > 200 && p.0[1] > 200).count();
    assert!(orange > 100, "數字橘色像素 {}", orange);
    assert!(white > 100, "標籤白色像素 {}", white);
}

fn measure_group(zh: &str, b: Rect, unchanged: bool) -> Group {
    Group { boxes: vec![b], zh: zh.into(), align: Align::Left, face: Face::Sans, light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: true,
        region: false, pieces: vec![], box_colors: vec![], keep: vec![], glyphs: vec![],
        unchanged, slant: None, run: None, second_color: None, ink_height: None, ink_center: None }
}

#[test]
fn measured_ink_height_drives_font_size_not_box_height() {
    // 量測制：原字墨跡高 60px、框被筆刷帶撐到 100px 高，
    // 新字墨跡高要量到約 60px（±5%），不可照框高變大壓色帶
    let mut img = RgbaImage::from_pixel(700, 180, Rgba([12, 40, 32, 255]));
    for i in 0..5 {
        stroke(&mut img, 60 + i * 90, 120 + i * 90, 60, 120);
    }
    // 筆畫改白字
    for p in img.pixels_mut() {
        if p.0[0] == 20 { *p = Rgba([245, 245, 240, 255]); }
    }
    let g = measure_group("防熊噴霧器", Rect { x0: 50, y0: 20, x1: 560, y1: 120 }, false);
    let layers = retext(&img, &[g], &fonts()).unwrap();
    let rows: Vec<u32> = (0..180).filter(|y| (0..700).any(|x| layers.text.get_pixel(x, *y).0[3] > 128)).collect();
    let ink = rows.last().unwrap() - rows.first().unwrap() + 1;
    assert!((57..=63).contains(&ink), "新字墨跡高 {}px，應約原字 60px", ink);
}

#[test]
fn unchanged_2026_pixels_survive_neighbour_erase() {
    // 2026 保留段：鄰段在紅筆刷帶上擦字擴張/修補，不可碰保留段像素
    let mut img = RgbaImage::from_pixel(600, 160, Rgba([170, 25, 25, 255]));
    // 黃色 2026 筆畫
    for i in 0..4 {
        for y in 50..90 { for x in (40 + i * 45)..(70 + i * 45) {
            img.put_pixel(x, y, Rgba([250, 210, 60, 255]));
        } }
    }
    // 白色鄰段字
    for i in 0..3 {
        for y in 50..90 { for x in (260 + i * 60)..(305 + i * 60) {
            img.put_pixel(x, y, Rgba([245, 245, 240, 255]));
        } }
    }
    let keep = measure_group("2026", Rect { x0: 35, y0: 45, x1: 225, y1: 95 }, true);
    let neighbour = measure_group("改良款式", Rect { x0: 240, y0: 45, x1: 460, y1: 95 }, false);
    let (_, background, _) = erase(&img, &[keep, neighbour]);
    for y in 45..95 { for x in 35..225 {
        assert_eq!(background.get_pixel(x, y), img.get_pixel(x, y), "2026 像素被動到 ({},{})", x, y);
    } }
}

#[test]
fn duplicate_unchanged_number_is_absorbed_and_erased() {
    // 規格圖實例：白標籤段譯文含整行、橘數字段判 unchanged。
    // 不吸收＝原數字還原＋新數字重畫雙層殘影
    let mut img = RgbaImage::from_pixel(600, 120, Rgba([10, 30, 25, 255]));
    for y in 40..80 {
        for x in 60..220 { img.put_pixel(x, y, Rgba([245, 245, 240, 255])); }
        for x in 240..320 { img.put_pixel(x, y, Rgba([245, 130, 20, 255])); }
    }
    let label = measure_group("罐身直徑:約50mm", Rect { x0: 55, y0: 35, x1: 230, y1: 85 }, false);
    let number = measure_group("50", Rect { x0: 235, y0: 35, x1: 325, y1: 85 }, true);
    let layers = retext(&img, &[label, number], &fonts()).unwrap();
    let orange_bg = layers.background.pixels().filter(|p| p.0[0] > 180 && p.0[1] > 80 && p.0[1] < 180 && p.0[2] < 90).count();
    assert_eq!(orange_bg, 0, "背景不可留原橘數字殘影");
}

#[test]
fn kept_2026_inside_neighbour_box_is_not_covered_or_drawn_over() {
    // 攜帶圖實例：鄰段框包住 2026、譯文「改良款」不含 2026。
    // 不可判 covered 放棄保護，也不可從框左緣畫字蓋掉它
    let mut img = RgbaImage::from_pixel(700, 160, Rgba([170, 25, 25, 255]));
    for i in 0..4 {
        for y in 50..95 { for x in (40 + i * 45)..(70 + i * 45) {
            img.put_pixel(x, y, Rgba([250, 210, 60, 255]));
        } }
    }
    for i in 0..3 {
        for y in 50..95 { for x in (260 + i * 60)..(305 + i * 60) {
            img.put_pixel(x, y, Rgba([245, 245, 240, 255]));
        } }
    }
    let keep = measure_group("2026", Rect { x0: 35, y0: 45, x1: 225, y1: 100 }, true);
    let neighbour = measure_group("改良款", Rect { x0: 30, y0: 45, x1: 460, y1: 100 }, false);
    let layers = retext(&img, &[keep, neighbour], &fonts()).unwrap();
    for y in 45..100 { for x in 35..225 {
        assert_eq!(layers.composite.get_pixel(x, y), img.get_pixel(x, y), "2026 被動到 ({},{})", x, y);
    } }
}

#[test]
fn fragmented_spec_row_with_wide_gap_is_absorbed_not_shrunk() {
    // 圖10重翻實例：整行譯文只框到標籤、橘數字段距離兩三個字寬。
    // 不吸收＝譯文塞進標籤小框縮成小字＋原數字被保護留殘影；
    // 整行一框（圖3）正常，碎段也要同樣乾淨、同字級
    let mut img = RgbaImage::from_pixel(700, 160, Rgba([10, 30, 25, 255]));
    for y in 55..95 {
        for x in 60..200 { img.put_pixel(x, y, Rgba([245, 245, 240, 255])); }
        for x in 300..380 { img.put_pixel(x, y, Rgba([245, 130, 20, 255])); }
    }
    let label = measure_group("罐身直徑:約50mm", Rect { x0: 55, y0: 50, x1: 205, y1: 100 }, false);
    let number = measure_group("50mm", Rect { x0: 295, y0: 48, x1: 385, y1: 102 }, true);
    let layers = retext(&img, &[label, number], &fonts()).unwrap();
    let orange_bg = layers.background.pixels().filter(|p| p.0[0] > 180 && p.0[1] > 80 && p.0[1] < 180 && p.0[2] < 90).count();
    assert_eq!(orange_bg, 0, "背景不可留原橘數字殘影");
    let rows: Vec<u32> = (0..160).filter(|y| (0..700).any(|x| layers.text.get_pixel(x, *y).0[3] > 128)).collect();
    let ink = rows.last().unwrap() - rows.first().unwrap() + 1;
    assert!(ink >= 34, "新字不可縮成小字（墨跡高 {}，原字約 40）", ink);
}

#[test]
fn same_row_fragment_boxes_collapse_to_union() {
    // 同一組多個同列碎框（標籤框＋數字框）：合成聯集，碎框之間的
    // 原字也要擦掉，排字照整行寬度不縮小
    let mut img = RgbaImage::from_pixel(700, 160, Rgba([10, 30, 25, 255]));
    for y in 55..95 {
        for x in 60..380 { img.put_pixel(x, y, Rgba([245, 245, 240, 255])); }
        for x in 300..380 { img.put_pixel(x, y, Rgba([245, 130, 20, 255])); }
    }
    let mut g = measure_group("罐身直徑:約50mm", Rect { x0: 55, y0: 50, x1: 205, y1: 100 }, false);
    g.boxes.push(Rect { x0: 295, y0: 48, x1: 385, y1: 102 });
    let refined = refine(&img, &[g.clone()]);
    assert_eq!(refined[0].boxes.len(), 1, "同列碎框合成一框：{:?}", refined[0].boxes);
    let layers = retext(&img, &[g], &fonts()).unwrap();
    let orange_bg = layers.background.pixels().filter(|p| p.0[0] > 180 && p.0[1] > 80 && p.0[1] < 180 && p.0[2] < 90).count();
    assert_eq!(orange_bg, 0, "碎框之間的原橘數字也要擦掉");
}

#[test]
fn weights_follow_measured_strokes_but_never_undo_claude_bold() {
    // 裁示 56：量得細→細體；量得粗→粗體；Claude 判粗體的不會被改成細體
    let g = |bold: bool| Group { boxes: vec![], zh: "字".into(), align: Align::Left, face: Face::Sans, light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold,
        region: false, pieces: vec![], box_colors: vec![], keep: vec![], glyphs: vec![], unchanged: false, slant: None, run: None,
        second_color: None, ink_height: None, ink_center: None };
    let out = with_weights(&[g(false), g(false), g(true)], &[false, true, false], &[true, false, true], &[true, false, false]);
    assert_eq!(out.iter().map(|g| (g.bold, g.light)).collect::<Vec<_>>(), vec![(false, true), (true, false), (true, false)]);
    assert!(out[0].number_bold, "細標籤＋粗數字：數字另用粗體");
}

#[test]
fn value_end_puts_the_number_against_the_kept_unit() {
    // 裁示 56：原圖單位「ml」保留在框右邊，譯文「容量:300」較短：標籤靠左，「300」貼到框右緣
    let f = fonts();
    let font = f.get(Face::Sans, false).unwrap();
    let rect = Rect { x0: 260, y0: 483, x1: 469, y1: 525 };
    let lay = typeset::layout(&font, "容量:300", &[rect], Align::ValueEnd).unwrap();
    let first = &lay.glyphs[0];
    assert!((first.x - 260.0).abs() < 1.0, "標籤從框左緣起：{}", first.x);
    let three = lay.glyphs.iter().find(|g| g.ch == '3').unwrap();
    let colon = lay.glyphs.iter().find(|g| g.ch == ':').unwrap();
    assert!(three.x - colon.x > lay.px, "空白在冒號與數字之間");
    let plain = typeset::layout(&font, "容量:300", &[rect], Align::Left).unwrap();
    assert!(three.x > plain.glyphs.iter().find(|g| g.ch == '3').unwrap().x + lay.px * 0.5, "數字往右推");
}

#[test]
fn keep_over_another_translated_segment_is_dropped() {
    // 審查 P19 r1 問題 1：同一行「サイズ約5cm」「2026年モデル」拆成兩段；前段把緊鄰的「2026」與空隙列為不可擦，
    // 但「2026」屬於後段（要擦掉重畫）：不可保護。不屬於任何段的（例：單位「ml」）照舊保護
    let g = |b: Rect, keep: Vec<Rect>| Group { boxes: vec![b], zh: "字".into(), align: Align::Left, face: Face::Sans, light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: false,
        region: false, pieces: vec![], box_colors: vec![], keep, glyphs: vec![], unchanged: false, slant: Some(0.0), run: None,
        second_color: None, ink_height: None, ink_center: None };
    let a = g(Rect { x0: 10, y0: 10, x1: 200, y1: 50 }, vec![Rect { x0: 205, y0: 10, x1: 280, y1: 50 }, Rect { x0: 10, y0: 60, x1: 40, y1: 90 }]);
    let b = g(Rect { x0: 230, y0: 10, x1: 500, y1: 50 }, vec![]);
    let img = RgbaImage::new(600, 120);
    let out = refine(&img, &[a, b]);
    assert_eq!(out[0].keep, vec![Rect { x0: 10, y0: 60, x1: 40, y1: 90 }]);
}

#[test]
fn keep_only_touching_another_box_stays() {
    // 圖 8 實例：「2026」的保護範圍下緣碰到下一行大標題的框，不算壓到
    let g = |b: Rect, keep: Vec<Rect>| Group { boxes: vec![b], zh: "字".into(), align: Align::Left, face: Face::Sans, light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: false,
        region: false, pieces: vec![], box_colors: vec![], keep, glyphs: vec![], unchanged: false, slant: Some(0.0), run: None,
        second_color: None, ink_height: None, ink_center: None };
    let k = Rect { x0: 20, y0: 10, x1: 120, y1: 50 };
    let small = g(Rect { x0: 130, y0: 10, x1: 300, y1: 50 }, vec![k]);
    let title = g(Rect { x0: 0, y0: 44, x1: 600, y1: 140 }, vec![]);
    let out = refine(&RgbaImage::new(700, 200), &[small, title]);
    assert_eq!(out[0].keep, vec![k]);
}

#[test]
fn dark_title_on_a_photo_is_not_painted_flat() {
    // 裁示 56：深色大字的整塊塗色只在框周圍是單色底時用；周圍是照片（熊毛、樹林）時塗了就是深色方塊
    let b = Rect { x0: 100, y0: 100, x1: 300, y1: 200 };
    let flat = RgbaImage::from_pixel(400, 300, image::Rgba([15, 20, 18, 255]));
    assert!(!inpaint::ring_is_textured(&flat, &b));
    let photo = RgbaImage::from_fn(400, 300, |x, y| {
        let v = ((x * 37 + y * 91) % 97) as u8 * 2;
        image::Rgba([v, v / 2 + 20, v / 3, 255])
    });
    assert!(inpaint::ring_is_textured(&photo, &b));
}

#[test]
fn narrow_word_behind_a_wide_gap_is_dropped_with_its_gap() {
    // 審查 P19 r2 問題 1：「サイズ約5cm　3個セット」拆兩段，前段保護「3」（字寬 22）與前面一個字高的空隙。
    // 合在一起算重疊到不了一半；只看字本身就被後段蓋住：字和貼著它的空隙一起丟
    let g = |b: Rect, keep: Vec<Rect>| Group { boxes: vec![b], zh: "字".into(), align: Align::Left, face: Face::Sans, light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: false,
        region: false, pieces: vec![], box_colors: vec![], keep, glyphs: vec![], unchanged: false, slant: Some(0.0), run: None,
        second_color: None, ink_height: None, ink_center: None };
    let word = Rect { x0: 240, y0: 10, x1: 262, y1: 50 };
    let gap = Rect { x0: 205, y0: 10, x1: 240, y1: 50 };
    let other = Rect { x0: 10, y0: 60, x1: 40, y1: 90 };
    let a = g(Rect { x0: 10, y0: 10, x1: 200, y1: 50 }, vec![word, gap, other]);
    let b = g(Rect { x0: 240, y0: 10, x1: 500, y1: 50 }, vec![]);
    let out = refine(&RgbaImage::new(600, 120), &[a, b]);
    assert_eq!(out[0].keep, vec![other]);
}

#[test]
fn dark_title_is_painted_column_by_column_with_its_own_background() {
    // 裁示 57 實例：B0HFJBNHFL 圖 2「安全な距離を確保」左段壓暗、右段透出樹林：整框塗一色，右段露出深色方塊
    let r = Rect { x0: 0, y0: 100, x1: 400, y1: 200 };
    let img = RgbaImage::from_fn(400, 300, |x, _| {
        if x < 200 { image::Rgba([3, 8, 6, 255]) } else { image::Rgba([16, 25, 11, 255]) }
    });
    let fills = flat_segments(&img, &r);
    assert_eq!(fills.first().map(|f| f.1), Some([3, 8, 6]));
    assert_eq!(fills.last().map(|f| f.1), Some([16, 25, 11]));
    assert_eq!(fills.iter().map(|f| f.0.width()).sum::<i32>(), 400, "每欄都塗");
    // 右段上下是照片紋理：那幾欄不塗，交給一般修補
    let photo = RgbaImage::from_fn(400, 300, |x, y| {
        if x < 200 { image::Rgba([3, 8, 6, 255]) } else { let v = ((x * 37 + y * 91) % 97) as u8 * 2; image::Rgba([v, v / 2, v / 3, 255]) }
    });
    let fills = flat_segments(&photo, &r);
    assert!(fills.iter().all(|f| f.0.x1 <= 250), "{:?}", fills.last());
    assert!(fills.iter().any(|f| f.0.x0 == 0));
}

#[test]
fn grain_is_not_borrowed_from_next_to_a_line() {
    // 裁示 57 實例：B0HFJBNHFL 圖 12 第二行擦字處往下借到橘色分隔線旁的細節，留下一條條淡紋
    let mut img = RgbaImage::from_pixel(100, 120, image::Rgba([20, 20, 20, 255]));
    for x in 0..100 {
        img.put_pixel(x, 60, image::Rgba([60, 60, 60, 255]));
    }
    let mut mask = image::GrayImage::new(100, 120);
    for y in 10..30 {
        for x in 20..80 {
            mask.put_pixel(x, y, image::Luma([255]));
        }
    }
    let out = inpaint::inpaint(&img, &mask, &[Rect { x0: 20, y0: 0, x1: 80, y1: 40 }]);
    for y in 10..30 {
        for x in 20..80 {
            let v = out.get_pixel(x, y).0[0];
            assert!((18..=22).contains(&v), "({x},{y}) = {v}");
        }
    }
}

fn lines_of(lay: &typeset::Layout) -> Vec<String> {
    let mut rows: Vec<(f32, String)> = Vec::new();
    for g in &lay.glyphs {
        match rows.iter_mut().find(|(b, _)| (*b - g.baseline).abs() < 1.0) {
            Some((_, s)) => s.push(g.ch),
            None => rows.push((g.baseline, g.ch.to_string())),
        }
    }
    rows.into_iter().map(|(_, s)| s).collect()
}

#[test]
fn two_line_step_keeps_its_size_instead_of_cramming_one_line() {
    // 裁示 58 實例：B0HFJBNHFL 圖 4 步驟 1，原文兩行；舊版縮到 0.77 塞成一行小字
    let f = fonts();
    let font = f.get(Face::Sans, true).unwrap();
    let boxes = [Rect { x0: 568, y0: 627, x1: 895, y1: 678 }, Rect { x0: 567, y0: 703, x1: 778, y1: 755 }];
    let lay = typeset::layout(&font, "將安全扣環拔除。", &boxes, Align::Left).unwrap();
    assert_eq!(lines_of(&lay), vec!["將安全扣環", "拔除。"], "照原字級換行，末行不只剩一個字");
}

#[test]
fn last_line_never_holds_a_single_character() {
    // 裁示 58 實例：B0HFJBNHFL 圖 12 步驟 2「按下按鈕噴／射。」
    let f = fonts();
    let font = f.get(Face::Sans, true).unwrap();
    let boxes = [
        Rect { x0: 505, y0: 630, x1: 709, y1: 665 },
        Rect { x0: 505, y0: 684, x1: 749, y1: 720 },
        Rect { x0: 505, y0: 736, x1: 697, y1: 772 },
    ];
    let lay = typeset::layout(&font, "瞄準目標，按下按鈕噴射。", &boxes, Align::Left).unwrap();
    assert_eq!(lines_of(&lay), vec!["瞄準目標，", "按下按鈕", "噴射。"]);
}

#[test]
fn widow_moves_down_even_when_the_original_last_line_is_short() {
    // 裁示 58 實例：B0HFJBNHFL 圖 9「做好準備，就是守護家人的力／量。」原文末行只有「なる。」
    let f = fonts();
    let font = f.get(Face::Sans, true).unwrap();
    let boxes = [Rect { x0: 0, y0: 0, x1: 320, y1: 24 }, Rect { x0: 0, y0: 34, x1: 60, y1: 58 }];
    let lay = typeset::layout(&font, "做好準備，就是守護家人的力量。", &boxes, Align::Left).unwrap();
    let lines = lines_of(&lay);
    assert!(lines.last().is_some_and(|l| l.chars().count() >= 3), "{lines:?}");
}

#[test]
fn numbers_clearly_thicker_than_labels_are_bold() {
    // 裁示 58 實例：B0HFJBNHFL 圖 3「有效成分：カプサイシン 2%」標籤 0.071、數字 0.125（差粗體門檻一點）
    assert!(super::numbers_bold(Some(0.071), Some(0.125)));
    assert!(!super::numbers_bold(Some(0.08), Some(0.12)), "1.5 倍不算（圖 9「219」原圖不粗）");
    assert!(super::numbers_bold(None, Some(0.17)));
    assert!(!super::numbers_bold(Some(0.07), None));
}

#[test]
fn tiny_fragment_box_is_not_a_second_line() {
    // 裁示 58 實例：B0G2HHNF2D 圖 5「象牙白」第二框只是「ー」尾巴的碎塊
    let f = fonts();
    let font = f.get(Face::Sans, true).unwrap();
    let boxes = [Rect { x0: 827, y0: 436, x1: 990, y1: 496 }, Rect { x0: 884, y0: 502, x1: 923, y1: 515 }];
    let lay = typeset::layout(&font, "象牙白", &boxes, Align::Left).unwrap();
    assert_eq!(lines_of(&lay), vec!["象牙白"]);
}

#[test]
fn overlapping_photo_regions_are_repaired_once() {
    // 裁示 60 實例：B0HFJBNHFL 圖 13「緊急時の／対策を／サポート」三個範圍互相重疊，併成一個
    let rects = [
        Rect { x0: 985, y0: 430, x1: 1409, y1: 639 },
        Rect { x0: 962, y0: 529, x1: 1388, y1: 751 },
        Rect { x0: 970, y0: 611, x1: 1453, y1: 843 },
        Rect { x0: 603, y0: 0, x1: 1442, y1: 232 },
    ];
    let merged = rects.into_iter().fold(Vec::new(), merge_overlapping);
    assert_eq!(merged.len(), 2);
    assert!(merged.contains(&Rect { x0: 962, y0: 430, x1: 1453, y1: 843 }), "{merged:?}");
}

#[test]
fn decorations_outside_the_text_box_survive_the_ai_repair() {
    // 裁示 60 實例：圖 10 標題下的山形、圖 12 盾牌在字框外、被擦字外擴蓋到；舊修補原樣放回，AI 修補要照舊保留。
    // 字框內舊修補放回的（熊毛、筆刷邊）不保留；靠框邊慢慢過渡（P23 r3：圖 7 熊毛直線）
    let original = RgbaImage::from_pixel(100, 100, Rgba([200, 150, 0, 255]));
    let mask = GrayImage::from_pixel(100, 100, Luma([255]));
    let old = original.clone();
    let repaired = RgbaImage::from_pixel(100, 100, Rgba([10, 20, 10, 255]));
    let text_box = (Rect { x0: 0, y0: 0, x1: 100, y1: 50 }, 40);
    let out = keep_decorations(&repaired, &old, &original, &mask, &[text_box], &[]);
    assert_eq!(out.get_pixel(50, 80).0, [200, 150, 0, 255], "字框外：保留原圖裝飾");
    assert_eq!(out.get_pixel(50, 25).0, [10, 20, 10, 255], "字框內深處：全用 AI 修補");
    let edge = out.get_pixel(50, 45).0[0];
    assert!(10 < edge && edge < 200, "離框邊 4px（過渡 8px）：原圖與 AI 各半，{edge}");
    assert!(out.get_pixel(50, 48).0[0] > out.get_pixel(50, 43).0[0], "越靠框邊越接近原圖");
}

#[test]
fn dark_decorations_far_from_the_text_box_survive_the_ai_repair() {
    // P24（P23 審查觀察）：比 AI 結果暗 24 以上的只在框裡或框邊一個過渡寬度內當字的陰影；
    // 更遠的深色裝飾（深色圖示）要放回原圖
    let original = RgbaImage::from_pixel(100, 100, Rgba([5, 5, 5, 255]));
    let mask = GrayImage::from_pixel(100, 100, Luma([255]));
    let old = original.clone();
    let repaired = RgbaImage::from_pixel(100, 100, Rgba([120, 120, 120, 255]));
    let text_box = (Rect { x0: 0, y0: 0, x1: 100, y1: 50 }, 40);
    let out = keep_decorations(&repaired, &old, &original, &mask, &[text_box], &[]);
    assert_eq!(out.get_pixel(50, 54).0, [120, 120, 120, 255], "框外 5px（過渡 8px 內）：當陰影，用 AI 修補");
    assert_eq!(out.get_pixel(50, 80).0, [5, 5, 5, 255], "框外 31px：深色裝飾，放回原圖");
}

fn glyph_row(h: i32) -> Vec<mixed::GlyphBox> {
    [300, 400, 500]
        .iter()
        .map(|&x0| mixed::GlyphBox { t: "字".into(), rect: Rect { x0, y0: 0, x1: x0 + h, y1: h } })
        .collect()
}

#[test]
fn big_title_box_is_trimmed_back_to_its_glyphs() {
    // P26：標題框收進了左邊的「＼」（超出頭字 150 > 半個字高）→ 切掉、設為不可擦；右邊只超出 20 不動
    let glyphs = glyph_row(100);
    let got = trim_to_glyphs(Rect { x0: 150, y0: 0, x1: 620, y1: 100 }, &glyphs);
    assert_eq!(got, (Rect { x0: 288, y0: 0, x1: 620, y1: 100 }, vec![Rect { x0: 150, y0: 0, x1: 288, y1: 100 }]));
}

#[test]
fn small_text_box_is_not_trimmed() {
    // 小字行尾可能是 OCR 漏認的字，不切
    let glyphs = glyph_row(40);
    let b = Rect { x0: 150, y0: 0, x1: 600, y1: 40 };
    assert_eq!(trim_to_glyphs(b, &glyphs), (b, Vec::new()));
}

#[test]
fn box_without_glyphs_is_not_trimmed() {
    let b = Rect { x0: 150, y0: 0, x1: 600, y1: 100 };
    assert_eq!(trim_to_glyphs(b, &[]), (b, Vec::new()));
}

#[test]
fn off_plate_line_tells_plate_mixes_from_the_outside_white() {
    // 橘底牌、米色字：字邊混色在線上；底牌外的白底不在線上
    let (orange, cream) = ([228, 72, 20], [245, 235, 190]);
    assert!(off_plate_line([236, 150, 100], orange, cream) < ON_PLATE_NEAR);
    assert!(off_plate_line([253, 252, 250], orange, cream) > ON_PLATE_NEAR);
}

#[test]
fn clamp_to_tone_replaces_ghosts_and_keeps_grain_and_bridges() {
    // P27：B084DRZ4JQ 圖 5、6 金色帶。字影（暗 6）換成底色；紙紋（亮 4）留著；
    // 接線補回的筆刷不蓋掉；原圖不在底牌上的（白底）不換
    let (tone, text) = ([216, 187, 129], [255, 255, 250]);
    let px = |c: [u8; 3]| image::Rgba([c[0], c[1], c[2], 255]);
    let mut original = RgbaImage::from_pixel(4, 1, px(tone));
    original.put_pixel(3, 0, px([60, 120, 200]));
    let mut background = RgbaImage::from_pixel(4, 1, px([210, 181, 123]));
    background.put_pixel(1, 0, px([220, 191, 133]));
    background.put_pixel(2, 0, px([240, 225, 190]));
    background.put_pixel(3, 0, px([60, 120, 200]));
    let mask = image::GrayImage::from_pixel(4, 1, image::Luma([255]));
    let mut bridged = image::GrayImage::new(4, 1);
    bridged.put_pixel(2, 0, image::Luma([255]));
    let r = Rect { x0: 0, y0: 0, x1: 4, y1: 1 };
    clamp_to_tone(&mut background, &original, &mask, &bridged, &[(r, tone, text)]);
    assert_eq!(background.get_pixel(0, 0).0[..3], tone, "字影換成底色");
    assert_eq!(background.get_pixel(1, 0).0[..3], [220, 191, 133], "紙紋留著");
    assert_eq!(background.get_pixel(2, 0).0[..3], [240, 225, 190], "接線補回的筆刷留著");
    assert_eq!(background.get_pixel(3, 0).0[..3], [60, 120, 200], "不在底牌上的不換");
}

#[test]
fn shadow_columns_take_each_column_tone_from_unerased_ground() {
    // 金色帶左右有深淺：每欄用這欄沒擦到、接近底色的像素；擦掉的與白色筆刷不算
    let bg = [216, 187, 129];
    let px = |c: [u8; 3]| image::Rgba([c[0], c[1], c[2], 255]);
    let original = RgbaImage::from_fn(16, 10, |x, y| {
        if y == 0 { px([255, 250, 230]) } else if x < 8 { px([212, 183, 125]) } else { px([220, 191, 133]) }
    });
    let mut mask = image::GrayImage::new(16, 10);
    for x in 0..16 {
        mask.put_pixel(x, 5, image::Luma([255]));
    }
    let got = shadow_columns(&original, &mask, &Rect { x0: 0, y0: 0, x1: 16, y1: 10 }, bg);
    assert_eq!(got.iter().map(|(_, c)| *c).collect::<Vec<_>>(), vec![[212, 183, 125], [220, 191, 133]]);
}

#[test]
fn bridged_brush_pixels_are_reported() {
    // P27：接線補回的位置要回報給之後的塗底色，不然筆刷線又被塗掉
    let bg = image::Rgba([216, 187, 129, 255]);
    let brush = image::Rgba([238, 216, 169, 255]);
    let mut img = RgbaImage::from_pixel(120, 40, bg);
    let mut mask = image::GrayImage::new(120, 40);
    for x in 0..120 {
        for y in 20..24 {
            img.put_pixel(x, y, brush);
            let v = if (40..80).contains(&x) { 255 } else { inpaint::PROTECTED };
            mask.put_pixel(x, y, image::Luma([v]));
        }
    }
    let (out, bridged) = inpaint::inpaint_with_bridges(&img, &mask, &[Rect { x0: 30, y0: 0, x1: 90, y1: 40 }], &[]);
    assert_eq!(bridged.get_pixel(60, 21).0[0], 255);
    assert_eq!(*out.get_pixel(60, 21), brush);
    assert_eq!(bridged.get_pixel(10, 21).0[0], 0, "保護段本身不算接線");
}


#[test]
fn a_group_with_a_carried_unit_is_not_trimmed() {
    // P26 質詢 4：數字後面接單位（「300ml」）的組不切，切了單位接不上
    let b = Rect { x0: 150, y0: 0, x1: 620, y1: 100 };
    let g = Group { glyphs: glyph_row(100), ..measure_group("300ml", b, false) };
    let trimmed = trimmed_group(&g, vec![b]);
    assert_eq!(trimmed.boxes, vec![Rect { x0: 288, y0: 0, x1: 620, y1: 100 }]);
    assert_eq!(trimmed.keep, vec![Rect { x0: 150, y0: 0, x1: 288, y1: 100 }]);
    let carried = Group { carry: Some(Rect { x0: 620, y0: 0, x1: 700, y1: 100 }), ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, ..g };
    let kept = trimmed_group(&carried, vec![b]);
    assert_eq!(kept.boxes, vec![b]);
    assert!(kept.keep.is_empty());
}

/// 整張是照片雜訊，(112,113)-(248,147) 是只比字框大一點的橘色底牌（小字上下的取樣條會跨到照片上）
fn photo_with_a_plate() -> RgbaImage {
    RgbaImage::from_fn(400, 260, |x, y| {
        if (112..248).contains(&x) && (113..147).contains(&y) {
            image::Rgba([228, 72, 20, 255])
        } else {
            let v = ((x * 37 + y * 91) % 13 * 15) as u8;
            image::Rgba([v, v, v, 255])
        }
    })
}

#[test]
fn small_text_on_a_plate_is_not_sent_to_photo_repair() {
    // P26 質詢 4：照片上的小字交給 AI，但底牌上的小字不交（標籤形狀會被補掉）
    let img = photo_with_a_plate();
    let on_plate = measure_group("字", Rect { x0: 120, y0: 120, x1: 240, y1: 140 }, false);
    assert!(photo_boxes(&img, &[on_plate]).is_empty());
    let on_photo = measure_group("字", Rect { x0: 120, y0: 200, x1: 240, y1: 220 }, false);
    assert!(!photo_boxes(&img, &[on_photo]).is_empty());
}

/// 裁示 66：換行只在詞與詞之間（B084DRZ4JQ 圖 5「想輕鬆吃點東／西的時候」→「想輕鬆吃點／東西的時候」）
#[test]
fn line_breaks_keep_words_whole() {
    let f = fonts();
    let font = f.get(Face::Sans, true).unwrap();
    let boxes = [Rect { x0: 833, y0: 549, x1: 1221, y1: 605 }, Rect { x0: 944, y0: 629, x1: 1356, y1: 686 }];
    let lay = typeset::layout_measured(&font, "想輕鬆吃點東西的時候", &boxes, Align::Left, f32::INFINITY, Some(56.0), None).unwrap();
    let first: String = lay.glyphs.iter().filter(|g| g.baseline < 620.0).map(|g| g.ch).collect();
    assert_eq!(first, "想輕鬆吃點");
}

/// 裁示 66：收尾括號不放行首、短括號內容不拆（B0DGLNL2H1 圖 8「【雕刻內容／】後確定訂單」）
#[test]
fn bracketed_words_and_closing_brackets_stay_together() {
    let f = fonts();
    let font = f.get(Face::Sans, true).unwrap();
    let boxes = [Rect { x0: 50, y0: 640, x1: 410, y1: 680 }, Rect { x0: 50, y0: 680, x1: 410, y1: 720 }];
    let lay = typeset::layout_measured(&font, "在禮品訊息欄中輸入【雕刻內容】後確定訂單。", &boxes, Align::Left, f32::INFINITY, Some(30.0), None).unwrap();
    let second: String = lay.glyphs.iter().filter(|g| g.baseline > 690.0).map(|g| g.ch).collect();
    assert!(!second.starts_with('】') && !second.starts_with('。'), "第二行：{second}");
    let all: String = lay.glyphs.iter().map(|g| g.ch).collect();
    let first: String = lay.glyphs.iter().filter(|g| g.baseline <= 690.0).map(|g| g.ch).collect();
    assert!(first.contains("【雕刻內容】") || second.contains("【雕刻內容】"), "{all}：第一行 {first}");
}

/// P7h 圖 5「長期保存…」：多行段落不吸收別欄的碎段（左邊「鋁箔包裝，」的「，」），框不伸過去、三行照排
#[test]
fn multi_line_paragraph_does_not_absorb_far_fragment() {
    let para = Group {
        boxes: vec![Rect { x0: 566, y0: 1312, x1: 959, y1: 1331 }, Rect { x0: 566, y0: 1346, x1: 960, y1: 1366 }, Rect { x0: 565, y0: 1380, x1: 938, y1: 1400 }],
        ..measure_group("長期保存的重點在於包裝的材質。透明的PP（聚丙烯）容易劣化，因此無法長期保存。", Rect { x0: 0, y0: 0, x1: 1, y1: 1 }, false)
    };
    let comma = measure_group("，", Rect { x0: 273, y0: 1380, x1: 296, y1: 1403 }, false);
    let out = absorb_duplicate_segments(&[para.clone(), comma]);
    assert_eq!(out[0].boxes, para.boxes, "段落的三個框不變");
    assert!(!out[1].unchanged, "「，」照舊自己排");
}
