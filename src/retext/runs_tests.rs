use super::*;
use crate::retext::{render_text, Face, Fonts, FONT_DIR};
use std::path::Path;

fn group(zh: &str, b: Rect, run: Option<u32>) -> Group {
    Group {
        boxes: vec![b],
        zh: zh.to_owned(),
        align: Align::Justify,
        face: Face::Sans,
        light: false, number_bold: false, carry: None,
        bold: true,
        region: false,
        pieces: Vec::new(),
        box_colors: Vec::new(),
        keep: Vec::new(),
        glyphs: Vec::new(),
        unchanged: false,
        slant: None,
        run,
        second_color: None, ink_height: None, ink_center: None,
    }
}

fn r(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    Rect { x0, y0, x1, y1 }
}

/// B0DGLNL2H1 圖 3 第一排：依 OCR 字位置算出的三段框（母の日／ギフト／ラッピング）
fn title(run: Option<u32>) -> Vec<Group> {
    vec![
        group("母親節", r(110, 128, 316, 195), run),
        group("禮品", r(334, 125, 533, 192), run),
        group("包裝", r(555, 124, 909, 192), run),
    ]
}

const PINK: [u8; 3] = [225, 116, 117];
const TEAL: [u8; 3] = [11, 79, 85];

fn xs_of(layer: &RgbaImage, c: [u8; 3]) -> Vec<u32> {
    layer.enumerate_pixels().filter(|(_, _, p)| p.0[3] > 128 && [p.0[0], p.0[1], p.0[2]] == c).map(|(x, _, _)| x).collect()
}

#[test]
fn run_is_drawn_as_one_centred_line_with_each_part_in_its_colour() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let gs = title(Some(0));
    let (layer, overflow) = render_text((1000, 1000), &gs, &[PINK, TEAL, PINK], &fonts).unwrap();
    assert!(overflow.is_empty(), "{:?}", overflow);
    let pink = xs_of(&layer, PINK);
    let teal = xs_of(&layer, TEAL);
    assert!(!pink.is_empty() && !teal.is_empty());
    // 「禮品」（墨綠）夾在兩段粉紅中間
    let (t0, t1) = (*teal.iter().min().unwrap(), *teal.iter().max().unwrap());
    assert!(pink.iter().any(|x| *x < t0) && pink.iter().any(|x| *x > t1));
    // 整行置中在 110～909 之間
    let (l, rr) = (*pink.iter().min().unwrap() as i32, *pink.iter().max().unwrap() as i32);
    let mid = (l + rr) / 2;
    assert!((mid - 509).abs() < 30, "行中心 {}", mid);
}

#[test]
fn without_run_the_short_first_box_still_overflows_as_before() {
    // 對照：舊行為「母の日」只框到「の」時放不下
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let mut gs = title(None);
    gs[0].boxes = vec![r(186, 135, 249, 188)];
    let (_, overflow) = render_text((1000, 1000), &gs, &[PINK, TEAL, PINK], &fonts).unwrap();
    assert_eq!(overflow, vec![0], "第 0 段「母親節」放不下");
}

#[test]
fn split_keeps_char_counts_and_size() {
    let l = Layout {
        px: 40.0,
        glyphs: "母親節禮品".chars().enumerate().map(|(i, ch)| typeset::Placed { ch, x: i as f32 * 40.0, baseline: 10.0, size: None }).collect(),
        lines_used: 1,
    };
    let parts = split(&l, &[3, 2]);
    assert_eq!(parts[0].glyphs.iter().map(|g| g.ch).collect::<String>(), "母親節");
    assert_eq!(parts[1].glyphs.iter().map(|g| g.ch).collect::<String>(), "禮品");
    assert!(parts.iter().all(|p| p.px == 40.0));
}
