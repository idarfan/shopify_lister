use super::*;
use image::Rgba;

const BG: Rgba<u8> = Rgba([213, 184, 125, 255]);

fn canvas(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_pixel(w, h, BG)
}

fn fill(img: &mut RgbaImage, r: Rect, c: [u8; 3]) {
    for y in r.y0..r.y1 {
        for x in r.x0..r.x1 {
            img.put_pixel(x as u32, y as u32, Rgba([c[0], c[1], c[2], 255]));
        }
    }
}

fn rect(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    Rect { x0, y0, x1, y1 }
}

#[test]
fn ocr_box_shifted_is_moved_back_onto_the_glyphs() {
    // 實測：OCR 框比字偏右下約 14 像素，字的左上被切掉
    let mut img = canvas(300, 200);
    fill(&mut img, rect(40, 60, 100, 120), [20, 20, 20]);
    fill(&mut img, rect(110, 60, 170, 120), [20, 20, 20]);
    let got = refine_line(&img, &rect(54, 72, 184, 132));
    assert_eq!(got, rect(40, 60, 170, 120));
}

#[test]
fn trailing_period_next_to_the_box_is_included() {
    let mut img = canvas(300, 200);
    fill(&mut img, rect(40, 60, 100, 120), [20, 20, 20]);
    fill(&mut img, rect(115, 108, 125, 118), [20, 20, 20]); // 「。」在 OCR 框外
    let got = refine_line(&img, &rect(40, 60, 100, 120));
    assert_eq!(got.x1, 125);
}

#[test]
fn big_object_reaching_the_search_edge_is_only_taken_inside_the_box() {
    // 跨過整個搜尋區的深色橫線（背景物件），不可把框撐大到整條線
    let mut img = canvas(400, 200);
    fill(&mut img, rect(150, 60, 210, 120), [20, 20, 20]);
    fill(&mut img, rect(0, 118, 400, 122), [20, 20, 20]);
    let got = refine_line(&img, &rect(150, 60, 210, 120));
    assert!(got.x0 >= 150 - 5 && got.x1 <= 210 + 5, "{:?}", got);
}

#[test]
fn box_without_strokes_is_kept_as_is() {
    let img = canvas(200, 200);
    let r = rect(50, 50, 120, 90);
    assert_eq!(refine_line(&img, &r), r);
}

#[test]
fn region_is_split_into_rows_and_faint_decoration_is_left_out() {
    // 白色大標兩行，下面有一條淡色裝飾線（實例：標題下的筆刷線）
    let mut img = canvas(600, 400);
    fill(&mut img, rect(100, 80, 500, 160), [255, 255, 255]);
    fill(&mut img, rect(120, 190, 480, 260), [255, 255, 255]);
    fill(&mut img, rect(90, 270, 520, 280), [236, 222, 190]);
    let rows = rows_in_region(&img, &rect(80, 60, 530, 290));
    assert_eq!(rows, vec![rect(100, 80, 500, 160), rect(120, 190, 480, 260)]);
}

#[test]
fn region_outside_the_image_gives_nothing() {
    let img = canvas(100, 100);
    assert!(rows_in_region(&img, &rect(300, 300, 400, 400)).is_empty());
}

#[test]
fn shifted_box_does_not_swallow_the_next_line() {
    // OCR 框往下偏，蓋到下一行字的頂端：下一行的字不可算進來
    let mut img = canvas(300, 300);
    fill(&mut img, rect(40, 60, 100, 118), [20, 20, 20]);
    fill(&mut img, rect(40, 140, 100, 198), [20, 20, 20]);
    let got = refine_line(&img, &rect(50, 72, 110, 138));
    assert_eq!(got, rect(40, 60, 100, 118));
}

#[test]
fn same_color_panel_touching_the_box_does_not_grow_it() {
    // 綠字標題貼著綠色照片：照片只取框內部分，框不可往外長
    let mut img = canvas(400, 300);
    fill(&mut img, rect(0, 0, 400, 100), [100, 140, 30]);
    fill(&mut img, rect(150, 104, 250, 160), [100, 140, 30]);
    let got = refine_line(&img, &rect(150, 104, 250, 160));
    assert_eq!(got, rect(150, 104, 250, 160));
}

