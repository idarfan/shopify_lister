//! x-post 裁示 60（P23 r2）：大字框裡哪幾段壓在照片上。
//! 整個框外圈的紋理分不開「照片」與「深色底標題」（旁邊的字也算紋理），
//! 所以把框切成一個字高寬的小段，各自看正上方、正下方一條（字高 1/3）的背景：
//! 上、下取較粗糙的那條，亮度梯度中位數 ≥ `PHOTO_GRADIENT` 才算照片。
//! 中位數不受零星筆畫影響；只看上下兩條，熊只在字的下面（圖 7）也抓得到。
//! 兩段門檻（P23 審查觀察）：暗的樹林（圖 2 第二行、圖 13 第一行）只有 2～3，跟純色深底（0～1）
//! 只差一點，所以同一張圖已有段達 `PHOTO_GRADIENT`（確定是照片）時，其餘段放寬到 `PHOTO_NEAR`。

use super::mask::Rect;
use image::RgbaImage;

/// 梯度中位數門檻（B0HFJBNHFL 實測：亮的熊毛、樹林、筆刷 4～26；純色深底 0～1）
pub const PHOTO_GRADIENT: u32 = 4;
/// 同一張圖已確定有照片時的門檻（暗的樹林 2～3）
pub const PHOTO_NEAR: u32 = 2;

/// 一個大字框切成的小段與各段的背景梯度
pub struct Stretches {
    pub b: Rect,
    pub line_h: i32,
    pub gradients: Vec<((i32, i32), u32)>,
}

/// 框切成一個字高寬的小段，量各段正上方、正下方一條背景的梯度中位數（取較大者）
pub fn measure(img: &RgbaImage, b: &Rect, line_h: i32) -> Stretches {
    let step = line_h.max(1);
    let band = (line_h / 3).max(1);
    let gradients = (b.x0..b.x1)
        .step_by(step as usize)
        .map(|x0| (x0, (x0 + step).min(b.x1)))
        .map(|(x0, x1)| {
            let above = Rect { x0, y0: b.y0 - band, x1, y1: b.y0 };
            let below = Rect { x0, y0: b.y1, x1, y1: b.y1 + band };
            ((x0, x1), median_gradient(img, &above).max(median_gradient(img, &below)))
        })
        .collect();
    Stretches { b: *b, line_h, gradients }
}

/// 照片段：範圍、字高、是不是放寬門檻才算進來的暗照片（`dim`）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhotoStretch {
    pub b: Rect,
    pub line_h: i32,
    pub dim: bool,
}

/// 一張圖所有大字框裡壓在照片上的小段：有段達 `PHOTO_GRADIENT` 時，其餘段門檻放寬到 `PHOTO_NEAR`。
/// 亮的（≥ `PHOTO_GRADIENT`）和暗的分開併段，修補時暗的要多放寬遮罩（`lama::inpaint` 的 `grow`）
pub fn photo_regions(all: &[Stretches]) -> Vec<PhotoStretch> {
    let sure = all.iter().flat_map(|s| &s.gradients).any(|&(_, g)| g >= PHOTO_GRADIENT);
    all.iter()
        .flat_map(|s| {
            let bright = joined(&s.b, &s.gradients, |g| g >= PHOTO_GRADIENT).into_iter().map(move |b| (b, false));
            let dim = joined(&s.b, &s.gradients, |g| sure && (PHOTO_NEAR..PHOTO_GRADIENT).contains(&g)).into_iter().map(move |b| (b, true));
            bright.chain(dim).map(move |(b, dim)| PhotoStretch { b, line_h: s.line_h, dim })
        })
        .collect()
}

/// 單一框（只用 `PHOTO_GRADIENT`）裡壓在照片上的小段
pub fn photo_stretches(img: &RgbaImage, b: &Rect, line_h: i32) -> Vec<Rect> {
    joined(b, &measure(img, b, line_h).gradients, |g| g >= PHOTO_GRADIENT)
}

/// 梯度合條件的小段，連續的併成一段
fn joined(b: &Rect, gradients: &[((i32, i32), u32)], pick: impl Fn(u32) -> bool) -> Vec<Rect> {
    gradients
        .iter()
        .filter(|&&(_, g)| pick(g))
        .map(|&(span, _)| span)
        .fold(Vec::new(), |acc: Vec<Rect>, (x0, x1)| match acc.split_last() {
            Some((last, rest)) if last.x1 == x0 => rest.iter().copied().chain([Rect { x1, ..*last }]).collect(),
            _ => acc.into_iter().chain([Rect { x0, y0: b.y0, x1, y1: b.y1 }]).collect(),
        })
}

/// 範圍內（裁到圖內）亮度 |dx|+|dy| 的中位數；範圍是空的回 0
fn median_gradient(img: &RgbaImage, r: &Rect) -> u32 {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let (x0, y0, x1, y1) = (r.x0.max(0), r.y0.max(0), r.x1.min(w - 1), r.y1.min(h - 1));
    let luma = |x: i32, y: i32| {
        let p = img.get_pixel(x as u32, y as u32).0;
        (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000
    };
    let mut g: Vec<u32> = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .map(|(x, y)| luma(x, y).abs_diff(luma(x + 1, y)) + luma(x, y).abs_diff(luma(x, y + 1)))
        .collect();
    if g.is_empty() {
        return 0;
    }
    let mid = g.len() / 2;
    *g.select_nth_unstable(mid).1
}

#[cfg(test)]
#[path = "photo_tests.rs"]
mod tests;
