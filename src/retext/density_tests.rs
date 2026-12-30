use super::*;
use crate::retext::{Face, Fonts, FONT_DIR};
use std::path::Path;

fn rect(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    Rect { x0, y0, x1, y1 }
}

#[test]
fn ja_em_counts_half_width_as_half() {
    assert_eq!(ja_em("こんなに減少してます"), 10.0);
    assert_eq!(ja_em("20秒で取り付け完了！"), 10.0, "「20」算 1 個全形字寬");
    assert_eq!(ja_em("ｱｲ ウ"), 2.0, "半形片假名 0.5、空白不算");
}

/// P7 第 1 件圖 5：112×55 的框排兩行「こんなに／減少してます」，原字級約 20px，不是框高推算的 58px
#[test]
fn two_line_handwriting_box_gives_line_sized_px() {
    let px = original_px(&[rect(308, 945, 420, 1000)], 10.0).unwrap();
    assert!((17.0..=22.0).contains(&px), "{px}");
    assert_eq!(rows(&rect(308, 945, 420, 1000), px), 2);
}

/// 一行就排得下原文的框：推回的字級就是框高，不會變小（正常的框不受影響）
#[test]
fn single_line_box_keeps_box_height() {
    let px = original_px(&[rect(0, 0, 400, 40)], 6.0).unwrap();
    assert!(px >= 39.0, "{px}");
}

/// 圖 13 步驟說明：73×20 的小框裝 18 個字（兩行小字），字級約 8px
#[test]
fn tiny_caption_box_gives_small_px() {
    let px = original_px(&[rect(44, 99, 117, 119)], 18.0).unwrap();
    assert!((7.0..=9.0).contains(&px), "{px}");
}

#[test]
fn hopeless_box_returns_none() {
    assert!(original_px(&[rect(0, 0, 20, 8)], 40.0).is_none());
    assert!(original_px(&[], 3.0).is_none());
}

#[test]
fn split_makes_equal_rows_covering_the_box() {
    let rows = split(&[rect(0, 0, 100, 60)], 20.0);
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].y0, rows[0].y1, rows[1].y0, rows[1].y1), (0, 30, 30, 60));
}

/// 端到端：圖 5「減少這麼多」排得進，字級不超過推回的原字級，一行就排得下時上下置中在整個框
#[test]
fn short_translation_fits_and_is_centered() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let font = fonts.get(Face::Sans, false).unwrap();
    let b = rect(308, 945, 420, 1000);
    let l = layout(&font, "減少這麼多", &[b], Align::Center, f32::INFINITY, 10.0, Fit::default()).expect("要排得下");
    assert!(l.px <= original_px(&[b], 10.0).unwrap());
    assert_eq!(l.lines_used, 1);
    let mid = (b.y0 + b.y1) as f32 / 2.0;
    assert!((l.glyphs[0].baseline - l.px * 0.38 - mid).abs() < 2.0, "基線要對齊整個框的中心");
    assert!(l.glyphs.iter().all(|g| g.x >= b.x0 as f32 && g.x < b.x1 as f32));
}

/// 端到端：圖 14 大標題「電量顯示，一目瞭然」260×112 排成兩行
#[test]
fn two_line_heading_wraps() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let font = fonts.get(Face::Sans, true).unwrap();
    let l = layout(&font, "電量顯示，一目瞭然", &[rect(640, 364, 900, 476)], Align::Left, f32::INFINITY, ja_em("電量表示で、一目瞭然"), Fit::default()).expect("要排得下");
    assert_eq!(l.lines_used, 2);
    assert!(l.px > 30.0, "{}", l.px);
}

/// 格子上畫幾個「字」（實心小方塊）與線
fn grid_with(w: usize, h: usize, rects: &[(usize, usize, usize, usize)]) -> Vec<bool> {
    let mut on = vec![false; w * h];
    for &(x0, y0, x1, y1) in rects {
        (y0..y1).for_each(|y| (x0..x1).for_each(|x| on[y * w + x] = true));
    }
    on
}