#[test]
fn big_title_keeps_the_brush_line_and_the_rule_below() {
    // 實例：白色大標（字高 ≥ 80）壓在米色筆刷線上，下方另有一條同字色的分隔線
    use crate::retext::{erase, typeset::Align, Face, Group};
    let mut img = canvas(800, 300);
    fill(&mut img, rect(20, 150, 780, 158), [243, 224, 182]); // 筆刷線，穿過字底
    for x0 in [100, 300, 500] {
        fill(&mut img, rect(x0, 60, x0 + 150, 160), [255, 255, 255]); // 三個字，字間有空隙
    }
    fill(&mut img, rect(20, 178, 780, 181), [255, 255, 255]); // 框外的同色線
    let g = Group { boxes: vec![rect(100, 60, 650, 160)], zh: "x".into(), align: Align::Center, face: Face::Serif, light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: false, region: false, pieces: vec![], box_colors: vec![], keep: vec![], glyphs: vec![], unchanged: false, slant: None, run: None, second_color: None, ink_height: None, ink_center: None };
    let (_, bg, _) = erase(&img, &[g]);
    let px = |x: u32, y: u32| bg.get_pixel(x, y).0;
    assert_eq!(px(375, 100)[..3], [213, 184, 125], "字擦掉補成背景");
    assert_eq!(px(50, 154)[..3], [243, 224, 182], "字框外的筆刷線不動");
    let under = px(375, 154);
    assert!(under[0] > 230 && under[2] > 170, "字底下的筆刷線接起來：{:?}", under);
    assert_eq!(px(400, 179)[..3], [255, 255, 255], "框外同色線保留");
}

#[test]
fn unchanged_translation_leaves_the_original_pixels() {
    // 譯文跟原文一樣（例：「1袋90kcal以下」）：不擦、背景原封不動
    use crate::retext::{erase, typeset::Align, Face, Group};
    let mut img = canvas(400, 200);
    fill(&mut img, rect(100, 60, 250, 160), [255, 255, 255]);
    let g = Group { boxes: vec![rect(100, 60, 250, 160)], zh: "x".into(), align: Align::Center, face: Face::Serif, light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: false, region: false, pieces: vec![], box_colors: vec![], keep: vec![], glyphs: vec![], unchanged: true, slant: None, run: None, second_color: None, ink_height: None, ink_center: None };
    let (mask, bg, _) = erase(&img, &[g]);
    assert!(mask.pixels().all(|p| p.0[0] == 0), "沒有要擦的像素");
    assert_eq!(bg.get_pixel(150, 100).0, img.get_pixel(150, 100).0, "原字保留");
}

#[test]
fn plate_around_the_text_is_not_taken_as_the_text() {
    // 實例：B0DGLNL2H1 圖 17 粉紅底牌上的白字「イタチ・PBT」，底牌比字框四邊都大
    let mut img = RgbaImage::from_pixel(300, 300, Rgba([235, 233, 236, 255]));
    fill(&mut img, rect(109, 47, 274, 94), [230, 166, 166]);
    for x0 in [118, 150, 182, 214] {
        fill(&mut img, rect(x0, 58, x0 + 4, 82), [255, 255, 255]);
        fill(&mut img, rect(x0, 68, x0 + 22, 72), [255, 255, 255]);
    }
    let ocr = rect(113, 52, 261, 85);
    assert_eq!(refine_line(&img, &ocr), ocr);
}

#[test]
fn tight_paragraph_lines_do_not_grow_past_the_middle_between_lines() {
    // 實例：B0DGLNL2H1 圖 7 行距很密的段落，校正後的框吃進上下行（716～739、739～763、763～788）
    let ocr = rect(127, 739, 622, 763);
    let others = [rect(54, 716, 925, 739), rect(121, 763, 843, 788)];
    assert_eq!(clip_to_neighbours(rect(110, 721, 622, 780), &ocr, &others), rect(110, 739, 622, 763));
    // 已被撐大、互相重疊的舊框（DB 存的）也切回中線
    let old = rect(127, 732, 622, 769);
    let old_others = [rect(55, 717, 925, 746), rect(122, 756, 843, 787)];
    assert_eq!(clip_to_neighbours(rect(110, 721, 622, 780), &old, &old_others), rect(110, 739, 622, 763));
}

