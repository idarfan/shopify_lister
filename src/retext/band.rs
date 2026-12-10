//! 裁示 44：日文直書區塊不擦不畫（圖上保留原文），譯文改放圖下白底區：與圖等寬、白底黑字、靠左、自動換行，高度依字數。

use super::typeset::{scale_for_em, Layout, Placed, IDEO_CENTER, NO_LINE_START};
use super::{composite, Face, Fonts, Rect};
use ab_glyph::{Font, FontRef, ScaleFont};
use anyhow::Result;
use image::{Rgba, RgbaImage};

/// 直書判斷：框高至少是寬的這麼多倍、且至少這麼高（實測直欄約 23×400 像素）
const TALL_RATIO: i32 = 3;
const MIN_TALL_PX: i32 = 60;
/// 內文字級＝圖寬的這個比例，夾在上下限之間；標題大一級
const BODY_PER_WIDTH: f32 = 1.0 / 30.0;
const BODY_MIN_PX: f32 = 16.0;
const BODY_MAX_PX: f32 = 44.0;
const HEADING_SCALE: f32 = 1.3;
/// 左右留邊＝圖寬的這個比例（至少一個字）
const MARGIN_PER_WIDTH: f32 = 0.05;
/// 行高、段距、上下留白（字級的倍數）
const LINE_HEIGHT: f32 = 1.5;
const PARAGRAPH_GAP: f32 = 0.6;
const PADDING: f32 = 1.0;
/// 標點可超出右邊界（避頭點，字級倍數）
const HANG: f32 = 0.6;
const BLACK: [u8; 3] = [0, 0, 0];

/// 用 OCR 原始框判斷：每個框都窄而高（一欄直書）
pub fn tall_boxes(boxes: &[Rect]) -> bool {
    !boxes.is_empty() && boxes.iter().all(|b| b.height() >= MIN_TALL_PX && b.height() >= TALL_RATIO * b.width())
}

fn overlap_y(a: &Rect, b: &Rect) -> i32 {
    (a.y1.min(b.y1) - a.y0.max(b.y0)).max(0)
}

/// 舊資料（上次換字時框已被橫向撐寬）：框都夠高，且有兩個框上下範圍重疊超過較矮者的一半（橫書各行上下排、不會重疊；直書各欄並排）
pub fn side_by_side_columns(boxes: &[Rect]) -> bool {
    let tall = boxes.len() >= 2 && boxes.iter().all(|b| b.height() >= MIN_TALL_PX);
    tall && boxes
        .iter()
        .enumerate()
        .any(|(i, a)| boxes[i + 1..].iter().any(|b| overlap_y(a, b) * 2 > a.height().min(b.height())))
}

/// 白底區的一段譯文；right／top 是原文位置（排序用）
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub text: String,
    pub heading: bool,
    pub right: i32,
    pub top: i32,
}

impl Entry {
    pub fn new(text: &str, heading: bool, boxes: &[Rect]) -> Self {
        let right = boxes.iter().map(|b| b.x1).max().unwrap_or(0);
        let top = boxes.iter().map(|b| b.y0).min().unwrap_or(0);
        Self { text: text.to_owned(), heading, right, top }
    }
}

/// 直書的閱讀順序：由右到左，同一欄由上到下
pub fn reading_order(entries: &[Entry]) -> Vec<Entry> {
    let mut out = entries.to_vec();
    out.sort_by_key(|e| (-e.right, e.top));
    out
}

fn body_px(width: u32) -> f32 {
    (width as f32 * BODY_PER_WIDTH).clamp(BODY_MIN_PX, BODY_MAX_PX)
}

/// 依寬度斷行（每段 `\n` 另起一行）；回傳每行的（字、字寬）
fn wrap(font: &FontRef, px: f32, text: &str, max_width: f32) -> Vec<Vec<(char, f32)>> {
    let scaled = font.as_scaled(scale_for_em(font, px));
    let mut lines = Vec::new();
    for paragraph in text.split('\n').map(str::trim).filter(|p| !p.is_empty()) {
        let mut line: Vec<(char, f32)> = Vec::new();
        let mut width = 0.0;
        for ch in paragraph.chars() {
            let adv = scaled.h_advance(font.glyph_id(ch));
            let hang = if NO_LINE_START.contains(ch) { HANG * px } else { 0.0 };
            if !line.is_empty() && width + adv > max_width + hang {
                lines.push(std::mem::take(&mut line));
                width = 0.0;
            }
            line.push((ch, adv));
            width += adv;
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

/// 排好的一段：用粗體與否、版面
struct BandBlock {
    heading: bool,
    layout: Layout,
}

/// 排版整個白底區；回傳各段版面與白底區高度
fn layout_band(fonts: &Fonts, entries: &[Entry], width: u32) -> Result<(Vec<BandBlock>, u32)> {
    let body = body_px(width);
    let margin = (width as f32 * MARGIN_PER_WIDTH).max(body);
    let max_width = (width as f32 - 2.0 * margin).max(body);
    let mut y = PADDING * body;
    let mut out = Vec::new();
    for e in entries {
        let font = fonts.get(Face::Sans, e.heading)?;
        let px = if e.heading { body * HEADING_SCALE } else { body };
        let line_h = px * LINE_HEIGHT;
        let mut glyphs = Vec::new();
        let lines = wrap(&font, px, &e.text, max_width);
        for line in &lines {
            let baseline = y + line_h / 2.0 + IDEO_CENTER * px;
            let mut x = margin;
            for (ch, adv) in line {
                glyphs.push(Placed { ch: *ch, x, baseline, size: None });
                x += adv;
            }
            y += line_h;
        }
        if !lines.is_empty() {
            y += PARAGRAPH_GAP * body;
            out.push(BandBlock { heading: e.heading, layout: Layout { px, glyphs, lines_used: lines.len() } });
        }
    }
    let height = (y - PARAGRAPH_GAP * body + PADDING * body).ceil().max(0.0) as u32;
    Ok((out, height))
}

/// 在圖下接上白底區；沒有要放的譯文就原圖照回
pub fn append(img: &RgbaImage, entries: &[Entry], fonts: &Fonts) -> Result<RgbaImage> {
    let (w, h) = img.dimensions();
    let (placed, band_h) = layout_band(fonts, &reading_order(entries), w)?;
    if placed.is_empty() {
        return Ok(img.clone());
    }
    let mut text = RgbaImage::new(w, band_h);
    for p in &placed {
        super::typeset::draw(&mut text, &fonts.get(Face::Sans, p.heading)?, &p.layout, BLACK);
    }
    let band = composite(&RgbaImage::from_pixel(w, band_h, Rgba([255, 255, 255, 255])), &text);
    let mut out = RgbaImage::new(w, h + band_h);
    image::imageops::replace(&mut out, img, 0, 0);
    image::imageops::replace(&mut out, &band, 0, h as i64);
    Ok(out)
}

#[cfg(test)]
#[path = "band_tests.rs"]
mod tests;
