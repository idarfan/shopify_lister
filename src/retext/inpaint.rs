//! 背景修補（P6b）：遮罩內（字的筆畫）的像素分兩步補回：
//! 1. 平滑底色：依離已知像素的距離由外往內逐一補上，取半徑內已知像素的距離加權平均（Telea 類快速行進修補的簡化版）。
//!    標成 PROTECTED 的裝飾（標題下的筆刷線）不當顏色來源，修補完原樣放回，被筆畫蓋住的缺口橫向接起來。
//! 2. 紋理：從字框正上方或正下方的乾淨背景借高頻細節（像素減去鄰近平均）疊上去，紙紋顆粒才會延續，不會看到抹平的輪廓。

use super::mask::Rect;
use image::{GrayImage, Rgba, RgbaImage};
use std::collections::VecDeque;

/// 平滑底色的取樣半徑（像素）
const RADIUS: i32 = 5;
/// 紋理的「鄰近平均」半徑
const DETAIL_RADIUS: i32 = 2;

struct Grid {
    w: i32,
    h: i32,
}

impl Grid {
    fn idx(&self, x: i32, y: i32) -> usize {
        (y as usize) * (self.w as usize) + x as usize
    }
    fn inside(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h
    }
}

fn smooth_fill(img: &RgbaImage, mask: &GrayImage, g: &Grid) -> RgbaImage {
    let mut out = img.clone();
    let mut known: Vec<bool> = mask.pixels().map(|p| p.0[0] == 0).collect();
    let mut queued = vec![false; known.len()];
    let mut queue = VecDeque::new();
    for y in 0..g.h {
        for x in 0..g.w {
            if known[g.idx(x, y)] {
                continue;
            }
            let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .any(|(dx, dy)| g.inside(x + dx, y + dy) && known[g.idx(x + dx, y + dy)]);
            if edge {
                queued[g.idx(x, y)] = true;
                queue.push_back((x, y));
            }
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        let mut acc = [0f32; 4];
        let mut total = 0f32;
        for dy in -RADIUS..=RADIUS {
            for dx in -RADIUS..=RADIUS {
                let (nx, ny) = (x + dx, y + dy);
                let d2 = (dx * dx + dy * dy) as f32;
                if d2 == 0.0
                    || d2 > (RADIUS * RADIUS) as f32
                    || !g.inside(nx, ny)
                    || !known[g.idx(nx, ny)]
                {
                    continue;
                }
                let p = out.get_pixel(nx as u32, ny as u32).0;
                for c in 0..4 {
                    acc[c] += p[c] as f32 / d2;
                }
                total += 1.0 / d2;
            }
        }
        if total > 0.0 {
            out.put_pixel(
                x as u32,
                y as u32,
                Rgba(acc.map(|v| (v / total).round().clamp(0.0, 255.0) as u8)),
            );
        }
        known[g.idx(x, y)] = true;
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (nx, ny) = (x + dx, y + dy);
            if g.inside(nx, ny) && !known[g.idx(nx, ny)] && !queued[g.idx(nx, ny)] {
                queued[g.idx(nx, ny)] = true;
                queue.push_back((nx, ny));
            }
        }
    }
    out
}

/// 遮罩值：要保留的裝飾（標題下的筆刷線）。不當修補的顏色來源（否則顏色會暈開成色塊），修補完原樣放回
pub const PROTECTED: u8 = 128;
/// 筆刷線被筆畫蓋住的缺口，左右兩側都是裝飾且缺口不超過這個寬度（像素）就橫向接起來
/// （標題橫筆可能整段壓在筆刷上，實例缺口約 200 像素）
const BRIDGE: i32 = 320;

/// 接缺口時，另一端可以比這一端高或低（缺口寬度的倍數）：筆刷線是斜的
const BRIDGE_SLOPE: f32 = 0.15;

