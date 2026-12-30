use super::*;
use image::Rgba;

#[test]
fn split_keeps_number_and_unit_together() {
    let (a, b) = split_text("上市前已有2115人預約的超人氣商品", 0.4);
    assert_eq!(a, "上市前已有2115人");
    assert_eq!(b, "預約的超人氣商品");
}

#[test]
fn split_without_number_is_proportional() {
    let (a, b) = split_text("一二三四五六七八九十", 0.3);
    assert_eq!((a.as_str(), b.as_str()), ("一二三", "四五六七八九十"));
}

#[test]
fn split_never_leaves_a_side_empty() {
    assert_eq!(split_text("一二三", 0.0).0, "一");
    assert_eq!(split_text("一二三", 1.0).1, "三");
}

/// 金底（200,160,60）上：上面兩行紅字、下面兩行黑字
fn medal() -> RgbaImage {
    let mut img = RgbaImage::from_pixel(120, 120, Rgba([200, 160, 60, 255]));
    let mut fill = |y0: u32, y1: u32, c: [u8; 3]| {
        for y in y0..y1 {
            for x in (10..110).filter(|x| x % 6 < 4) {
                img.put_pixel(x, y, Rgba([c[0], c[1], c[2], 255]));
            }
        }
    };
    fill(10, 35, [220, 60, 25]);
    fill(40, 65, [220, 60, 25]);
    fill(75, 87, [10, 8, 5]);
    fill(91, 103, [10, 8, 5]);
    img
}

#[test]
fn finds_dark_lower_block_under_red_text() {
    let img = medal();
    let area = Rect { x0: 0, y0: 0, x1: 120, y1: 120 };
    let (upper, up_lines, lower) = split_area(&img, &area, [220, 60, 25]);
    assert_eq!((upper.y0, upper.y1), (10, 65));
    assert_eq!(up_lines, 2);
    let lower = lower.expect("下面黑字");
    assert_eq!((lower.rect.y0, lower.rect.y1), (75, 103));
    // 每行墨跡寬約 100、行高 12–25：上面 2 行約 8 字、下面 2 行約 16 字
    assert!((lower.upper_em - 8.0).abs() < 1.0, "{}", lower.upper_em);
    assert!((lower.em - 16.0).abs() < 1.5, "{}", lower.em);
    assert!(lower.color.iter().all(|&c| c < 30));
}

#[test]
fn red_only_has_no_lower_block() {
    let mut img = medal();
    for y in 70..120 {
        for x in 0..120 {
            img.put_pixel(x, y, Rgba([200, 160, 60, 255]));
        }
    }
    let (_, _, lower) = split_area(&img, &Rect { x0: 0, y0: 0, x1: 120, y1: 120 }, [220, 60, 25]);
    assert!(lower.is_none());
}

fn font() -> ab_glyph::FontRef<'static> {
    ab_glyph::FontRef::try_from_slice(include_bytes!("../../assets/fonts/NotoSansTC-Bold.otf")).unwrap()
}

#[test]
fn fit_rows_shrinks_to_width_and_keeps_numbers_together() {
    let f = font();
    // 2 行、每行高 50、寬只有 120：照行高排「突破10」一行放不下，要縮字；「10」不能拆到兩行
    let rect = Rect { x0: 0, y0: 0, x1: 120, y1: 100 };
    let l = fit_rows(&f, "突破10萬個", &rect, 2).expect("縮字後放得下");
    assert!(l.px < 50.0, "沒縮字 {}", l.px);
    assert!(!splits_number(&l));
    use ab_glyph::{Font, ScaleFont};
    let scaled = f.as_scaled(super::super::typeset::scale_for_em(&f, l.px));
    let right = l.glyphs.iter().map(|g| g.x + scaled.h_advance(f.glyph_id(g.ch))).fold(0.0_f32, f32::max);
    assert!(right <= 121.0, "超出範圍 {right}");
}

#[test]
fn splits_number_detects_digits_on_two_lines() {
    use super::super::typeset::{Layout, Placed};
    let g = |ch, baseline| Placed { ch, x: 0.0, baseline, size: None };
    let split = Layout { px: 10.0, glyphs: vec![g('破', 10.0), g('1', 10.0), g('0', 20.0)], lines_used: 2 };
    let kept = Layout { px: 10.0, glyphs: vec![g('破', 10.0), g('1', 20.0), g('0', 20.0)], lines_used: 2 };
    assert!(splits_number(&split));
    assert!(!splits_number(&kept));
}

#[test]
fn orphan_before_number_detects_one_char_ahead_of_digits() {
    use super::super::typeset::{Layout, Placed};
    let g = |ch, baseline| Placed { ch, x: 0.0, baseline, size: None };
    // 「上市前已／有2115人」：第二行數字前只有一個「有」
    let bad = Layout { px: 10.0, glyphs: vec![g('已', 10.0), g('有', 20.0), g('2', 20.0), g('人', 20.0)], lines_used: 2 };
    let good = Layout { px: 10.0, glyphs: vec![g('已', 10.0), g('有', 10.0), g('2', 20.0), g('人', 20.0)], lines_used: 2 };
    assert!(orphan_before_number(&bad));
    assert!(!orphan_before_number(&good));
}

#[test]
fn fit_rows_breaks_before_number_instead_of_leaving_one_char() {
    let f = font();
    // 2 行、寬只容 4 個字：照行高排會斷成「上市前已／有2115人」，要縮字改成「上市前已有／2115人」
    let rect = Rect { x0: 0, y0: 0, x1: 200, y1: 100 };
    let l = fit_rows(&f, "上市前已有2115人", &rect, 2).expect("放得下");
    assert!(!orphan_before_number(&l));
    let first = l.glyphs[0].baseline;
    let line1: String = l.glyphs.iter().filter(|g| g.baseline == first).map(|g| g.ch).collect();
    assert_eq!(line1, "上市前已有");
}

#[test]
fn each_line_uses_its_own_largest_size() {
    let f = font();
    let rect = Rect { x0: 0, y0: 0, x1: 200, y1: 100 };
    let joint = fit_rows(&f, "上市前已有2115人", &rect, 2).expect("放得下");
    let lines = per_line(&f, &joint, &rect, 2);
    assert_eq!(lines.len(), 2);
    let text = |l: &super::super::typeset::Layout| l.glyphs.iter().map(|g| g.ch).collect::<String>();
    assert_eq!(text(&lines[0]), "上市前已有");
    assert_eq!(text(&lines[1]), "2115人");
    // 「2115人」比「上市前已有」短，字級要比整段共用的大
    assert!(lines[1].px > joint.px * 1.1, "{} vs {}", lines[1].px, joint.px);
    assert!(lines[1].px <= 50.0);
}
