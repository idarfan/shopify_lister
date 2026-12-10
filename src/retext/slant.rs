//! 斜字（裁示 51）：原文整行是斜的（例：圓徽章裡逆時針斜 10 度的「オリジナルカード」）。
//! OCR 每個字的框是正的、位置是斜的：用字中心連線算角度；擦字逐字擦，畫字時沿同一角度斜著畫。

use super::mask::Rect;
use super::typeset::{self, Align};
use ab_glyph::FontRef;
use image::{Rgba, RgbaImage};

/// 斜到這個角度（度）以上才當斜字；以下照一般橫排（OCR 字框上下會差幾個像素：B0DGLNL2H1 圖 17 橫排的「イタチ・PBT」算出約 −4.6 度，真斜字約 −9 度）
pub const MIN_DEG: f32 = 6.0;
/// 超過這個角度不當斜字（可能是直書或亂抓的框）
pub const MAX_DEG: f32 = 45.0;
/// 至少幾個字才算得出角度
pub const MIN_GLYPHS: usize = 3;

fn center(r: &Rect) -> (f32, f32) {
    ((r.x0 + r.x1) as f32 / 2.0, (r.y0 + r.y1) as f32 / 2.0)
}

/// 字中心連線的角度（度；圖的 y 朝下，往右上斜是負值）；不是斜字回 None
pub fn detect(glyphs: &[Rect]) -> Option<f32> {
    if glyphs.len() < MIN_GLYPHS {
        return None;
    }
    let pts: Vec<(f32, f32)> = glyphs.iter().map(center).collect();
    let n = pts.len() as f32;
    let (mx, my) = (pts.iter().map(|p| p.0).sum::<f32>() / n, pts.iter().map(|p| p.1).sum::<f32>() / n);
    let sxx: f32 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    if sxx <= f32::EPSILON {
        return None;
    }
    let sxy: f32 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let deg = (sxy / sxx).atan().to_degrees();
    (deg.abs() >= MIN_DEG && deg.abs() <= MAX_DEG).then_some(deg)
}

/// 斜行的中心、長度（沿斜線）與字高
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub cx: f32,
    pub cy: f32,
    pub len: f32,
    pub height: f32,
}

/// 由逐字框算出斜行範圍：長度＝首字左緣到末字右緣（換算成沿斜線），字高＝字框長邊中位數扣掉斜放撐大的部分
pub fn frame(glyphs: &[Rect], deg: f32) -> Option<Frame> {
    let first = glyphs.first()?;
    let last = glyphs.last()?;
    let (cos, sin) = (deg.to_radians().cos(), deg.to_radians().sin().abs());
    let pts: Vec<(f32, f32)> = glyphs.iter().map(center).collect();
    let n = pts.len() as f32;
    let mut sides: Vec<i32> = glyphs.iter().map(|g| g.width().max(g.height())).collect();
    sides.sort();
    let height = sides[sides.len() / 2] as f32 / (cos + sin);
    Some(Frame {
        cx: pts.iter().map(|p| p.0).sum::<f32>() / n,
        cy: pts.iter().map(|p| p.1).sum::<f32>() / n,
        len: (last.x1 - first.x0) as f32 / cos,
        height,
    })
}

/// 沿角度畫一行字（置中）；放不下回 false（沒畫）
pub fn draw(layer: &mut RgbaImage, font: &FontRef, text: &str, glyphs: &[Rect], deg: f32, color: [u8; 3]) -> bool {
    let Some(f) = frame(glyphs, deg) else { return false };
    let margin = f.height.ceil() as i32;
    let (tw, th) = (f.len.ceil() as i32 + 2 * margin, f.height.ceil() as i32 + 2 * margin);
    let line = Rect { x0: margin, y0: margin, x1: margin + f.len.round() as i32, y1: margin + f.height.round() as i32 };
    let Some(layout) = typeset::layout(font, text, std::slice::from_ref(&line), Align::Center) else { return false };
    let mut flat = RgbaImage::new(tw.max(1) as u32, th.max(1) as u32);
    typeset::draw(&mut flat, font, &layout, color);
    paste_rotated(layer, &flat, (f.cx, f.cy), deg, color);
    true
}

/// 把正放的字圖轉 `deg` 度、中心對齊 (cx, cy) 貼上（反向取樣＋雙線性內插，不留洞）；已有的 alpha 取較大值
fn paste_rotated(layer: &mut RgbaImage, flat: &RgbaImage, c: (f32, f32), deg: f32, color: [u8; 3]) {
    let (lw, lh) = (layer.width() as i32, layer.height() as i32);
    let (fw, fh) = (flat.width() as f32, flat.height() as f32);
    let (cos, sin) = (deg.to_radians().cos(), deg.to_radians().sin());
    let reach = ((fw * fw + fh * fh).sqrt() / 2.0).ceil() as i32 + 1;
    for y in (c.1 as i32 - reach).max(0)..(c.1 as i32 + reach).min(lh) {
        for x in (c.0 as i32 - reach).max(0)..(c.0 as i32 + reach).min(lw) {
            let (rx, ry) = (x as f32 + 0.5 - c.0, y as f32 + 0.5 - c.1);
            let tx = rx * cos + ry * sin + fw / 2.0 - 0.5;
            let ty = -rx * sin + ry * cos + fh / 2.0 - 0.5;
            let a = sample_alpha(flat, tx, ty);
            if a == 0 {
                continue;
            }
            let px = layer.get_pixel_mut(x as u32, y as u32);
            if a > px.0[3] {
                *px = Rgba([color[0], color[1], color[2], a]);
            }
        }
    }
}

fn sample_alpha(img: &RgbaImage, x: f32, y: f32) -> u8 {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let (x0, y0) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let at = |xx: i32, yy: i32| -> f32 {
        if xx < 0 || yy < 0 || xx >= w || yy >= h {
            0.0
        } else {
            img.get_pixel(xx as u32, yy as u32).0[3] as f32
        }
    };
    let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1, y0) * fx;
    let bottom = at(x0, y0 + 1) * (1.0 - fx) + at(x0 + 1, y0 + 1) * fx;
    (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
#[path = "slant_tests.rs"]
mod tests;