#[test]
fn far_away_lines_do_not_clip() {
    let ocr = rect(100, 100, 400, 130);
    assert_eq!(clip_to_neighbours(rect(95, 95, 405, 136), &ocr, &[rect(100, 300, 400, 330), rect(500, 0, 600, 90)]), rect(95, 95, 405, 136));
}

#[test]
fn mixed_color_line_keeps_the_orange_tail() {
    // 實例：深綠底規格清單「使用溫度範圍：-30°C～+45°C」白標籤＋橘數字，
    // 只認白字時框截短在標籤尾，橘數字整段留在圖上跟新字重疊
    use crate::retext::{erase, refine, typeset::Align, Face, Group};
    let mut img = RgbaImage::from_pixel(400, 100, Rgba([8, 32, 24, 255]));
    for x0 in [20, 55, 90] {
        fill(&mut img, rect(x0, 35, x0 + 8, 65), [240, 240, 235]);
        fill(&mut img, rect(x0, 45, x0 + 28, 52), [240, 240, 235]);
    }
    for x0 in [180, 215, 250] {
        fill(&mut img, rect(x0, 32, x0 + 9, 68), [245, 130, 20]);
        fill(&mut img, rect(x0, 42, x0 + 28, 50), [245, 130, 20]);
    }
    fill(&mut img, rect(15, 80, 320, 82), [150, 90, 40]); // 分隔線
    let g = Group { boxes: vec![rect(20, 32, 285, 68)], zh: "x".into(), align: Align::Left, face: Face::Sans, light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: false, region: false, pieces: vec![], box_colors: vec![], keep: vec![], glyphs: vec![], unchanged: false, slant: None, run: None, second_color: None, ink_height: None, ink_center: None };
    let refined = refine(&img, &[g]);
    assert!(refined[0].boxes[0].x1 >= 278, "框要蓋到橘數字尾：{:?}", refined[0].boxes);
    let (_, bg, _) = erase(&img, &refined);
    let orange = bg.pixels().filter(|p| p.0[0] > 180 && p.0[1] > 70 && p.0[1] < 190 && p.0[2] < 90).count();
    assert_eq!(orange, 0, "橘數字擦乾淨");
    assert_eq!(bg.get_pixel(200, 81).0[..3], [150, 90, 40], "分隔線保留");
}

#[test]
fn big_mixed_title_erases_both_colors_and_keeps_the_brush_line() {
    // 實例：圖13 大標「野生動物（橘）への備えに（白）」、圖11「収納が（白）簡単（橘）」：
    // 大字路徑把第二種字色當裝飾保護，橘字殘影跟新字重疊
    use crate::retext::{erase, typeset::Align, Face, Group};
    let mut img = RgbaImage::from_pixel(700, 260, Rgba([10, 30, 22, 255]));
    fill(&mut img, rect(20, 190, 680, 198), [200, 180, 140]); // 米色筆刷線
    for x0 in [40, 140, 240] {
        fill(&mut img, rect(x0, 50, x0 + 18, 170), [245, 130, 20]);
        fill(&mut img, rect(x0, 90, x0 + 80, 112), [245, 130, 20]);
    }
    for x0 in [380, 480, 580] {
        fill(&mut img, rect(x0, 50, x0 + 18, 170), [245, 245, 240]);
        fill(&mut img, rect(x0, 90, x0 + 80, 112), [245, 245, 240]);
    }
    let g = Group { boxes: vec![rect(40, 50, 660, 170)], zh: "x".into(), align: Align::Left, face: Face::Sans, light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: true, region: false, pieces: vec![], box_colors: vec![], keep: vec![], glyphs: vec![], unchanged: false, slant: None, run: None, second_color: None, ink_height: None, ink_center: None };
    let (_, bg, _) = erase(&img, &[g]);
    assert!(bg.get_pixel(100, 130).0[0] < 80, "橘字擦掉：{:?}", bg.get_pixel(100, 130).0);
    assert!(bg.get_pixel(440, 130).0[0] < 80, "白字擦掉：{:?}", bg.get_pixel(440, 130).0);
    assert_eq!(bg.get_pixel(350, 194).0[..3], [200, 180, 140], "筆刷線保留");
}

