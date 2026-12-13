use super::*;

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

const GREY: [u8; 3] = [235, 233, 236];
const PINK: [u8; 3] = [230, 166, 166];

/// 圖 17 的樣子：灰底上的粉紅底牌，底牌上白字；底牌只比字框大 4～13 像素
fn plate_image() -> RgbaImage {
    let mut img = RgbaImage::from_pixel(300, 300, Rgba([GREY[0], GREY[1], GREY[2], 255]));
    fill(&mut img, rect(109, 47, 274, 94), PINK);
    for x0 in [118, 150, 182, 214] {
        fill(&mut img, rect(x0, 58, x0 + 4, 82), [255, 255, 255]);
        fill(&mut img, rect(x0, 68, x0 + 22, 72), [255, 255, 255]);
    }
    img
}

#[test]
fn white_text_on_a_small_plate_keeps_the_plate() {
    let img = plate_image();
    let ocr = rect(113, 52, 261, 85);
    let mut mask = GrayImage::new(300, 300);
    let got = mark_text_sized(&img, &ocr, PAD, ocr.height(), &mut mask);
    assert_eq!(got.text_color, [255, 255, 255], "字色是白字，不是底牌");
    assert_eq!(got.background, PINK);
    assert_eq!(mask.get_pixel(240, 80).0[0], 0, "底牌（字以外）不可擦");
    assert_eq!(mask.get_pixel(120, 70).0[0], 255, "白字要擦");
}

#[test]
fn ordinary_text_still_uses_the_outer_ring() {
    let mut img = RgbaImage::from_pixel(300, 300, Rgba([GREY[0], GREY[1], GREY[2], 255]));
    fill(&mut img, rect(118, 58, 122, 82), [20, 20, 20]);
    fill(&mut img, rect(118, 68, 140, 72), [20, 20, 20]);
    let mut mask = GrayImage::new(300, 300);
    let got = mark_text_sized(&img, &rect(116, 56, 142, 84), PAD, 28, &mut mask);
    assert_eq!(got.background, GREY);
    assert_eq!(got.text_color, [20, 20, 20]);
}

#[test]
fn white_text_on_an_orange_band_keeps_the_band() {
    // 實例：圖11 橘色標籤帶「バックパックに装着」貼著照片，
    // 外圈取樣被照片污染時整條色帶被當筆畫擦掉；框內主色是橘色，應認定為底牌背景
    let mut img = RgbaImage::from_pixel(500, 200, Rgba([120, 140, 160, 255])); // 照片底
    fill(&mut img, rect(200, 60, 500, 110), [232, 116, 24]); // 橘標籤帶（延伸到圖邊）
    for x0 in [260, 310, 360, 410] {
        fill(&mut img, rect(x0, 72, x0 + 6, 98), [255, 255, 255]);
        fill(&mut img, rect(x0, 80, x0 + 34, 86), [255, 255, 255]);
    }
    let ocr = rect(255, 68, 455, 102);
    let mut mask = GrayImage::new(500, 200);
    let got = mark_text_sized(&img, &ocr, PAD, ocr.height(), &mut mask);
    assert_eq!(got.background, [232, 116, 24], "背景是橘色帶");
    assert_eq!(mask.get_pixel(480, 85).0[0], 0, "色帶（字以外）不可擦");
    assert_eq!(mask.get_pixel(263, 85).0[0], 255, "白字要擦");
}

#[test]
fn grey_antialiased_strokes_are_erased_not_smeared() {
    // 深底小字：筆畫核心白、邊緣灰（色差 60～120），Otsu 門檻定太高時灰筆畫留下來被修補抹糊
    let mut img = RgbaImage::from_pixel(400, 120, Rgba([8, 32, 24, 255]));
    for x0 in [40, 90, 140] {
        fill(&mut img, rect(x0, 40, x0 + 20, 80), [105, 108, 105]); // 灰筆畫
        fill(&mut img, rect(x0 + 6, 40, x0 + 12, 80), [245, 245, 240]); // 白核心
    }
    let mut mask = GrayImage::new(400, 120);
    mark_text_sized(&img, &rect(40, 40, 165, 80), PAD, 40, &mut mask);
    assert_eq!(mask.get_pixel(43, 60).0[0], 255, "灰筆畫要擦");
}
