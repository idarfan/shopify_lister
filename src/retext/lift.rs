//! 裁示 66：收尾括號（「」」）的底橫筆壓在標題下的筆刷線上，跟線黏成一條（B084DRZ4JQ 圖 6）。
//! 括號底下有裝飾線（受保護或接回的筆刷線，`Colors::decorations` 的 255）時，只把括號往上移到線上方，最多移字級的 LIFT_MAX 倍。

use super::typeset::{scale_for_em, Layout, Placed};
use ab_glyph::{Font, FontRef};
use image::GrayImage;

const CLOSING: &str = "」』】）〕";
/// 最多往上移字級的這個倍數
const LIFT_MAX: f32 = 0.15;
/// 括號底與裝飾線之間留的空隙（像素）
const LIFT_GAP: i32 = 2;
/// 裝飾線像素的值
pub const DECO: u8 = 255;
/// 一列裡至少這麼多個裝飾線像素才算線
const LINE_PIXELS: usize = 3;

/// 括號墨跡的範圍（x0, y_mid, x1, y_bottom）
fn ink_box(font: &FontRef, g: &Placed, px: f32) -> Option<(i32, i32, i32, i32)> {
    let scale = scale_for_em(font, g.size.unwrap_or(px));
    let glyph = font.glyph_id(g.ch).with_scale_and_position(scale, ab_glyph::point(g.x, g.baseline));
    let b = font.outline_glyph(glyph)?.px_bounds();
    Some((b.min.x as i32, ((b.min.y + b.max.y) / 2.0) as i32, b.max.x as i32, b.max.y as i32))
}

/// 括號下半部（到底緣下方 LIFT_GAP）最上面一列裝飾線
fn deco_top(mask: &GrayImage, (x0, mid, x1, bottom): (i32, i32, i32, i32)) -> Option<i32> {
    let (w, h) = (mask.width() as i32, mask.height() as i32);
    (mid.max(0)..(bottom + LIFT_GAP + 1).min(h)).find(|y| {
        (x0.max(0)..x1.min(w))
            .filter(|x| mask.get_pixel(*x as u32, *y as u32).0[0] == DECO)
            .count()
            >= LINE_PIXELS
    })
}

/// 回傳收尾括號移到裝飾線上方的排版（沒有壓線的字不動）
pub fn above_decorations(font: &FontRef, layout: &Layout, mask: &GrayImage) -> Layout {
    let glyphs = layout
        .glyphs
        .iter()
        .map(|g| {
            if !CLOSING.contains(g.ch) {
                return g.clone();
            }
            let Some(ink) = ink_box(font, g, layout.px) else {
                return g.clone();
            };
            let Some(top) = deco_top(mask, ink) else {
                return g.clone();
            };
            let need = (ink.3 + LIFT_GAP - top).max(0) as f32;
            let lift = need.min(LIFT_MAX * g.size.unwrap_or(layout.px));
            Placed { baseline: g.baseline - lift, ..g.clone() }
        })
        .collect();
    Layout { glyphs, ..layout.clone() }
}

#[cfg(test)]
#[path = "lift_tests.rs"]
mod tests;
