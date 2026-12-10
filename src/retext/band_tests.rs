//! 裁示 44：直書判斷、閱讀順序、圖下白底區。

use super::*;
use std::path::Path;

fn rect(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    Rect { x0, y0, x1, y1 }
}

#[test]
fn tall_ocr_columns_are_vertical_but_lines_and_big_titles_are_not() {
    // 實測 B0DGLNL2H1 圖 4：直欄約 23×400
    assert!(tall_boxes(&[rect(912, 68, 935, 466), rect(877, 69, 898, 194)]));
    assert!(!tall_boxes(&[rect(43, 822, 541, 877)]), "橫書一行");
    assert!(!tall_boxes(&[rect(100, 100, 130, 150)]), "太短（單字、符號）");
    assert!(!tall_boxes(&[]));
    assert!(!tall_boxes(&[rect(912, 68, 935, 466), rect(43, 822, 541, 877)]), "要每個框都是直的");
}

#[test]
fn old_widened_columns_are_detected_by_overlap() {
    // 實測舊資料：上次換字把直欄橫向撐寬，但上下範圍仍並排重疊
    let old = [rect(716, 68, 934, 465), rect(816, 68, 934, 195), rect(769, 229, 933, 465), rect(642, 68, 934, 466)];
    assert!(side_by_side_columns(&old));
    let paragraph = [rect(40, 100, 900, 140), rect(40, 150, 900, 190), rect(40, 200, 600, 240)];
    assert!(!side_by_side_columns(&paragraph), "橫書段落各行上下排");
    assert!(!side_by_side_columns(&[rect(40, 100, 900, 300)]), "只有一個框不算");
    let big_titles = [rect(40, 100, 400, 150), rect(500, 100, 900, 150)];
    assert!(!side_by_side_columns(&big_titles), "框不夠高（< 60）");
}

#[test]
fn reading_order_is_right_to_left_then_top_down() {
    let e = |t: &str, right: i32, top: i32| Entry { text: t.into(), heading: false, right, top };
    let ordered = reading_order(&[e("左", 300, 50), e("右下", 900, 400), e("右上", 900, 50)]);
    let texts: Vec<&str> = ordered.iter().map(|x| x.text.as_str()).collect();
    assert_eq!(texts, ["右上", "右下", "左"]);
    assert_eq!(Entry::new("x", true, &[rect(10, 50, 20, 90), rect(30, 40, 40, 80)]), Entry { text: "x".into(), heading: true, right: 40, top: 40 });
}

fn fonts() -> Fonts {
    Fonts::load(Path::new(super::super::FONT_DIR)).expect("assets/fonts 要先下載（tools/fetch_fonts.sh）")
}

fn white_rows(img: &RgbaImage, from: u32) -> bool {
    (from..img.height()).all(|y| (0..img.width()).all(|x| img.get_pixel(x, y).0 == [255, 255, 255, 255]))
}

#[test]
fn band_is_same_width_below_image_and_grows_with_text() {
    let fonts = fonts();
    let img = RgbaImage::from_pixel(600, 400, Rgba([200, 30, 30, 255]));
    assert_eq!(append(&img, &[], &fonts).unwrap(), img, "沒有直書＝原圖照回");
    let short = append(&img, &[Entry::new("觸感柔軟。", false, &[])], &fonts).unwrap();
    let long_text = "肌膚接觸的刷毛蓬鬆柔軟，根部有適度彈性、好用。".repeat(6);
    let long = append(&img, &[Entry::new("熊野筆", true, &[]), Entry::new(&long_text, false, &[])], &fonts).unwrap();
    assert_eq!((short.width(), long.width()), (600, 600), "與圖等寬");
    assert!(short.height() > 400 && long.height() > short.height() + 60, "高度依字數：{} vs {}", short.height(), long.height());
    let top_unchanged = (0..400).all(|y| (0..600).all(|x| short.get_pixel(x, y).0 == [200, 30, 30, 255]));
    assert!(top_unchanged, "原圖部分不動");
    let band = (400..short.height()).flat_map(|y| (0..600).map(move |x| (x, y)));
    let dark = band.filter(|(x, y)| short.get_pixel(*x, *y).0[0] < 100).count();
    assert!(dark > 50, "白底區有黑字：{}", dark);
    assert!(!white_rows(&short, 400), "白底區不是全白");
    let left_margin_clear = (400..short.height()).all(|y| (0..25).all(|x| short.get_pixel(x, y).0 == [255, 255, 255, 255]));
    assert!(left_margin_clear, "左邊留白");
}

#[test]
fn heading_is_bigger_than_body() {
    let fonts = fonts();
    let img = RgbaImage::from_pixel(600, 100, Rgba([255, 255, 255, 255]));
    let body = append(&img, &[Entry::new("熊野筆", false, &[])], &fonts).unwrap();
    let heading = append(&img, &[Entry::new("熊野筆", true, &[])], &fonts).unwrap();
    assert!(heading.height() > body.height(), "標題字大一級：{} vs {}", heading.height(), body.height());
}