#[test]
fn overlapping_big_box_does_not_restore_the_line_above() {
    // 實例：圖13「緊急時の（白）／対策をサポート（橘）」上下框重疊，
    // 下框的大字裝飾保護把上框已標記的白字改成保護，修補後原字放回
    use crate::retext::{erase, typeset::Align, Face, Group};
    let mut img = RgbaImage::from_pixel(500, 340, Rgba([12, 40, 26, 255]));
    for x0 in [150, 220, 290] {
        fill(&mut img, rect(x0, 40, x0 + 14, 90), [245, 245, 240]);
        fill(&mut img, rect(x0, 58, x0 + 56, 72), [245, 245, 240]);
    }
    for x0 in [150, 240, 330] {
        fill(&mut img, rect(x0, 110, x0 + 18, 230), [245, 130, 20]);
        fill(&mut img, rect(x0, 150, x0 + 72, 172), [245, 130, 20]);
    }
    let g = |b: Rect| Group { boxes: vec![b], zh: "x".into(), align: Align::Left, face: Face::Sans, light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: true, region: false, pieces: vec![], box_colors: vec![], keep: vec![], glyphs: vec![], unchanged: false, slant: None, run: None, second_color: None, ink_height: None, ink_center: None };
    let (_, bg, _) = erase(&img, &[g(rect(150, 40, 360, 90)), g(rect(150, 100, 420, 230))]);
    assert!(bg.get_pixel(180, 80).0[0] < 80, "上行白字擦掉：{:?}", bg.get_pixel(180, 80).0);
    assert!(bg.get_pixel(200, 200).0[0] < 80, "下行橘字擦掉：{:?}", bg.get_pixel(200, 200).0);
}

#[test]
fn band_ends_outside_the_ocr_box_are_covered() {
    // 實例：綠色色帶兩端原字殘影——OCR 框比文字窄，行首/行尾字在框外
    let mut img = RgbaImage::from_pixel(700, 160, Rgba([10, 40, 28, 255]));
    for x0 in [60, 130, 200, 270, 340, 410, 480, 550] {
        fill(&mut img, rect(x0, 60, x0 + 10, 100), [245, 245, 240]);
        fill(&mut img, rect(x0, 75, x0 + 44, 82), [245, 245, 240]);
    }
    // OCR 框只蓋中間（兩端各少一個字寬）
    let refined = refine_line(&img, &rect(115, 60, 565, 100));
    assert!(refined.x0 <= 65, "框要擴到行首字：{:?}", refined);
    assert!(refined.x1 >= 590, "框要擴到行尾字：{:?}", refined);
}

#[test]
fn neighbour_above_does_not_clip_the_title_left_edge() {
    // 實例：大標「驅熊噴霧」左緣被切——上一行段框與大標頂端重疊時被誤判同列裁切
    let ocr = rect(60, 100, 560, 190);
    let above = rect(40, 55, 300, 125);
    let got = clip_to_neighbours(rect(45, 100, 560, 190), &ocr, &[above]);
    assert_eq!(got.x0, 45, "左緣不可被上一行裁掉");
}

#[test]
fn tiny_noise_rows_in_a_region_are_dropped() {
    // 裁示 56 實例：B0HFJBNHFL 圖 7「配合」，字列下方多出幾個像素高的雜訊
    let mut img = canvas(600, 400);
    fill(&mut img, rect(100, 60, 400, 228), [255, 255, 255]);
    fill(&mut img, rect(390, 238, 400, 253), [255, 255, 255]);
    let rows = rows_in_region(&img, &rect(90, 50, 410, 260));
    assert_eq!(rows, vec![rect(100, 60, 400, 228)]);
}
