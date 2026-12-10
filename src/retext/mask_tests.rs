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
