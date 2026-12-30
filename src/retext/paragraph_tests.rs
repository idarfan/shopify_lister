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
        light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None,
        bold,
        region: false,
        pieces: Vec::new(),
        box_colors: Vec::new(),
        keep: Vec::new(),
        glyphs: Vec::new(),
        unchanged: false,
        slant: None,
        run: None,
        second_color: None, ink_height: None, ink_center: None,
    }
}

fn r(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    Rect { x0, y0, x1, y1 }
}

/// B0DGLNL2H1 圖 7 中段（重翻後實際的框與譯文）：第 2 行是同一列的兩段粗體
fn middle() -> Vec<Group> {
    vec![
        group(
            "字數：雖無明確限制，但文章較長時字會變小，因此",
            r(55, 717, 925, 739),
            false,
        ),
        group("約1~2行內(最多全形40字左右)", r(127, 739, 622, 763), true),
        group("的字數為佳。", r(635, 739, 838, 763), true),
        group(
            "例：「Happy Birthday」「祝福新的啟程」「一直以來謝謝你」",
            r(122, 763, 843, 787),
            false,
        ),
    ]
}

#[test]
fn adjacent_parts_on_one_row_become_one_run() {
    let gs = auto_runs(&middle());
    assert_eq!(
        gs.iter().map(|g| g.run).collect::<Vec<_>>(),
        vec![None, Some(1), Some(1), None],
        "沒有既有 run 時從 0 起算，值＝0＋組內最小序號"
    );
}

#[test]
fn separate_columns_are_not_joined() {
    // 同圖白框：「日文：HGP教科書體」與「例：銀蜻蜓」中間隔一欄（24 像素，字高 29），不合併
    let gs = auto_runs(&[
        group("日文：HGP教科書體", r(206, 878, 572, 907), false),
        group("例：銀蜻蜓", r(596, 879, 776, 907), false),
    ]);
    assert!(gs.iter().all(|g| g.run.is_none()));
}

#[test]
fn stacked_paragraph_lines_share_one_font_size() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let gs = auto_runs(&middle());
    let caps = caps(&gs, &fonts);
    assert!(caps.iter().all(|c| c.is_finite()), "{:?}", caps);
    assert!(
        caps.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01),
        "四段字級一致：{:?}",
        caps
    );
}

/// 畫出來的字：每段最左、最右的 x 與字高（依顏色區分各段）
fn ink(layer: &image::RgbaImage, c: [u8; 3]) -> (u32, u32, u32) {
    let pts: Vec<(u32, u32)> = layer
        .enumerate_pixels()
        .filter(|(_, _, p)| p.0[3] > 128 && [p.0[0], p.0[1], p.0[2]] == c)
        .map(|(x, y, _)| (x, y))
        .collect();
    let xs = pts.iter().map(|p| p.0);
    let ys: Vec<u32> = pts.iter().map(|p| p.1).collect();
    (
        xs.clone().min().unwrap(),
        xs.max().unwrap(),
        ys.iter().max().unwrap() - ys.iter().min().unwrap(),
    )
}

#[test]
fn joined_row_has_no_gap_and_is_not_bigger_than_the_line_above() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let colors = [[10, 0, 0], [0, 10, 0], [0, 0, 10], [10, 10, 0]];
    let (layer, overflow) = render_text((1000, 1000), &middle(), &colors, &fonts).unwrap();
    assert!(overflow.is_empty(), "{:?}", overflow);
    let (_, left_end, h_bold) = ink(&layer, colors[1]);
    let (right_start, _, _) = ink(&layer, colors[2]);
    assert!(
        right_start - left_end < 40,
        "兩段緊接（以前空約 130 像素）：{} → {}",
        left_end,
        right_start
    );
    let (_, _, h_above) = ink(&layer, colors[0]);
    assert!(
        h_bold <= h_above + 2,
        "粗體那行不比上一行大：{} vs {}",
        h_bold,
        h_above
    );
}

