use super::*;
use crate::retext::{Face, Fonts};

fn g(t: &str, x0: i32, y0: i32, x1: i32, y1: i32) -> GlyphBox {
    GlyphBox { t: t.into(), rect: Rect { x0, y0, x1, y1 } }
}

/// 實例（第 3 張「各種4袋入り」的 OCR 字框）：「4」比其他字高
fn kagome_4() -> Vec<GlyphBox> {
    vec![
        g("各", 961, 1379, 1041, 1456),
        g("種", 1041, 1378, 1122, 1456),
        g("4", 1128, 1351, 1199, 1454),
        g("袋", 1205, 1378, 1282, 1457),
        g("人", 1288, 1381, 1368, 1449),
        g("リ", 1373, 1380, 1411, 1456),
    ]
}

#[test]
fn units_keep_digits_together() {
    assert_eq!(units("各種 12 袋"), vec!["各", "種", "12", "袋"]);
}

#[test]
fn mixed_only_when_heights_differ() {
    assert!(is_mixed(&kagome_4()));
    assert!(!is_mixed(&[g("各", 0, 0, 10, 20), g("種", 10, 0, 20, 21)]));
}

#[test]
fn only_smaller_kana_is_not_mixed() {
    // 實例（第 7 張「小腹が空いたときに」）：只有假名比較小、沒有放大的字 → 中文用一般字級（不然小號會落到「餓」這種字上）
    let kana_small = [g("小", 0, 0, 10, 55), g("腹", 0, 0, 10, 55), g("が", 0, 0, 10, 51), g("空", 0, 0, 10, 56), g("い", 0, 0, 10, 43), g("た", 0, 0, 10, 54)];
    assert!(!is_mixed(&kana_small));
}