/// 修補完：裝飾像素放回原圖；被字蓋住的筆刷線一筆一筆接起來（使用者回報：字後面的線斷掉、一階一階、缺一段）
fn restore_decoration(
    img: &RgbaImage,
    mask: &GrayImage,
    g: &Grid,
    out: &mut RgbaImage,
    max_thick: i32,
    boxes: &[Rect],
    bridged: &mut GrayImage,
) {
    let m = |x: i32, y: i32| mask.get_pixel(x as u32, y as u32).0[0];
    for y in 0..g.h {
        for x in 0..g.w {
            if m(x, y) == PROTECTED {
                out.put_pixel(x as u32, y as u32, *img.get_pixel(x as u32, y as u32));
            }
        }
    }
    let runs = decoration_runs(mask, g);
    for xa in 0..g.w {
        // 只接細長裝飾線（筆刷線/分隔線）；照片亮部（熊毛高光）成片被保護時
        // 不可橫向接成楔形糊塊，裁示：修補不可傷及背景照片主體
        for &a in runs[xa as usize]
            .iter()
            .filter(|r| r.1 - r.0 < max_thick)
            // 字框內的「裝飾」多半是第二種字色的字邊（橘「簡單」上下緣），
            // 接線會接成整塊橘色糊塊；筆刷線在框外/框緣才接
            .filter(|r| {
                let cy = (r.0 + r.1) / 2;
                let p = img.get_pixel(xa as u32, cy as u32).0;
                let vivid = p[..3].iter().max().unwrap_or(&0) - p[..3].iter().min().unwrap_or(&0) > 120;
                !(vivid && boxes.iter().any(|b| xa > b.x0 + 4 && xa < b.x1 - 4 && cy > b.y0 + 4 && cy < b.y1 - 4))
            })
        {
            if let Some((xb, b)) = continuation(&runs, g, xa, a, max_thick) {
                fill_band(img, mask, out, (xa, a), (xb, b), bridged);
            }
        }
    }
}

/// 每一欄裝飾像素的垂直段 (y0, y1)（含頭尾）
fn decoration_runs(mask: &GrayImage, g: &Grid) -> Vec<Vec<(i32, i32)>> {
    (0..g.w)
        .map(|x| {
            let mut out: Vec<(i32, i32)> = Vec::new();
            for y in 0..g.h {
                if mask.get_pixel(x as u32, y as u32).0[0] != PROTECTED {
                    continue;
                }
                match out.last_mut() {
                    Some(last) if last.1 + 1 >= y => last.1 = y,
                    _ => out.push((y, y)),
                }
            }
            out
        })
        .collect()
}

/// 同一筆在右邊哪一欄接上：中心差在斜率容許內、粗細相近的段裡，中心差最小的（同樣小取最近的；
/// 不取第一個符合的，否則會接到下方另一條線）。緊鄰下一欄就接上的不用補，回 None
fn continuation(
    runs: &[Vec<(i32, i32)>],
    g: &Grid,
    xa: i32,
    a: (i32, i32),
    max_thick: i32,
) -> Option<(i32, (i32, i32))> {
    let center = |r: (i32, i32)| (r.0 + r.1) as f32 / 2.0;
    let thick = |r: (i32, i32)| r.1 - r.0 + 1;
    let mut best: Option<(f32, i32, (i32, i32))> = None;
    for xb in xa + 1..(xa + BRIDGE).min(g.w) {
        let tol = BRIDGE_SLOPE * (xb - xa) as f32 + 2.0;
        for &b in &runs[xb as usize] {
            let dc = (center(b) - center(a)).abs();
            let fits = dc <= tol
                && thick(b) <= max_thick
                && (thick(b) - thick(a)).abs() <= thick(a).max(thick(b)) / 2 + 2;
            if fits && best.is_none_or(|(d, _, _)| dc < d) {
                best = Some((dc, xb, b));
            }
        }
        if best.is_some_and(|(d, _, _)| d == 0.0) {
            break;
        }
    }
    best.and_then(|(_, xb, b)| (xb > xa + 1).then_some((xb, b)))
}