#[test]
fn auto_run_ids_never_collide_with_existing_title_runs() {
    // 審查實例：前面區塊被設成保留原文，標題 run＝2（Claude 區塊序號）卻排在過濾後的第 0、1 個；
    // 後面同列緊接的兩段說明若拿過濾後最小序號 2 當編號，會跟標題併成一行
    let mut title = vec![
        group("母親節", r(110, 128, 316, 195), true),
        group("禮品", r(334, 125, 533, 192), true),
    ];
    title.iter_mut().for_each(|g| g.run = Some(2));
    let gs = auto_runs(&[title, middle()].concat());
    let runs: Vec<Option<u32>> = gs.iter().map(|g| g.run).collect();
    assert_eq!(&runs[..2], &[Some(2), Some(2)], "標題 run 不動");
    assert!(
        runs[3].is_some() && runs[3] == runs[4] && runs[3] != Some(2),
        "說明的 run 自成一組：{:?}",
        runs
    );
    assert_eq!(crate::retext::runs::members(&gs, 2), vec![0, 1]);
}

/// 每列有字的 y（依顏色），用來量兩行之間有沒有空白列
fn ink_rows(layer: &image::RgbaImage) -> Vec<u32> {
    (0..layer.height())
        .filter(|y| (0..layer.width()).any(|x| layer.get_pixel(x, *y)[3] > 128))
        .collect()
}

#[test]
fn dense_paragraph_lines_leave_a_gap_between_lines() {
    // 裁示 55：圖 7 三行框上下緊貼（行距 22～24），中文字筆畫不能把整個行距填滿
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let gs = auto_runs(&middle());
    let caps = caps(&gs, &fonts);
    let limit = 22.0 * DENSE_FILL / typeset::INK_RATIO;
    assert!(
        caps.iter().all(|c| *c <= limit + 0.01),
        "字級不超過最小行距 22 的 0.8：{:?} > {limit}",
        caps
    );
    // 實際畫第 1、2 行（第 2 行是兩段粗體合起來）：兩行之間至少要有一列沒有筆畫
    let two = vec![
        gs[0].clone(),
        group(
            "約1~2行內(最多全形40字左右)的字數為佳。",
            r(127, 739, 838, 763),
            true,
        ),
    ];
    let colors = vec![[0, 0, 0]; two.len()];
    let (layer, _) = render_text((1000, 1000), &two, &colors, &fonts).unwrap();
    let rows = ink_rows(&layer);
    let gaps = rows.windows(2).filter(|w| w[1] > w[0] + 1).count();
    assert!(
        gaps >= 1,
        "兩行之間沒有空白列（黏在一起）：{:?}",
        (rows.first(), rows.last())
    );
}

#[test]
fn normally_spaced_lines_keep_their_size() {
    // 行距寬鬆（間距 ≥ 字高 0.25 倍）的段落不受行距限制
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let spaced = vec![
        group("第一行文字內容", r(100, 100, 400, 122), false),
        group("第二行文字內容", r(100, 132, 400, 154), false),
    ];
    let caps = caps(&spaced, &fonts);
    let fit = 22.0 / typeset::INK_RATIO;
    assert!(
        caps.iter().all(|c| (*c - fit).abs() < 0.5),
        "照框高排：{:?} vs {fit}",
        caps
    );
}

#[test]
fn overlapping_mixed_height_segments_join_and_do_not_overlap() {
    // 實例：圖7 超大橘「2%」接白「添加」、圖13「野生動物（橘）防範必備（白）」：
    // 段框互相重疊/字高差大，各排各的會字疊字、白段 justify 字距散掉
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let mut a = group("2%", r(60, 100, 300, 230), true);
    a.align = Align::Justify;
    let mut b = group("添加", r(285, 150, 445, 225), true);
    b.align = Align::Justify;
    let gs = auto_runs(&[a, b]);
    assert!(
        gs[0].run.is_some() && gs[0].run == gs[1].run,
        "大小字分段要合成一行：{:?}",
        gs.iter().map(|g| g.run).collect::<Vec<_>>()
    );
    let colors = [[245, 130, 20], [245, 245, 240]];
    let (layer, overflow) = render_text((600, 400), &gs, &colors, &fonts).unwrap();
    assert!(overflow.is_empty(), "{:?}", overflow);
    let (_, orange_end, orange_h) = ink(&layer, colors[0]);
    let (white_start, _, white_h) = ink(&layer, colors[1]);
    assert!(
        white_start > orange_end,
        "橘段末字與白段首字不可重疊：{} → {}",
        orange_end,
        white_start
    );
    assert!(
        orange_h > white_h + 20,
        "2% 照原圖比添加大：{} vs {}",
        orange_h,
        white_h
    );

    let mut c = group("野生動物", r(55, 100, 360, 175), true);
    c.align = Align::Justify;
    let mut d = group("防範必備", r(350, 100, 720, 175), true);
    d.align = Align::Justify;
    let gs = auto_runs(&[c, d]);
    assert!(gs[0].run.is_some() && gs[0].run == gs[1].run);
    let (layer, _) = render_text((800, 300), &gs, &colors, &fonts).unwrap();
    let (_, orange_end, _) = ink(&layer, colors[0]);
    let (white_start, white_end, _) = ink(&layer, colors[1]);
    assert!(
        white_start > orange_end,
        "物與防不可重疊：{} → {}",
        orange_end,
        white_start
    );
    assert!(
        white_end - white_start < 340,
        "白段字距不可散掉：寬 {}",
        white_end - white_start
    );
}

