use super::*;
use crate::retext::typeset::Align;
use crate::retext::{render_text, Face, FONT_DIR};
use std::path::Path;

fn group(zh: &str, b: Rect, bold: bool) -> Group {
    Group {
        boxes: vec![b],
        zh: zh.to_owned(),
        align: Align::Center,
        face: Face::Sans,
        bold,
        region: false,
        pieces: Vec::new(),
        box_colors: Vec::new(),
        keep: Vec::new(),
        glyphs: Vec::new(),
        unchanged: false,
        slant: None,
        run: None,
    }
}

fn r(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    Rect { x0, y0, x1, y1 }
}

/// B0DGLNL2H1 圖 7 中段（重翻後實際的框與譯文）：第 2 行是同一列的兩段粗體
fn middle() -> Vec<Group> {
    vec![
        group("字數：雖無明確限制，但文章較長時字會變小，因此", r(55, 717, 925, 739), false),
        group("約1~2行內(最多全形40字左右)", r(127, 739, 622, 763), true),
        group("的字數為佳。", r(635, 739, 838, 763), true),
        group("例：「Happy Birthday」「祝福新的啟程」「一直以來謝謝你」", r(122, 763, 843, 787), false),
    ]
}

#[test]
fn adjacent_parts_on_one_row_become_one_run() {
    let gs = auto_runs(&middle());
    assert_eq!(gs.iter().map(|g| g.run).collect::<Vec<_>>(), vec![None, Some(1), Some(1), None], "沒有既有 run 時從 0 起算，值＝0＋組內最小序號");
}

#[test]
fn separate_columns_are_not_joined() {
    // 同圖白框：「日文：HGP教科書體」與「例：銀蜻蜓」中間隔一欄（24 像素，字高 29），不合併
    let gs = auto_runs(&[group("日文：HGP教科書體", r(206, 878, 572, 907), false), group("例：銀蜻蜓", r(596, 879, 776, 907), false)]);
    assert!(gs.iter().all(|g| g.run.is_none()));
}

#[test]
fn stacked_paragraph_lines_share_one_font_size() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let gs = auto_runs(&middle());
    let caps = caps(&gs, &fonts);
    assert!(caps.iter().all(|c| c.is_finite()), "{:?}", caps);
    assert!(caps.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01), "四段字級一致：{:?}", caps);
}

/// 畫出來的字：每段最左、最右的 x 與字高（依顏色區分各段）
fn ink(layer: &image::RgbaImage, c: [u8; 3]) -> (u32, u32, u32) {
    let pts: Vec<(u32, u32)> = layer.enumerate_pixels().filter(|(_, _, p)| p.0[3] > 128 && [p.0[0], p.0[1], p.0[2]] == c).map(|(x, y, _)| (x, y)).collect();
    let xs = pts.iter().map(|p| p.0);
    let ys: Vec<u32> = pts.iter().map(|p| p.1).collect();
    (xs.clone().min().unwrap(), xs.max().unwrap(), ys.iter().max().unwrap() - ys.iter().min().unwrap())
}

#[test]
fn joined_row_has_no_gap_and_is_not_bigger_than_the_line_above() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let colors = [[10, 0, 0], [0, 10, 0], [0, 0, 10], [10, 10, 0]];
    let (layer, overflow) = render_text((1000, 1000), &middle(), &colors, &fonts).unwrap();
    assert!(overflow.is_empty(), "{:?}", overflow);
    let (_, left_end, h_bold) = ink(&layer, colors[1]);
    let (right_start, _, _) = ink(&layer, colors[2]);
    assert!(right_start - left_end < 40, "兩段緊接（以前空約 130 像素）：{} → {}", left_end, right_start);
    let (_, _, h_above) = ink(&layer, colors[0]);
    assert!(h_bold <= h_above + 2, "粗體那行不比上一行大：{} vs {}", h_bold, h_above);
}

#[test]
fn auto_run_ids_never_collide_with_existing_title_runs() {
    // 審查實例：前面區塊被設成保留原文，標題 run＝2（Claude 區塊序號）卻排在過濾後的第 0、1 個；
    // 後面同列緊接的兩段說明若拿過濾後最小序號 2 當編號，會跟標題併成一行
    let mut title = vec![group("母親節", r(110, 128, 316, 195), true), group("禮品", r(334, 125, 533, 192), true)];
    title.iter_mut().for_each(|g| g.run = Some(2));
    let gs = auto_runs(&[title, middle()].concat());
    let runs: Vec<Option<u32>> = gs.iter().map(|g| g.run).collect();
    assert_eq!(&runs[..2], &[Some(2), Some(2)], "標題 run 不動");
    assert!(runs[3].is_some() && runs[3] == runs[4] && runs[3] != Some(2), "說明的 run 自成一組：{:?}", runs);
    assert_eq!(crate::retext::runs::members(&gs, 2), vec![0, 1]);
}

/// 每列有字的 y（依顏色），用來量兩行之間有沒有空白列
fn ink_rows(layer: &image::RgbaImage) -> Vec<u32> {
    (0..layer.height()).filter(|y| (0..layer.width()).any(|x| layer.get_pixel(x, *y)[3] > 128)).collect()
}

#[test]
fn dense_paragraph_lines_leave_a_gap_between_lines() {
    // 裁示 55：圖 7 三行框上下緊貼（行距 22～24），中文字筆畫不能把整個行距填滿
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let gs = auto_runs(&middle());
    let caps = caps(&gs, &fonts);
    let limit = 22.0 * DENSE_FILL / typeset::INK_RATIO;
    assert!(caps.iter().all(|c| *c <= limit + 0.01), "字級不超過最小行距 22 的 0.8：{:?} > {limit}", caps);
    // 實際畫第 1、2 行（第 2 行是兩段粗體合起來）：兩行之間至少要有一列沒有筆畫
    let two = vec![gs[0].clone(), group("約1~2行內(最多全形40字左右)的字數為佳。", r(127, 739, 838, 763), true)];
    let colors = vec![[0, 0, 0]; two.len()];
    let (layer, _) = render_text((1000, 1000), &two, &colors, &fonts).unwrap();
    let rows = ink_rows(&layer);
    let gaps = rows.windows(2).filter(|w| w[1] > w[0] + 1).count();
    assert!(gaps >= 1, "兩行之間沒有空白列（黏在一起）：{:?}", (rows.first(), rows.last()));
}

#[test]
fn normally_spaced_lines_keep_their_size() {
    // 行距寬鬆（間距 ≥ 字高 0.25 倍）的段落不受行距限制
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let spaced = vec![group("第一行文字內容", r(100, 100, 400, 122), false), group("第二行文字內容", r(100, 132, 400, 154), false)];
    let caps = caps(&spaced, &fonts);
    let fit = 22.0 / typeset::INK_RATIO;
    assert!(caps.iter().all(|c| (*c - fit).abs() < 0.5), "照框高排：{:?} vs {fit}", caps);
}
