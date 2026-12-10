//! 中文排字（P6b）：把一組譯文依序排進原日文的行框，字高對齊原行高，放不下就逐步縮小；畫在透明的文字圖層上。

use super::mask::Rect;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::{Rgba, RgbaImage};

/// 日文字的墨跡高度約為字級的 0.88 倍（OCR 外框貼著墨跡）【未驗證：依 Noto CJK 字面框推估】
pub(super) const INK_RATIO: f32 = 0.88;
/// 放不下時每次縮小的比例與下限
pub(super) const SHRINK_STEP: f32 = 0.95;
pub(super) const MIN_SCALE: f32 = 0.6;
/// 兩端對齊時每個字間最多加寬（字級的倍數），超過就改靠左，避免字距散掉
const MAX_JUSTIFY_GAP: f32 = 0.25;
/// 不可放在行首的標點：允許超出行框這麼多（字級倍數）
const HANG: f32 = 0.6;
pub(super) const NO_LINE_START: &str = "，。、）」』：；！？％";

#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    Center,
    /// 單行時字距撐滿整個框（同一行分成兩色、兩段時用，讓後段位置不變）
    Justify,
}

/// 排好的一個字：字元、左上角 x、基線 y；size 是這個字自己的字級（大小字混排用，None＝用整組字級）
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub ch: char,
    pub x: f32,
    pub baseline: f32,
    pub size: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// 字級（一個全形字的寬，像素）
    pub px: f32,
    pub glyphs: Vec<Placed>,
    /// 用了幾個行框
    pub lines_used: usize,
}

/// 中日文字面框（em box）的中心在基線上方 0.38 em（Noto CJK：字面框 -0.12～0.88 em）
pub(super) const IDEO_CENTER: f32 = 0.38;

/// 讓一個 em（全形字寬）等於 `em` 像素的 PxScale（ab_glyph 的 PxScale 是上緣到下緣的總高）
pub fn scale_for_em(font: &FontRef, em: f32) -> PxScale {
    let units = font.units_per_em().unwrap_or(1000.0);
    PxScale::from(em * font.height_unscaled() / units)
}

fn median_height(boxes: &[Rect]) -> f32 {
    let mut hs: Vec<i32> = boxes.iter().map(Rect::height).collect();
    hs.sort();
    hs[hs.len() / 2] as f32
}

/// 依序把字放進各行框；放不下回 None
fn fill(font: &FontRef, px: f32, text: &str, boxes: &[Rect]) -> Option<Vec<Vec<(char, f32)>>> {
    let scaled = font.as_scaled(scale_for_em(font, px));
    let mut lines: Vec<Vec<(char, f32)>> = vec![Vec::new()];
    let mut width = 0.0;
    for ch in text.chars().filter(|c| *c != '\n') {
        let adv = scaled.h_advance(font.glyph_id(ch));
        let limit = boxes[lines.len() - 1].width() as f32;
        let hang = if NO_LINE_START.contains(ch) { HANG * px } else { 0.0 };
        if width + adv > limit + hang && !lines.last().is_some_and(Vec::is_empty) {
            if lines.len() == boxes.len() {
                return None;
            }
            // 避頭點：標點不放行首，連前一個字一起移到下一行
            let carried = if NO_LINE_START.contains(ch) && lines.last().is_some_and(|l| l.len() > 1) {
                lines.last_mut()?.pop()
            } else {
                None
            };
            lines.push(Vec::new());
            width = 0.0;
            if let Some((c, a)) = carried {
                lines.last_mut()?.push((c, a));
                width = a;
            }
        }
        lines.last_mut()?.push((ch, adv));
        width += adv;
    }
    Some(lines)
}

/// 排版：字級從原行高推算，放不下就縮小；回傳每個字的位置
pub fn layout(font: &FontRef, text: &str, boxes: &[Rect], align: Align) -> Option<Layout> {
    layout_capped(font, text, boxes, align, f32::INFINITY)
}

/// 同 `layout`，但字級不超過 cap（段落各行字級一致用）
pub fn layout_capped(font: &FontRef, text: &str, boxes: &[Rect], align: Align, cap: f32) -> Option<Layout> {
    if boxes.is_empty() || text.trim().is_empty() {
        return None;
    }
    let base = (median_height(boxes) / INK_RATIO).min(cap);
    let mut px = base;
    let lines = loop {
        if let Some(lines) = fill(font, px, text, boxes) {
            break lines;
        }
        px *= SHRINK_STEP;
        if px < base * MIN_SCALE {
            return None;
        }
    };
    // 字面框中心對齊原行框中心
    let center_offset = IDEO_CENTER * px;
    let mut glyphs = Vec::new();
    for (line, rect) in lines.iter().zip(boxes) {
        let used: f32 = line.iter().map(|(_, a)| a).sum();
        let room = rect.width() as f32 - used;
        let gaps = line.len().saturating_sub(1) as f32;
        let justify = align == Align::Justify && lines.len() == 1 && gaps > 0.0 && room / gaps <= MAX_JUSTIFY_GAP * px;
        let (mut x, extra) = match align {
            _ if justify => (rect.x0 as f32, room.max(0.0) / gaps),
            Align::Center => (rect.x0 as f32 + room.max(0.0) / 2.0, 0.0),
            _ => (rect.x0 as f32, 0.0),
        };
        let baseline = (rect.y0 + rect.y1) as f32 / 2.0 + center_offset;
        for (ch, adv) in line {
            glyphs.push(Placed { ch: *ch, x, baseline, size: None });
            x += adv + extra;
        }
    }
    Some(Layout { px, glyphs, lines_used: lines.len() })
}

/// 把排好的字畫到文字圖層（透明底）；覆蓋率當 alpha，已有的取較大值
pub fn draw(layer: &mut RgbaImage, font: &FontRef, layout: &Layout, color: [u8; 3]) {
    let (w, h) = layer.dimensions();
    for g in &layout.glyphs {
        let scale = scale_for_em(font, g.size.unwrap_or(layout.px));
        let glyph = font.glyph_id(g.ch).with_scale_and_position(scale, ab_glyph::point(g.x, g.baseline));
        let Some(outlined) = font.outline_glyph(glyph) else { continue };
        let bounds = outlined.px_bounds();
        outlined.draw(|gx, gy, coverage| {
            let (x, y) = (bounds.min.x as i32 + gx as i32, bounds.min.y as i32 + gy as i32);
            if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                return;
            }
            let alpha = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
            let px = layer.get_pixel_mut(x as u32, y as u32);
            if alpha > px.0[3] {
                *px = Rgba([color[0], color[1], color[2], alpha]);
            }
        });
    }
}