#[test]
fn spec_list_rows_share_one_font_size() {
    // 裁示：同一清單字體大小要一致。規格列列距大（圖示列），
    // 最後一列譯文較長要整組一起縮，不可只有那列變小
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let rows = vec![
        group("罐身直徑:約50mm", r(120, 100, 420, 126), false),
        group("內容量:300 ml", r(120, 170, 420, 196), false),
        group("產品尺寸:直徑約5cm高約22cm", r(120, 240, 460, 266), false),
    ];
    let caps = caps(&rows, &fonts);
    assert!(caps.iter().all(|c| c.is_finite()), "{:?}", caps);
    assert!(
        caps.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01),
        "清單列字級一致：{:?}",
        caps
    );
}

#[test]
fn mixed_spec_list_rows_share_size_and_do_not_press_the_icon() {
    // 實例（v0.11.2 規格圖）：每列橘數字比白標籤大，被判大小字混排後
    // 字級一致完全沒套用，各列大小不一；首列框左緣偏左壓到圖示。
    // 裁示：同清單字級一致；超框會壓到其它物品時字級小一級，絕不溢出。
    use crate::retext::mixed::GlyphBox;
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let row = |zh: &str, x0: i32, y: i32, label_h: i32, number_h: i32| {
        let mut g = group(zh, r(x0, y, 470, y + number_h), false);
        g.align = Align::Left;
        g.glyphs = vec![
            GlyphBox {
                t: "罐".into(),
                rect: r(
                    120,
                    y + (number_h - label_h) / 2,
                    120 + label_h,
                    y + (number_h + label_h) / 2,
                ),
            },
            GlyphBox {
                t: "身".into(),
                rect: r(
                    145,
                    y + (number_h - label_h) / 2,
                    145 + label_h,
                    y + (number_h + label_h) / 2,
                ),
            },
            GlyphBox {
                t: "50".into(),
                rect: r(220, y, 270, y + number_h),
            },
            GlyphBox {
                t: "mm".into(),
                rect: r(
                    275,
                    y + (number_h - label_h) / 2,
                    315,
                    y + (number_h + label_h) / 2,
                ),
            },
        ];
        g
    };
    let rows = vec![
        row("罐身直徑:約50mm", 72, 100, 22, 32),
        row("罐身高度:約220mm", 120, 175, 28, 40),
        row("產品尺寸:直徑約5cm高約22cm", 120, 250, 26, 37),
    ];
    let colors = [[240, 10, 10], [10, 240, 10], [10, 10, 240]];
    let (layer, overflow) = render_text((560, 340), &rows, &colors, &fonts).unwrap();
    assert!(overflow.is_empty(), "{:?}", overflow);
    let stats: Vec<(u32, u32, u32)> = colors.iter().map(|c| ink(&layer, *c)).collect();
    assert!(stats[0].0 >= 118, "首列不可壓到圖示（左緣 {}）", stats[0].0);
    let heights: Vec<u32> = stats.iter().map(|s| s.2).collect();
    assert!(
        heights.iter().max().unwrap() - heights.iter().min().unwrap() <= 2,
        "清單列字高一致：{:?}",
        heights
    );
    assert!(
        stats.iter().all(|s| s.1 < 470),
        "不可超出框右緣：{:?}",
        stats
    );
}

