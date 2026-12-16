use super::*;
use crate::retext::{Face, Fonts, FONT_DIR};
use image::Luma;
use std::path::Path;

fn bracket_layout(baseline: f32) -> Layout {
    Layout {
        px: 100.0,
        glyphs: vec![Placed { ch: '」', x: 100.0, baseline, size: None }],
        lines_used: 1,
    }
}

#[test]
fn closing_bracket_moves_above_a_protected_line_under_it() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let font = fonts.get(Face::Serif, false).unwrap();
    let layout = bracket_layout(200.0);
    let bottom = ink_box(&font, &layout.glyphs[0], 100.0).unwrap().3;
    // 括號底緣上方 4px 起有一條裝飾線
    let mut mask = GrayImage::new(400, 400);
    for x in 90..220 {
        for y in bottom - 4..bottom + 2 {
            mask.put_pixel(x, y as u32, Luma([DECO]));
        }
    }
    let lifted = above_decorations(&font, &layout, &mask);
    let new_bottom = ink_box(&font, &lifted.glyphs[0], 100.0).unwrap().3;
    assert!(new_bottom + LIFT_GAP <= bottom - 4, "括號底 {new_bottom} 要在線 {} 上方", bottom - 4);
}

#[test]
fn bracket_without_decoration_and_other_glyphs_stay() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let font = fonts.get(Face::Serif, false).unwrap();
    let mask = GrayImage::new(400, 400);
    let layout = bracket_layout(200.0);
    assert_eq!(above_decorations(&font, &layout, &mask), layout);
    // 不是收尾括號的字壓線也不動
    let mut mask = GrayImage::new(400, 400);
    for x in 0..400 {
        mask.put_pixel(x, 195, Luma([DECO]));
    }
    let kanji = Layout { glyphs: vec![Placed { ch: '康', x: 100.0, baseline: 200.0, size: None }], ..layout };
    assert_eq!(above_decorations(&font, &kanji, &mask), kanji);
}

#[test]
fn lift_is_capped() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let font = fonts.get(Face::Serif, false).unwrap();
    // 整個括號下半部都是裝飾（照片上的大片裝飾）：最多移 0.15 字級
    let mut mask = GrayImage::new(400, 400);
    for x in 0..400 {
        for y in 100..400 {
            mask.put_pixel(x, y, Luma([DECO]));
        }
    }
    let layout = bracket_layout(200.0);
    let lifted = above_decorations(&font, &layout, &mask);
    assert!((layout.glyphs[0].baseline - lifted.glyphs[0].baseline - 15.0).abs() < 0.01);
}
