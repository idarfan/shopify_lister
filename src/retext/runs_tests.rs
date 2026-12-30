use super::*;
use crate::retext::{render_text, Face, Fonts, FONT_DIR};
use std::path::Path;

fn group(zh: &str, b: Rect, run: Option<u32>) -> Group {
    Group {
        boxes: vec![b],
        zh: zh.to_owned(),
        align: Align::Justify,
        face: Face::Sans,
        light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None,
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

/// 裁示 66：同一行兩色兩段（justify）的行首跟上下列對齊成一欄時靠左排，不置中（B084DRZ4JQ 圖 4 勾選清單）
#[test]
fn run_in_a_left_aligned_list_starts_at_the_column() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let mut gs = vec![
        group("使用大量蔬菜的", r(285, 900, 1010, 961), Some(1)),
        group("奢華食譜", r(1010, 900, 1329, 961), Some(1)),
        group("1袋", r(283, 1036, 387, 1100), None),
        group("90kcal以下", r(397, 1038, 764, 1098), None),
    ];
    gs[2].unchanged = true;
    gs[3].unchanged = true;
    let (layer, overflow) = render_text((1500, 1500), &gs, &[PINK, TEAL, PINK, PINK], &fonts).unwrap();
    assert!(overflow.is_empty());
    let start = *xs_of(&layer, PINK).iter().min().unwrap() as i32;
    assert!((start - 285).abs() < 15, "行首 {start}");
}

/// 置中的段落各行行首碰巧對齊時行尾也對齊：照樣置中（B0DGLNL2H1 圖 7「約1~2行內…」）
#[test]
fn run_between_centred_lines_stays_centred() {
    let mut gs = vec![
        group("約1~2行內(最多全形40字左右)", r(127, 739, 629, 763), Some(5)),
        group("的字數為佳。", r(622, 739, 838, 763), Some(5)),
        group("例：「Happy Birthday」「祝福新的啟程」", r(122, 763, 843, 787), None),
    ];
    gs[2].align = Align::Center;
    assert_eq!(align(&gs, &[0, 1]), Align::Center);
}

/// 這一行只比 run 自己的框：同列句尾另成一段的「。」不算進行尾（B0HFJBNHFL 圖 9，P29 質詢 2）
#[test]
fn trailing_segment_outside_the_run_does_not_make_the_line_centred() {
    let mut gs = vec![
        group("做好準備，就是守護家人的力量。", r(829, 908, 1172, 933), None),
        group("現在就選", r(827, 990, 934, 1022), Some(36)),
        group("可靠的1瓶", r(944, 986, 1122, 1022), Some(36)),
        group("。", r(1116, 993, 1170, 1020), None),
    ];
    gs[0].boxes.push(r(830, 944, 888, 968));
    assert_eq!(align(&gs, &[1, 2]), Align::Left);
}

/// P7h 圖 5「抗菌と消臭を同時に行う！」：中間夾著保留原字的「消臭」，在那裡切開各排各的，不跨過去疊字
#[test]
fn run_splits_at_kept_segment_in_the_middle() {
    let kept = |zh: &str, b: Rect| Group { unchanged: true, ..group(zh, b, Some(6)) };
    let gs = vec![
        kept("抗菌", r(239, 707, 358, 763)),
        group("與", r(366, 724, 396, 760), Some(6)),
        kept("消臭", r(401, 707, 520, 763)),
        group("同時進行！", r(528, 709, 853, 763), Some(6)),
    ];
    assert_eq!(split_at_kept(&gs, 6, &members(&gs, 6)), vec![vec![1], vec![3]]);
    // 保留段在兩端（沒夾在中間）就照舊合成一行
    let ends = vec![kept("抗菌", r(239, 707, 358, 763)), group("與", r(366, 724, 396, 760), Some(6)), group("同時進行！", r(401, 709, 700, 763), Some(6))];
    assert_eq!(split_at_kept(&ends, 6, &members(&ends, 6)), vec![vec![1, 2]]);
}