#[test]
fn big_segment_keeps_original_size_next_to_small_text() {
    // 裁示（圖7）：右側的字級是多少，左側就應該是多少。
    // 「2%添加」下方有一串漸小的小字時，字級一致不可沿著相鄰列一路鏈到最小字，
    // 把「添加」縮成小字躲在 % 旁（原「配合」是大字）。
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let mut big = group("2%", r(60, 60, 300, 190), true);
    big.align = Align::Left;
    let mut add = group("添加", r(305, 115, 445, 180), true);
    add.align = Align::Left;
    let mut gs = vec![big, add];
    for (i, h) in [48, 38, 30, 23, 18].iter().enumerate() {
        let y = 215 + i as i32 * 55;
        let mut g = group("說明文字內容", r(60, y, 445, y + h), false);
        g.align = Align::Left;
        gs.push(g);
    }
    let colors: Vec<[u8; 3]> = (0..gs.len())
        .map(|i| [30 + i as u8 * 30, 200 - i as u8 * 25, 40])
        .collect();
    let (layer, overflow) = render_text((560, 560), &gs, &colors, &fonts).unwrap();
    assert!(overflow.is_empty(), "{:?}", overflow);
    let (_, _, add_h) = ink(&layer, colors[1]);
    assert!(add_h >= 48, "添加照原「配合」大字級：高 {}", add_h);
    let (_, _, big_h) = ink(&layer, colors[0]);
    assert!(big_h >= 100, "2% 照原圖大字：高 {}", big_h);
}

#[test]
fn title_does_not_grow_when_its_box_was_stretched_by_the_band_above() {
    // 實例（主圖）：大標「防熊噴霧器」比原圖大、壓到紅筆刷帶與 2026。
    // 框被上方色帶撐高時，字級照原字框高，不可跟著框變大。
    use crate::retext::mixed::GlyphBox;
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let mut g = group("防熊噴霧器", r(60, 60, 520, 175), true);
    g.align = Align::Left;
    g.face = Face::Serif;
    g.glyphs = (0..7)
        .map(|i| GlyphBox {
            t: "熊".into(),
            rect: r(60 + i * 66, 95, 120 + i * 66, 165),
        })
        .collect();
    let (layer, overflow) = render_text((600, 240), &[g], &[[240, 240, 240]], &fonts).unwrap();
    assert!(overflow.is_empty(), "{:?}", overflow);
    let (_, _, h) = ink(&layer, [240, 240, 240]);
    assert!(h <= 78, "字高照原字 70，不可變大：{}", h);
}

#[test]
fn mixed_colour_small_line_keeps_one_size() {
    // 實例（主圖）：「即使遇到熊，靠這一瓶冷靜應對」白/橘段字級不一。
    // 同行段高差不大是框高誤差，同字級排；差很大（2%＋添加）才照各段原高。
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let mut a = group("即使遇到熊，", r(60, 100, 300, 140), true);
    a.align = Align::Left;
    let mut b = group("靠這一瓶冷靜應對", r(305, 95, 620, 150), true);
    b.align = Align::Left;
    let colors = [[240, 240, 240], [245, 130, 20]];
    let (layer, overflow) = render_text((700, 220), &[a, b], &colors, &fonts).unwrap();
    assert!(overflow.is_empty(), "{:?}", overflow);
    let (_, _, ha) = ink(&layer, colors[0]);
    let (_, _, hb) = ink(&layer, colors[1]);
    assert!(ha.abs_diff(hb) <= 3, "混色小行同字級：{} vs {}", ha, hb);
}

#[test]
fn inflated_box_does_not_press_the_right_column() {
    // 實例（傷害件數圖）：「萬瓶」框被撐寬吃進右欄，字級過大壓到右欄文字。
    // 譯文範圍以原字框（万本）為界，超框就小一級塞入，絕不壓到其它物品。
    use crate::retext::mixed::GlyphBox;
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let mut g = group("萬瓶", r(190, 100, 470, 160), true);
    g.align = Align::Left;
    g.glyphs = vec![
        GlyphBox {
            t: "万".into(),
            rect: r(150, 105, 195, 155),
        },
        GlyphBox {
            t: "本".into(),
            rect: r(200, 105, 245, 155),
        },
    ];
    let colors = [[245, 200, 120]];
    let (layer, overflow) = render_text((520, 240), &[g], &colors, &fonts).unwrap();
    assert!(overflow.is_empty(), "{:?}", overflow);
    let (_, right, _) = ink(&layer, colors[0]);
    assert!(right <= 300, "萬瓶不可壓到右欄（右緣 {}）", right);
}