/// 圖 5：碰到箭頭桿的字照擦，箭頭桿不擦
#[test]
fn glyph_touching_arrow_shaft_is_text_but_shaft_is_not() {
    let (w, h) = (80, 60);
    // 兩行字 12×12（字級 14）：第一行三個字（不碰桿），第二行最後一個字貼著 x=50 的箭頭桿（高 60）
    let on = grid_with(w, h, &[(5, 4, 17, 16), (20, 4, 32, 16), (37, 4, 48, 16), (5, 20, 17, 32), (20, 20, 32, 32), (38, 20, 50, 32), (50, 0, 53, 60)]);
    let keep = text_pixels(&on, w, h, 14.0);
    assert!(keep[25 * w + 10] && keep[25 * w + 44], "字要擦");
    assert!(!keep[5 * w + 51] && !keep[55 * w + 51], "箭頭桿在字範圍外的部分不擦");
}

/// 圖 4：字下方的長橫線（大括號）不擦
#[test]
fn long_thin_line_below_text_is_kept() {
    let (w, h) = (100, 60);
    let on = grid_with(w, h, &[(10, 5, 22, 17), (26, 5, 38, 17), (42, 5, 54, 17), (5, 40, 95, 42)]);
    let keep = text_pixels(&on, w, h, 14.0);
    assert!(keep[10 * w + 15], "字要擦");
    assert!((5..95).all(|x| !keep[41 * w + x]), "下方的線不擦");
}

/// 細細的一筆長斜線（大括號的弧）不算字
#[test]
fn single_long_stroke_is_not_a_glyph() {
    let (w, h) = (60, 40);
    let mut on = grid_with(w, h, &[(2, 2, 14, 14), (18, 2, 30, 14)]);
    // 斜線：從 (5,38) 往右上到 (34,21)，粗 2px
    for i in 0..30 {
        let (x, y) = (5 + i, 38 - i * 18 / 30);
        on[y * w + x] = true;
        on[(y - 1) * w + x] = true;
    }
    let keep = text_pixels(&on, w, h, 14.0);
    assert!(keep[8 * w + 8], "字要擦");
    assert!(!keep[38 * w + 5] && !keep[(38 - 15 * 18 / 30) * w + 20], "斜線不擦");
}

fn plain(zh: &str, b: Rect, em: f32) -> crate::retext::Group {
    crate::retext::Group {
        boxes: vec![b],
        zh: zh.to_owned(),
        align: Align::Center,
        face: Face::Sans,
        light: false, number_bold: false, carry: None, ja_em: Some(em), text_px: None, plate: Vec::new(),
            outline: None,
            lower: None,
        bold: false, region: false, pieces: Vec::new(), box_colors: Vec::new(), keep: Vec::new(), glyphs: Vec::new(),
        unchanged: false, slant: None, run: None, second_color: None, ink_height: None, ink_center: None,
    }
}

/// 只有一般單框、不是合成一行的多行擠一框段才可能改排法；推回字級太小（原圖太小）、一行一框都不改
#[test]
fn candidate_only_for_plain_dense_boxes() {
    let g = plain("減少這麼多", rect(308, 945, 420, 1000), 10.0);
    assert!(candidate(&g).is_some());
    assert!(candidate(&crate::retext::Group { run: Some(1), ..g.clone() }).is_none(), "合成一行的段不改");
    assert!(candidate(&plain("放入凝固劑後再如廁", rect(201, 92, 262, 113), 15.0)).is_none(), "推回字級不到 13px 不改");
    assert!(candidate(&plain("減少", rect(0, 0, 60, 30), 2.0)).is_none(), "一行一框的段照舊");
}

/// P7f r1 審查問題 1：兩個分開、各自擠兩行的框不改排法，第二輪照舊，框數不變（不會丟掉第 2 個框、留下原日文）
#[test]
fn separate_boxes_are_not_candidates_and_keep_all_boxes() {
    let mut g = plain("兩個框各兩行的譯文", rect(10, 10, 120, 70), 20.0);
    g.boxes.push(rect(10, 110, 120, 170));
    assert!(candidate(&g).is_none());
    let img = image::RgbaImage::from_pixel(200, 200, image::Rgba([255, 255, 255, 255]));
    let out = second_pass(&img, &g);
    assert_eq!(out.boxes, g.boxes, "框數與位置不變");
    assert!(out.text_px.is_none(), "不改用嚴格擦字");
}