/// 兩端之間補一條帶子：上下緣線性內插；每個點的顏色取兩端同一相對高度的原圖顏色內插（保留筆刷的橫向紋理）。只填要擦的像素
fn fill_band(
    img: &RgbaImage,
    mask: &GrayImage,
    out: &mut RgbaImage,
    (xa, a): (i32, (i32, i32)),
    (xb, b): (i32, (i32, i32)),
    bridged: &mut GrayImage,
) {
    let lerp = |p: f32, q: f32, t: f32| p + (q - p) * t;
    let sample = |x: i32, r: (i32, i32), u: f32| {
        let y = (r.0 as f32 + u * (r.1 - r.0) as f32).round() as i32;
        img.get_pixel(x as u32, y as u32).0
    };
    for x in xa + 1..xb {
        let t = (x - xa) as f32 / (xb - xa) as f32;
        let (top, bot) = (
            lerp(a.0 as f32, b.0 as f32, t).round() as i32,
            lerp(a.1 as f32, b.1 as f32, t).round() as i32,
        );
        for y in top..=bot {
            if mask.get_pixel(x as u32, y as u32).0[0] != 255 {
                continue;
            }
            let u = if bot > top {
                (y - top) as f32 / (bot - top) as f32
            } else {
                0.5
            };
            let (pa, pb) = (sample(xa, a, u), sample(xb, b, u));
            let v = [0, 1, 2, 3].map(|c| lerp(pa[c] as f32, pb[c] as f32, t).round() as u8);
            out.put_pixel(x as u32, y as u32, Rgba(v));
            bridged.put_pixel(x as u32, y as u32, image::Luma([255]));
        }
    }
}

/// 借紋理的來源底色與這裡的平滑底色差距上限：超過就不是同一塊背景（例如借到橫幅外面）
const SAME_REGION: f32 = 18.0;
/// 紋理細節的強度上限：紙紋只是小起伏，超過就是線條或邊緣，不借
const MAX_GRAIN: f32 = 14.0;

/// 原圖在 (x, y) 的高頻細節：像素減去鄰近平均；鄰近有遮罩、底色跟 `base` 不同、或細節太強（線條、邊緣）都回 None
fn detail(
    img: &RgbaImage,
    mask: &GrayImage,
    g: &Grid,
    x: i32,
    y: i32,
    base: [u8; 4],
) -> Option<[f32; 3]> {
    let mut sum = [0f32; 3];
    let mut n = 0f32;
    for dy in -DETAIL_RADIUS..=DETAIL_RADIUS {
        for dx in -DETAIL_RADIUS..=DETAIL_RADIUS {
            let (nx, ny) = (x + dx, y + dy);
            if !g.inside(nx, ny) || mask.get_pixel(nx as u32, ny as u32).0[0] != 0 {
                return None;
            }
            let p = img.get_pixel(nx as u32, ny as u32).0;
            for c in 0..3 {
                sum[c] += p[c] as f32;
            }
            n += 1.0;
        }
    }
    let mean = sum.map(|s| s / n);
    let region_gap = (0..3)
        .map(|c| (mean[c] - base[c] as f32).powi(2))
        .sum::<f32>()
        .sqrt();
    if region_gap > SAME_REGION {
        return None;
    }
    // 裁示 57：小窗內有明顯結構（分隔線、字邊）就不借：紋理是整片細小起伏，
    // 借到線的旁邊會在擦字處留下一條條淡紋（B0HFJBNHFL 圖 12 借到下方橘線）
    let structured = (-DETAIL_RADIUS..=DETAIL_RADIUS)
        .flat_map(|dy| (-DETAIL_RADIUS..=DETAIL_RADIUS).map(move |dx| (x + dx, y + dy)))
        .any(|(nx, ny)| {
            let q = img.get_pixel(nx as u32, ny as u32).0;
            (0..3).any(|c| (q[c] as f32 - mean[c]).abs() > MAX_GRAIN)
        });
    if structured {
        return None;
    }
    let p = img.get_pixel(x as u32, y as u32).0;
    Some([0, 1, 2].map(|c| p[c] as f32 - mean[c]))
}

/// 修補遮罩內的像素；`boxes` 是字框，用來找借紋理的乾淨區（框的正上方或正下方）
pub fn inpaint(img: &RgbaImage, mask: &GrayImage, boxes: &[Rect]) -> RgbaImage {
    inpaint_with_bridges(img, mask, boxes).0
}