#[test]
fn lone_segment_next_to_an_existing_run_joins_it() {
    // 裁示 59 實例：B0HFJBNHFL 圖 11 底部標語，後兩段翻譯時已是 run 19，「戶外」單獨在左邊
    let run = |zh: &str, b: Rect| Group { run: Some(19), ..group(zh, b, true) };
    let gs = auto_runs(&[
        run("與登山時", r(873, 1106, 1276, 1175)),
        run("攜帶方便", r(1298, 1105, 1691, 1175)),
        group("戶外", r(491, 1109, 873, 1172), true),
    ]);
    assert_eq!(gs.iter().map(|g| g.run).collect::<Vec<_>>(), vec![Some(19); 3]);
    assert_eq!(crate::retext::runs::members(&gs, 19), vec![2, 0, 1], "由左到右");
}

#[test]
fn punctuation_only_segment_does_not_join_a_run() {
    // B0HFJBNHFL 圖 9「今こそ、確かな1本を。」：「を。」譯成「。」，併進去句點會跟「1瓶」隔一段
    let run = |zh: &str, b: Rect| Group { run: Some(36), ..group(zh, b, true) };
    let gs = auto_runs(&[
        run("現在就選", r(827, 990, 934, 1022)),
        run("可靠的1瓶", r(944, 986, 1122, 1022)),
        group("。", r(1116, 993, 1170, 1020), true),
    ]);
    assert_eq!(gs[2].run, None);
}

/// 裁示 66：框兩側各放寬 0.6 字高，相鄰兩段的框重疊超過 0.35 字高仍是同一行（B0DGLNL2H1 圖 6「刻名位置：」接「腮紅刷金屬部分」）
#[test]
fn padded_segments_that_overlap_still_join_one_line() {
    let mut a = group("刻名位置：", r(234, 618, 375, 639), false);
    a.align = Align::Justify;
    let mut b = group("腮紅刷金屬部分", r(366, 617, 616, 639), true);
    b.align = Align::Justify;
    let mut c = group("（與KOYUDO標誌同一面）", r(631, 617, 895, 640), false);
    c.align = Align::Justify;
    let gs = auto_runs(&[a, b, c]);
    assert!(gs[0].run.is_some() && gs[0].run == gs[1].run, "{:?}", gs.iter().map(|g| g.run).collect::<Vec<_>>());
    // 間距超過 0.6 字高的段（括號說明，原圖本來就隔開）不併
    assert_eq!(gs[2].run, None);
    // 包在別段裡的框不算接在右邊
    assert!(!joins(&r(100, 0, 400, 20), &r(150, 0, 350, 20)));
}

/// 裁示 66：標題跟下面框高相近的說明列不是同一份清單，標題不被縮成說明字大小（B0DGLNL2H1 圖 6）
#[test]
fn centred_title_is_not_capped_by_the_line_below() {
    let fonts = Fonts::load(Path::new(FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let title = group("僅限腮紅刷（最大的刷子）提供刻名", r(198, 563, 934, 591), true);
    let mut a = group("刻名位置：腮紅刷金屬部分", r(234, 617, 616, 640), false);
    a.run = Some(0);
    let mut b = group("（與KOYUDO標誌同一面）", r(631, 617, 895, 640), false);
    b.run = Some(0);
    let gs = vec![title, a, b];
    let caps = caps(&gs, &fonts);
    assert!(caps[0] > 26.0, "標題字級上限 {:?}", caps);
}

/// P7h 圖 4：推回原字級分行排的段（圓形徽章「安裝20秒」）不併進同列的大標題
#[test]
fn text_px_group_is_not_joined_into_row() {
    let plain = group("安裝20秒", r(41, 40, 140, 120), true);
    let title = group("緊急廁所", r(150, 40, 400, 120), true);
    assert!(auto_runs(&[plain.clone(), title.clone()])[0].run.is_some(), "對照：一般段會併進同列");
    let badge = Group { text_px: Some(31.0), ..plain };
    assert_eq!(auto_runs(&[badge, title])[0].run, None, "徽章自己排");
}
