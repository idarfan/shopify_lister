//! x-post 裁示 60（P23 r2）：大字框裡哪幾段壓在照片上。
//! 整個框外圈的紋理分不開「照片」與「深色底標題」（旁邊的字也算紋理），
//! 所以把框切成一個字高寬的小段，各自看正上方、正下方一條（字高 1/3）的背景：
//! 上、下取較粗糙的那條，亮度梯度中位數 ≥ `PHOTO_GRADIENT` 才算照片。
//! 中位數不受零星筆畫影響；只看上下兩條，熊只在字的下面（圖 7）也抓得到。

use super::mask::Rect;
use image::RgbaImage;

/// 梯度中位數門檻（B0HFJBNHFL 實測：熊毛、樹林、筆刷 4～20；深色底標題 0～3）
const PHOTO_GRADIENT: u32 = 4;

/// 框裡壓在照片上的小段（連續的併成一段）
pub fn photo_stretches(img: &RgbaImage, b: &Rect, line_h: i32) -> Vec<Rect> {
    let step = line_h.max(1);
    let band = (line_h / 3).max(1);
    (b.x0..b.x1)
        .step_by(step as usize)
        .map(|x0| (x0, (x0 + step).min(b.x1)))
        .filter(|&(x0, x1)| {
            let above = Rect { x0, y0: b.y0 - band, x1, y1: b.y0 };
            let below = Rect { x0, y0: b.y1, x1, y1: b.y1 + band };
            median_gradient(img, &above).max(median_gradient(img, &below)) >= PHOTO_GRADIENT
        })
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
