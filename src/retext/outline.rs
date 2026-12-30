//! P7j：外框字（獎牌的紅字包白邊）。原圖的字有外框時，新字照樣先畫一圈外框色再畫字色
use super::typeset::{scale_for_em, Layout};
use ab_glyph::{Font, FontRef};
use image::{Rgba, RgbaImage};

/// 外框字：外框色與擦掉的整個範圍（字身、外框、陰影、下面的小字；照片修補補這一塊）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outline {
    pub color: [u8; 3],
    pub area: super::mask::Rect,
    /// 新字排的範圍：原字身（紅字）那幾列；上面別段的小字、下面另一色的小字不算
    pub text: super::mask::Rect,
    /// 原字身的行數（字級＝`text` 高÷行數）
    pub lines: usize,
}

/// 外框寬＝字級的這個比例（與嚴格擦字量外框的寬度一致）
pub const WIDTH: f32 = 0.12;

/// 字的覆蓋率圖（0–1），大小與圖層相同
fn coverage(w: u32, h: u32, font: &FontRef, layout: &Layout) -> Vec<f32> {
    let mut cov = vec![0.0_f32; (w * h) as usize];
    for g in &layout.glyphs {
        let glyph = font.glyph_id(g.ch).with_scale_and_position(scale_for_em(font, g.size.unwrap_or(layout.px)), ab_glyph::point(g.x, g.baseline));
        let Some(outlined) = font.outline_glyph(glyph) else {
            continue;
        };
        let b = outlined.px_bounds();
        outlined.draw(|gx, gy, c| {
            let (x, y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
            if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 {
                let k = (y as u32 * w + x as u32) as usize;
                cov[k] = cov[k].max(c.clamp(0.0, 1.0));
            }
        });
    }
    cov
}

/// 外框：字覆蓋率往外擴 `r` 像素（圓形），邊緣一像素柔化
fn dilate(cov: &[f32], w: u32, h: u32, r: f32) -> Vec<f32> {
    let ri = r.ceil() as i32 + 1;
    let mut out = vec![0.0_f32; cov.len()];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let c = cov[(y as u32 * w + x as u32) as usize];
            if c <= 0.0 {
                continue;
            }
            for dy in -ri..=ri {
                for dx in -ri..=ri {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let edge = (r + 1.0 - ((dx * dx + dy * dy) as f32).sqrt()).clamp(0.0, 1.0);
                    let k = (ny as u32 * w + nx as u32) as usize;
                    out[k] = out[k].max(c * edge);
                }
            }
        }
    }
    out
}

/// 畫外框字：外框色在下、字色在上（字的邊緣跟外框色混）
pub fn draw(layer: &mut RgbaImage, font: &FontRef, layout: &Layout, color: [u8; 3], outline: [u8; 3]) {
    let (w, h) = layer.dimensions();
    let cov = coverage(w, h, font, layout);
    let ring = dilate(&cov, w, h, (layout.px * WIDTH).max(1.0));
    for (k, (&c, &o)) in cov.iter().zip(&ring).enumerate() {
        let alpha = c.max(o);
        if alpha <= 0.0 {
            continue;
        }
        let (x, y) = (k as u32 % w, k as u32 / w);
        let t = if alpha > 0.0 { c / alpha } else { 0.0 };
        let mix: [u8; 3] = std::array::from_fn(|i| (outline[i] as f32 + (color[i] as f32 - outline[i] as f32) * t).round() as u8);
        let a = (alpha * 255.0).round() as u8;
        let px = layer.get_pixel_mut(x, y);
        if a >= px.0[3] {
            *px = Rgba([mix[0], mix[1], mix[2], a]);
        }
    }
}

#[cfg(test)]
#[path = "outline_tests.rs"]
mod tests;
