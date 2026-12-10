use super::*;
use crate::retext::{Face, Fonts, FONT_DIR};
use std::path::Path;

fn r(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    Rect { x0, y0, x1, y1 }
}

/// B0DGLNL2H1 圖 3 徽章「オリジナルカード」實際的 Windows OCR 字框（1000×1000 原圖）
fn badge_line() -> Vec<Rect> {
    vec![
        r(597, 371, 623, 399),
        r(630, 367, 648, 396),
        r(656, 359, 683, 391),
        r(688, 357, 715, 386),
        r(718, 354, 746, 380),
        r(750, 347, 774, 376),
        r(781, 352, 808, 360),
        r(816, 337, 834, 366),
    ]
}

/// 同一張圖的第一排標題「母の日ギフトラッピング」（橫的，字框上下差幾個像素）
fn title_line() -> Vec<Rect> {
    vec![r(110, 128, 179, 195), r(186, 135, 249, 188), r(264, 128, 316, 194), r(334, 125, 398, 192), r(408, 135, 464, 188), r(497, 130, 533, 191)]
}

#[test]
fn badge_line_is_slanted_up_about_nine_degrees() {
    let deg = detect(&badge_line()).expect("斜字");
    assert!((-11.0..=-7.0).contains(&deg), "角度 {}", deg);
}

#[test]
fn level_title_and_short_lines_are_not_slanted() {
    assert_eq!(detect(&title_line()), None);
    assert_eq!(detect(&badge_line()[..2]), None);
    // 直的一排（角度過大）不當斜字
    assert_eq!(detect(&[r(0, 0, 20, 20), r(2, 30, 22, 50), r(4, 60, 24, 80)]), None);
}

#[test]
fn frame_spans_first_to_last_glyph_along_the_slope() {
    let g = badge_line();
    let deg = detect(&g).unwrap();
    let f = frame(&g, deg).unwrap();
    // 597～834 是 237 像素寬，沿 9 度斜線約 240
    assert!((236.0..=246.0).contains(&f.len), "長度 {}", f.len);
    // 字框長邊中位數約 27～29，扣掉斜放撐大後約 24
    assert!((20.0..=28.0).contains(&f.height), "字高 {}", f.height);
    assert!((f.cx - 714.0).abs() < 10.0 && (f.cy - 368.0).abs() < 10.0, "中心 {:?}", f);
}

#[test]
fn drawn_text_follows_the_slope() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let font = fonts.get(Face::Sans, true).unwrap();
    let g = badge_line();
    let deg = detect(&g).unwrap();
    let mut layer = RgbaImage::new(1000, 1000);
    assert!(draw(&mut layer, &font, "原創卡片", &g, deg, [200, 80, 90]));
    // 左半邊的字比右半邊低（往右上斜）
    let mid = 714;
    let mean_y = |left: bool| {
        let pts: Vec<u32> = layer
            .enumerate_pixels()
            .filter(|(x, _, p)| p.0[3] > 128 && ((*x as i32) < mid) == left)
            .map(|(_, y, _)| y)
            .collect();
        assert!(!pts.is_empty());
        pts.iter().sum::<u32>() as f32 / pts.len() as f32
    };
    assert!(mean_y(true) > mean_y(false) + 8.0, "左 {} 右 {}", mean_y(true), mean_y(false));
    // 字都在原行附近，沒有畫到別處
    let outside = layer.enumerate_pixels().filter(|(x, y, p)| p.0[3] > 0 && !(560..=870).contains(x) && !(300..=430).contains(y)).count();
    assert_eq!(outside, 0);
}

#[test]
fn too_long_text_is_not_drawn() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let font = fonts.get(Face::Sans, false).unwrap();
    let g = badge_line();
    let mut layer = RgbaImage::new(1000, 1000);
    assert!(!draw(&mut layer, &font, "這一段譯文遠遠超過原本徽章這一行能放下的字數上限", &g, -9.0, [0, 0, 0]));
    assert!(layer.pixels().all(|p| p.0[3] == 0));
}

#[test]
fn ocr_jitter_on_a_horizontal_label_is_not_slant() {
    // B0DGLNL2H1 圖 17 橫排的「イタチ・PBT」實際 OCR 字框：算出約 −4.6 度，不可當斜字
    let r = |x0, y0, x1, y1| Rect { x0, y0, x1, y1 };
    let glyphs = [r(113, 62, 129, 85), r(136, 61, 157, 84), r(163, 58, 186, 83), r(191, 65, 198, 71), r(204, 56, 220, 79), r(221, 52, 261, 78)];
    assert_eq!(detect(&glyphs), None);
}