#[test]
fn digit_follows_the_big_digit_and_fits_the_line() {
    let fonts = Fonts::load(std::path::Path::new(crate::retext::FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let font = fonts.get(Face::Serif, false).unwrap();
    let line = Rect { x0: 961, y0: 1351, x1: 1411, y1: 1457 };
    let lay = layout(&font, "各種4袋入", &line, &kagome_4(), Align::Center).expect("排得下");
    let size = |c: char| lay.glyphs.iter().find(|p| p.ch == c).and_then(|p| p.size).unwrap();
    assert!(size('4') > size('各') * 1.2, "「4」照原圖大一號：{} vs {}", size('4'), size('各'));
    let last = lay.glyphs.last().unwrap();
    assert!(last.x + size('入') <= 1412.0, "整行在原範圍內：{}", last.x);
    assert!(lay.glyphs[0].x >= 961.0);
}

/// B0DGLNL2H1 圖 7 白框第 2 行的實際 OCR：「例」「.」（其實是「:」）「Ginyanma」
fn ginyanma() -> Vec<GlyphBox> {
    vec![g("例", 557, 924, 579, 946), g(".", 587, 938, 590, 941), g("Ginyanma", 599, 918, 782, 953)]
}

/// 同圖白框第 1 行：小字「日本語の場合:」接大字「HGP」「教科書体」
fn hgp() -> Vec<GlyphBox> {
    let small = [("日", 205), ("本", 224), ("語", 251), ("の", 278), ("場", 301), ("合", 327)];
    let mut v: Vec<GlyphBox> = small.iter().map(|(t, x)| g(t, *x, 886, x + 22, 908)).collect();
    v.push(g(":", 357, 890, 360, 904));
    v.push(g("HGP", 370, 880, 426, 905));
    v.extend([("教", 432), ("科", 468), ("書", 505), ("体", 540)].iter().map(|(t, x)| g(t, *x, 877, x + 32, 907)));
    v
}

#[test]
fn lone_punctuation_box_is_not_used_for_a_latin_word() {
    let refs = assign(&units("例：Ginyanma"), &ginyanma()).unwrap();
    assert_eq!(refs[2].height(), 35, "「Ginyanma」跟原文的 Ginyanma 一樣大，不是「.」的 3 像素");
    assert_eq!(refs[0].x0, 557);
    assert_eq!(refs[1], refs[0], "「：」對到 3 像素的「.」太小，改用前一個字「例」的框");
}

#[test]
fn shorter_label_keeps_big_characters_after_the_latin_word() {
    // 「日文：HGP教科書體」：以 HGP 為界，「教科書體」對「教科書体」（大），不會落到小字的「の」「:」上
    let refs = assign(&units("日文：HGP教科書體"), &hgp()).unwrap();
    let hs: Vec<i32> = refs.iter().map(|r| r.height()).collect();
    assert_eq!(&hs[4..], &[30, 30, 30, 30], "{:?}", hs);
    assert_eq!(refs[2].x0, 357, "「：」對到「:」");
    assert_eq!(refs[3].x0, 370, "HGP 對 HGP");
}

#[test]
fn latin_word_glued_to_punctuation_still_counts_as_latin() {
    let glyphs = vec![g("英", 198, 924, 221, 946), g(":Constantia", 331, 918, 540, 945)];
    let refs = assign(&units("英文：Constantia"), &glyphs).unwrap();
    assert_eq!(refs[3].x0, 331);
}

#[test]
fn tall_brackets_alone_do_not_make_a_line_mixed() {
    // B0DGLNL2H1 圖 12「ブラック×シルバー」的實際 OCR：字一樣大，只有「」比較高
    let glyphs = vec![
        g("「", 478, 354, 494, 403),
        g("プ", 499, 357, 541, 399),
        g("ラ", 549, 358, 581, 399),
        g("ク", 631, 357, 668, 396),
        g("><", 683, 359, 713, 388),
        g("シ", 724, 359, 766, 392),
        g("ル", 767, 359, 816, 391),
        g("」", 911, 344, 927, 392),
    ];
    assert!(!is_mixed(&glyphs));
}

#[test]
fn value_end_pushes_the_big_number_against_the_kept_unit() {
    // 裁示 56 實例：B0HFJBNHFL 圖 10「内容量：300ml」，「ml」保留在框右邊（框到 469），譯文「容量:300」較短
    let fonts = Fonts::load(std::path::Path::new(crate::retext::FONT_DIR)).expect("先執行 tools/fetch_fonts.sh 下載字型");
    let font = fonts.get(Face::Sans, false).unwrap();
    let boxes = vec![g("内", 258, 492, 284, 522), g("容", 290, 491, 316, 521), g("量", 323, 492, 350, 521), g(":", 363, 496, 370, 518), g("300", 387, 483, 464, 525)];
    let line = Rect { x0: 260, y0: 483, x1: 469, y1: 525 };
    let lay = layout(&font, "容量:300", &line, &boxes, Align::ValueEnd).expect("排得下");
    let last = lay.glyphs.last().unwrap();
    let end = last.x + font.as_scaled(scale_for_em(&font, last.size.unwrap())).h_advance(font.glyph_id(last.ch));
    assert!((end - 469.0).abs() < 1.5, "「300」貼到框右緣：{end}");
    assert!((lay.glyphs[0].x - 260.0).abs() < 1.0, "標籤從框左緣起");
}

#[test]
fn digits_only_a_bit_taller_than_kanji_are_bigger_type() {
    // 裁示 58 實例：B0HFJBNHFL 圖 3「使用期限：製造日から3年」數字框 48、漢字 42（同字級時數字只有漢字的 0.82 高）
    let row = [g("期", 0, 0, 40, 42), g("限", 40, 0, 80, 42), g("製", 80, 0, 120, 42), g("造", 120, 0, 160, 42), g("日", 160, 0, 200, 40), g("3", 200, -3, 230, 45), g("年", 230, 0, 270, 44)];
    assert!(is_mixed(&row));
    // 同字級的數字（框只有漢字的 0.82）不算混排；小寫單位不拉低中位數
    let same = [g("直", 0, 0, 40, 42), g("径", 40, 0, 80, 42), g("約", 80, 0, 120, 42), g("5", 120, 4, 140, 38), g("cm", 140, 18, 180, 40)];
    assert!(!is_mixed(&same));
}

#[test]
fn split_digits_and_unit_letters_are_joined_before_matching() {
    // 裁示 58 實例：B0HFJBNHFL 圖 3 OCR「2」「2」「c」「m」各一框
    let row = [g("約", 0, 0, 42, 42), g("2", 44, -3, 70, 44), g("2", 72, -3, 98, 44), g("c", 100, 18, 118, 44), g("m", 120, 18, 146, 44)];
    let joined = join_ascii(&row);
    assert_eq!(joined.iter().map(|g| g.t.as_str()).collect::<Vec<_>>(), vec!["約", "22", "cm"]);
    assert_eq!(joined[1].rect, Rect { x0: 44, y0: -3, x1: 98, y1: 44 });
    let refs = assign(&units("約22cm"), &joined).unwrap();
    assert_eq!(refs[1].height(), 47, "「22」對到整組數字框");
    assert_eq!(refs[2].height(), 42, "小寫單位用一般字高");
}

/// 裁示 66：整行只有假名（「ブラック×シルバー」）時字級上限取假名字高的上五分位，
/// 小「ッ」與「ー」不把譯文的漢字縮小（B0DGLNL2H1 圖 12「黑×銀」）
#[test]
fn kana_only_line_caps_by_the_tall_kana() {
    let glyphs = vec![
        g("「", 477, 355, 492, 402),
        g("ブ", 497, 358, 539, 398),
        g("ラ", 547, 359, 579, 398),
        g("ッ", 593, 370, 618, 395),
        g("ク", 629, 360, 666, 397),
        g("シ", 723, 362, 764, 393),
        g("ル", 766, 361, 786, 389),
        g("バ", 787, 358, 835, 384),
        g("ー", 867, 375, 906, 380),
        g("」", 909, 355, 924, 402),
    ];
    // 假名字高排序後的上五分位是「ラ」39（中位數只有 31）
    assert!((glyph_cap(&glyphs) - 39.0 / INK_RATIO * 1.05).abs() < 0.01, "上限 {}", glyph_cap(&glyphs));
    // 有漢字時照舊用中位數
    let mut with_kanji = glyphs.clone();
    with_kanji.push(g("黒", 940, 358, 980, 398));
    assert!(glyph_cap(&with_kanji) < glyph_cap(&glyphs));
}