/// 上下重疊的兩個框（斜體兩行，OCR 框互相疊到）併成一個，照樣可以改排法
#[test]
fn overlapping_boxes_merge_into_one_candidate() {
    let mut g = plain("自然災害總是突然來襲…", rect(71, 168, 286, 243), 13.0);
    g.boxes.push(rect(76, 197, 359, 274));
    assert!(candidate(&g).is_some());
}

/// P7h 圖 5「差這麼多」：箭頭直桿被格線切成一段段（每段跟字差不多高），不能撐大字的範圍、不擦
#[test]
fn arrow_shaft_pieces_do_not_widen_text_area() {
    let (w, h) = (90, 40);
    let mut rects = vec![(5, 4, 17, 16), (20, 4, 32, 16), (35, 4, 47, 16)];
    rects.extend([(70, 0, 73, 12), (70, 14, 73, 26), (70, 28, 73, 40)]);
    let on = grid_with(w, h, &rects);
    let keep = text_pixels(&on, w, h, 14.0);
    assert!(keep[10 * w + 10] && keep[10 * w + 40], "字要擦");
    assert!((0..h).all(|y| !keep[y * w + 71]), "箭頭桿不擦");
}

/// P7h 圖 5「差這麼多」：粉紅手寫字貼著的棕色斜線（飽和度低）不算字
#[test]
fn dull_line_touching_vivid_text_is_not_text() {
    let (pink, brown, white) = ([214u8, 117, 136], [140u8, 115, 95], [255u8, 255, 255]);
    let mut img = RgbaImage::from_pixel(60, 30, image::Rgba([255, 255, 255, 255]));
    let mut put = |x0: u32, y0: u32, x1: u32, y1: u32, c: [u8; 3]| {
        (y0..y1).for_each(|y| (x0..x1).for_each(|x| img.put_pixel(x, y, image::Rgba([c[0], c[1], c[2], 255]))));
    };
    put(4, 8, 16, 20, pink);
    put(20, 8, 32, 20, pink);
    put(32, 2, 34, 28, brown);
    let strokes: Vec<(i32, i32, f32)> =
        (0..30).flat_map(|y| (0..60).map(move |x| (x, y))).filter(|&(x, y)| img.get_pixel(x as u32, y as u32).0[..3] != white).map(|(x, y)| (x, y, 1.0)).collect();
    let kept = glyph_like(&img, &strokes, pink, white, 14.0);
    assert!(kept.iter().any(|p| (p.0, p.1) == (10, 14)), "字要擦");
    assert!(kept.iter().all(|p| p.0 < 32), "斜線不擦");
}

/// P7h：Claude 標成整塊區域、兩行字擠在一個框的段，第一輪就推回原字級；不是整塊區域的照舊
#[test]
fn region_group_gets_original_px_before_first_pass() {
    let mut img = RgbaImage::from_pixel(200, 120, image::Rgba([255, 255, 255, 255]));
    // 兩行字上下緊貼（手寫字行距窄，切不成兩列）
    for (y0, n) in [(20u32, 5u32), (44, 4)] {
        for k in 0..n {
            (y0..y0 + 24).for_each(|y| (20 + k * 30..20 + k * 30 + 22).for_each(|x| img.put_pixel(x, y, image::Rgba([200, 40, 90, 255]))));
        }
    }
    let base = plain("差這麼多", rect(15, 15, 175, 72), 9.0);
    let region = crate::retext::Group { region: true, ..base.clone() };
    let out = crate::retext::files::prepared(&img, &[region, base]);
    assert!(out[0].text_px.is_some(), "整塊區域的段要推回原字級");
    assert!(out[1].text_px.is_none(), "一般段第一輪不改");
}

