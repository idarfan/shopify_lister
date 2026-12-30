//! 裁示 59：數字後面 OCR 沒認出的單位（「内容量：300ml」的「ml」，Claude 給的原文也沒有）。
//! 以前保留原位、數字貼過去（ValueEnd），譯文標籤比原文短時，標籤和數字中間空一大段（B0HFJBNHFL 圖 3、10「容量:　　300ml」）。
//! 現在單位跟著擦掉，整列照一般靠左排，再把原圖單位的筆畫（擦字遮罩範圍）搬到畫好的數字後面：
//! 位移＝畫好的字最右邊 − 原本數字的右緣（單位框左緣 − GAP），單位和數字的間距跟原圖一樣。

use super::mask::Rect;
use super::Group;
use image::{GrayImage, Rgba, RgbaImage};

/// 單位框左緣和原本數字右緣的距離（跟 translate::image_retext 找單位時用的一樣）
const GAP: i32 = super::mask::PAD;

/// `area` 內畫上去的字（alpha > 0）最右邊的欄
fn drawn_right(layer: &RgbaImage, area: &Rect) -> Option<i32> {
    let (w, h) = (layer.width() as i32, layer.height() as i32);
    (area.x0.max(0)..area.x1.min(w))
        .rev()
        .find(|&x| (area.y0.max(0)..area.y1.min(h)).any(|y| layer.get_pixel(x as u32, y as u32).0[3] > 0))
}

/// 每個有單位要搬的段：畫好字之後，把原圖單位的筆畫貼到數字後面（排不下、不畫的段不搬，原字會整段貼回）
pub fn carry_units(layer: &mut RgbaImage, original: &RgbaImage, mask: &GrayImage, groups: &[Group], overflow: &[usize]) {
    for (i, g) in groups.iter().enumerate() {
        let (Some(unit), Some(text)) = (g.carry, g.boxes.first()) else { continue };
        if g.unchanged || overflow.contains(&i) {
            continue;
        }
        let rows = Rect { x0: text.x0, x1: unit.x1, y0: text.y0.min(unit.y0), y1: text.y1.max(unit.y1) };
        let Some(right) = drawn_right(layer, &rows) else { continue };
        // 原本數字的右緣：單位框是從數字右緣往右空 GAP 開始（框本身可能被延伸蓋到單位上，不能用框的右緣）
        paste(layer, original, mask, &unit, right + 1 - (unit.x0 - GAP));
    }
}

/// 原圖 `unit` 內被擦的像素（遮罩 > 0）往右移 `dx` 貼到字層
fn paste(layer: &mut RgbaImage, original: &RgbaImage, mask: &GrayImage, unit: &Rect, dx: i32) {
    let (w, h) = (layer.width() as i32, layer.height() as i32);
    for y in unit.y0.max(0)..unit.y1.min(h) {
        for x in unit.x0.max(0)..unit.x1.min(w) {
            let m = mask.get_pixel(x as u32, y as u32).0[0];
            let tx = x + dx;
            if m == 0 || tx < 0 || tx >= w {
                continue;
            }
            let [r, g, b, _] = original.get_pixel(x as u32, y as u32).0;
            layer.put_pixel(tx as u32, y as u32, Rgba([r, g, b, m]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_strokes_follow_the_drawn_number() {
        // 原圖：數字到 x=100，單位筆畫在 110～130；新排的字畫到 x=79（標籤變短）
        let original = RgbaImage::from_fn(200, 50, |x, _| if (110..130).contains(&x) { Rgba([250, 250, 250, 255]) } else { Rgba([10, 20, 10, 255]) });
        let mut mask = GrayImage::new(200, 50);
        (110..130).for_each(|x| (10..40).for_each(|y| mask.put_pixel(x, y, image::Luma([255]))));
        let mut layer = RgbaImage::new(200, 50);
        (20..80).for_each(|x| (10..40).for_each(|y| layer.put_pixel(x, y, Rgba([255, 120, 0, 255]))));
        let g = Group {
            // 框被延伸蓋到單位上（右緣 120），位移不可用框的右緣
            boxes: vec![Rect { x0: 10, y0: 5, x1: 120, y1: 45 }],
            zh: "容量:300".into(),
            align: crate::retext::typeset::Align::Left,
            face: crate::retext::Face::Sans,
            bold: false,
            region: false,
            pieces: vec![],
            box_colors: vec![],
            keep: vec![],
            glyphs: vec![],
            unchanged: false,
            slant: None,
            run: None,
            second_color: None, ink_height: None, ink_center: None, light: false, number_bold: false,
            carry: Some(Rect { x0: 100 + GAP, y0: 5, x1: 140, y1: 45 }), ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None,
        };
        carry_units(&mut layer, &original, &mask, &[g], &[]);
        // 位移 80－100＝－20：單位筆畫移到 90～110
        assert_eq!(layer.get_pixel(95, 20).0, [250, 250, 250, 255]);
        assert_eq!(layer.get_pixel(85, 20).0[3], 0, "單位前面維持原本的間距");
        assert_eq!(layer.get_pixel(120, 20).0[3], 0, "原位置不畫");
    }
}