/// 同 `inpaint`，另外回傳接線補回筆刷線的位置（255）：之後的修正（P27 淺色底陰影塗底色）不可蓋掉
pub fn inpaint_with_bridges(img: &RgbaImage, mask: &GrayImage, boxes: &[Rect]) -> (RgbaImage, GrayImage) {
    let (w, h) = img.dimensions();
    let g = Grid {
        w: w as i32,
        h: h as i32,
    };
    let mut out = smooth_fill(img, mask, &g);
    for b in boxes {
        let shift = b.height() + 2 * 6;
        for y in (b.y0 - 6).max(0)..(b.y1 + 6).min(g.h) {
            for x in (b.x0 - 6).max(0)..(b.x1 + 6).min(g.w) {
                if mask.get_pixel(x as u32, y as u32).0[0] == 0 {
                    continue;
                }
                let base = out.get_pixel(x as u32, y as u32).0;
                let grain = [-shift, shift]
                    .iter()
                    .find_map(|dy| detail(img, mask, &g, x, y + dy, base));
                if let Some(d) = grain {
                    let p = out.get_pixel_mut(x as u32, y as u32);
                    for c in 0..3 {
                        p.0[c] = (p.0[c] as f32 + d[c]).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
    // 裁示 56：大字壓在照片上，平滑補色是一整塊單色：改從附近乾淨背景借
    // 裝飾線粗上限：字框高中位數的 1/6（筆刷線是細帶；照片亮部成片不接）
    let mut hs: Vec<i32> = boxes.iter().map(Rect::height).filter(|h| *h > 0).collect();
    hs.sort_unstable();
    let max_thick = hs.get(hs.len() / 2).map_or(12, |h| (h / 6).clamp(6, 24));
    let mut bridged = GrayImage::new(w, h);
    restore_decoration(img, mask, &g, &mut out, max_thick, boxes, &mut bridged);
    (out, bridged)
}

/// 判斷框周圍是不是照片用的外圈寬度
const RING: i32 = 8;
/// 外圈取樣間隔
const SAMPLE: i32 = 3;
/// 外圈像素標準差到這裡以上算有紋理（照片），不是單色底
const TEXTURE_STD: f32 = 12.0;

/// 框外一圈（寬 RING）有紋理：照片背景，不是單色底
pub fn ring_is_textured(img: &RgbaImage, b: &Rect) -> bool {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let outer = Rect { x0: (b.x0 - 2 * RING).max(0), y0: (b.y0 - 2 * RING).max(0), x1: (b.x1 + 2 * RING).min(w), y1: (b.y1 + 2 * RING).min(h) };
    let inner = b.expand_by(RING);
    let samples: Vec<(i32, i32)> = (outer.y0..outer.y1)
        .step_by(SAMPLE as usize)
        .flat_map(|y| (outer.x0..outer.x1).step_by(SAMPLE as usize).map(move |x| (x, y)))
        .filter(|&(x, y)| !(x >= inner.x0 && x < inner.x1 && y >= inner.y0 && y < inner.y1))
        .collect();
    samples.len() >= 20 && texture_std(img, &samples) >= TEXTURE_STD
}

/// 框上下兩條（不含左右：左右是同一行的其他字）的底色；是照片紋理或取樣不夠時 None
pub fn strip_tone(img: &RgbaImage, b: &Rect) -> Option<[u8; 3]> {
    let h = img.height() as i32;
    let x_range = b.x0.max(0)..b.x1.min(img.width() as i32);
    let rows = ((b.y0 - 2 * RING).max(0)..(b.y0 - RING).max(0)).chain((b.y1 + RING).min(h)..(b.y1 + 2 * RING).min(h));
    let samples: Vec<(i32, i32)> = rows
        .step_by(SAMPLE as usize)
        .flat_map(|y| x_range.clone().step_by(SAMPLE as usize).map(move |x| (x, y)))
        .collect();
    if samples.len() < 20 || texture_std(img, &samples) >= TEXTURE_STD {
        return None;
    }
    let px: Vec<[u8; 3]> = samples
        .iter()
        .map(|&(x, y)| {
            let p = img.get_pixel(x as u32, y as u32).0;
            [p[0], p[1], p[2]]
        })
        .collect();
    Some(super::mask::median_color(px))
}

fn texture_std(img: &RgbaImage, samples: &[(i32, i32)]) -> f32 {
    let n = samples.len().max(1) as f32;
    let px = |&(x, y): &(i32, i32)| img.get_pixel(x as u32, y as u32).0;
    (0..3)
        .map(|c| {
            let mean = samples.iter().map(|p| px(p)[c] as f32).sum::<f32>() / n;
            (samples.iter().map(|p| (px(p)[c] as f32 - mean).powi(2)).sum::<f32>() / n).sqrt()
        })
        .fold(0.0, f32::max)
}