/// 深底上的白框，右下角是圓角（越往下右緣越往左縮）；框裡兩排黑字
fn rounded_plate() -> (RgbaImage, image::GrayImage, Rect) {
    let (w, h) = (300u32, 200u32);
    let mut img = RgbaImage::from_pixel(w, h, image::Rgba([50, 60, 60, 255]));
    let mut strokes = image::GrayImage::new(w, h);
    for y in 20..180u32 {
        let right = if y < 120 { 280 } else { 280 - (y - 120) * 2 };
        (20..right).for_each(|x| img.put_pixel(x, y, image::Rgba([255, 255, 255, 255])));
    }
    for (x0, y0) in [(40u32, 40u32), (80, 40), (120, 40), (40, 100), (80, 100)] {
        for y in y0..y0 + 30 {
            for x in x0..x0 + 30 {
                img.put_pixel(x, y, image::Rgba([20, 20, 20, 255]));
                strokes.put_pixel(x, y, image::Luma([255]));
            }
        }
    }
    (img, strokes, rect(30, 30, 270, 170))
}

/// P7i img140：量得到白框的圓角；字的筆畫不會讓那一條被當成框外
#[test]
fn plate_shape_follows_rounded_corner() {
    let (img, strokes, b) = rounded_plate();
    let plate = plate_shape(&img, &b, &strokes);
    let at = |y: i32| plate.iter().find(|s| s.y0 <= y && y < s.y1).copied().unwrap();
    assert_eq!((at(50).x0, at(50).x1), (b.x0, b.x1), "穿過字的那條仍是整框寬");
    assert!(at(160).x1 <= 200, "圓角那條右緣內縮：{:?}", at(160));
    let square = RgbaImage::from_pixel(300, 200, image::Rgba([255, 255, 255, 255]));
    assert!(plate_shape(&square, &b, &image::GrayImage::new(300, 200)).is_empty(), "方形底不限");
}

/// P7i img140：有圓角時行數不變，最後一行縮到圓角內；數字範圍不拆
#[test]
fn layout_keeps_last_line_inside_rounded_plate() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let font = fonts.get(Face::Sans, false).unwrap();
    let (img, strokes, b) = rounded_plate();
    let plate = plate_shape(&img, &b, &strokes);
    let text = "防霉・防水加工、耐水壓300mm～400mm";
    let free = layout(&font, text, &[b], Align::Center, f32::INFINITY, 19.0, Fit { text_px: Some(30.0), plate: &[] }).expect("要排得下");
    let clipped = layout(&font, text, &[b], Align::Center, f32::INFINITY, 19.0, Fit { text_px: Some(30.0), plate: &plate }).expect("要排得下");
    assert!(clipped.lines_used <= free.lines_used, "不多分一行");
    let first = clipped.glyphs.iter().map(|g| g.baseline).fold(f32::MAX, f32::min);
    let last_line = clipped.glyphs.iter().map(|g| g.baseline).fold(f32::MIN, f32::max);
    let centre = (first + last_line) / 2.0 - clipped.px * 0.38;
    assert!((centre - (b.y0 + b.y1) as f32 / 2.0).abs() < clipped.px * 0.6, "上下置中：{centre}");
    let last = clipped.glyphs.iter().map(|g| g.baseline).fold(f32::MIN, f32::max);
    // 最後一行的行框（跟 layout 一樣：整框等分成用到的行數），裁到底牌內的右緣
    let row = even_rows(&b, clipped.lines_used as i32)[clipped.lines_used - 1];
    let row_right = clip_rows(&[row], &plate)[0].x1;
    let adv = |c: char| { use ab_glyph::{Font, ScaleFont}; font.as_scaled(clipped.px).h_advance(font.glyph_id(c)) };
    let ends = clipped.glyphs.iter().filter(|g| g.baseline == last).map(|g| g.x + adv(g.ch)).fold(0.0, f32::max);
    assert!(ends <= row_right as f32 + 1.0, "最後一行在圓角內：{ends} > {row_right}");
    // 質詢 1：各行對同一條中軸置中，最後一行只在碰到圓角時往左推（字尾貼著圓角）
    let axis = (b.x0 + b.x1) as f32 / 2.0;
    let starts = clipped.glyphs.iter().filter(|g| g.baseline == last).map(|g| g.x).fold(f32::MAX, f32::min);
    let centred = ((starts + ends) / 2.0 - axis).abs() < 1.0;
    assert!(centred || (row_right as f32 - ends) < 1.5, "最後一行要對中軸或貼著圓角：{starts}..{ends}，軸 {axis}，右緣 {row_right}");
}
