//! 媒體區縮圖排順序（單元 U1）。
//!
//! 圖多時，媒體區最後一格是「+N」疊放縮圖：好幾張圖疊在同一格、大小不一、上下差幾 px。
//! 以前照 y 再 x 排，疊放那張比同排高 4px 就被排到下一排最前面，後面全部錯一格
//! （B0CJBGMM6F 30 張實測：第 14 張排到第 8）。改成：
//! 1. 跟別張重疊的縮圖（疊放格）不算；
//! 2. 依「排」分組（y 差在半格高以內算同一排），排內再照 x 排。

use serde::Deserialize;

/// 兩張縮圖重疊面積超過較小那張的這個比例，就算疊放
const STACK_OVERLAP_RATIO: f64 = 0.25;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub(super) struct Tile {
    pub src: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Tile {
    fn overlap_area(&self, other: &Tile) -> f64 {
        let w = (self.x + self.w).min(other.x + other.w) - self.x.max(other.x);
        let h = (self.y + self.h).min(other.y + other.h) - self.y.max(other.y);
        if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
    }

    fn stacked_with(&self, other: &Tile) -> bool {
        let smaller = (self.w * self.h).min(other.w * other.h);
        smaller > 0.0 && self.overlap_area(other) > smaller * STACK_OVERLAP_RATIO
    }
}

/// 媒體區 JS 的原始回傳
#[derive(Debug, Deserialize)]
pub(super) struct RawMedia {
    pub tiles: Vec<Tile>,
    pub previews: usize,
}

/// 去掉疊放縮圖後，依畫面順序（一排一排、排內左到右）回傳網址
pub(super) fn ordered_sources(tiles: &[Tile]) -> Vec<String> {
    let mut single: Vec<&Tile> = tiles
        .iter()
        .enumerate()
        .filter(|(i, t)| !tiles.iter().enumerate().any(|(j, o)| *i != j && t.stacked_with(o)))
        .map(|(_, t)| t)
        .collect();
    single.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut rows: Vec<Vec<&Tile>> = Vec::new();
    for t in single {
        match rows.last_mut() {
            Some(row) if (t.y - row[0].y).abs() <= row[0].h / 2.0 => row.push(t),
            _ => rows.push(vec![t]),
        }
    }
    rows.into_iter()
        .flat_map(|mut row| {
            row.sort_by(|a, b| a.x.total_cmp(&b.x));
            row.into_iter().map(|t| t.src.clone())
        })
        .collect()
}

#[cfg(test)]
#[path = "media_order_tests.rs"]
mod tests;
