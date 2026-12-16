//! 柔和陰影（裁示 57）：深色底牌上的白字常帶一層柔和陰影，只比底色暗 5～20、
//! 延伸到筆畫外 6～12 像素；色暈規則（色差 22 以上、6 像素內）抓不到。
//! 只擦筆畫時，修補會從陰影往內填，整個字形留成暗色殘影（B0HFJBNHFL 圖 4、5、6、12）。
//! 做法：在平坦底色上，量出「比底色更遠離字色」的像素隨距離變淡到哪裡為止，
//! 這段距離內的底色與陰影一起擦掉，修補就從乾淨底色往內填。照片底雜訊大，不套用。

use super::mask::{dist, Rect, MIN_THRESHOLD};
use image::{GrayImage, Luma, Rgba, RgbaImage};

/// 陰影最遠量到筆畫外幾個像素
const MAX_REACH: i32 = 16;
/// 量陰影的範圍：擦字範圍再往外這麼多（陰影外要留一圈量底色雜訊）
pub(super) const AREA: i32 = 2 * MAX_REACH;
/// 陰影與底色的色差至少要這麼多才算（平坦底色雜訊約 1～4）
const MIN_SHADOW: f32 = 4.0;
/// 陰影色差要超過底色雜訊的幾倍
const NOISE_RATIO: f32 = 2.0;
/// 底色雜訊（遠處像素與底色色差的下四分位數：遠處常混到別行字、照片，取低的那段才是底色本身）
/// 超過這個算照片底，不套用
const FLAT_NOISE: f32 = 5.0;
/// 字邊亮暈（比底色亮、接近字色）色差在門檻幾倍內才擦：亮暈約 5～15，照片（熊毛）20 以上
const GLOW_RATIO: f32 = 3.0;
/// 筆畫幾個像素內的亮像素算字邊亮暈（色差到筆畫門檻都擦）
const GLOW_REACH: i32 = 6;
/// 量到的陰影邊界再多擦幾個像素（邊界最淡的一圈）
const MARGIN: i32 = 4;
/// 量到的陰影距離不超過這個時，筆畫擴張已經蓋住，不用另外擦
const COVERED: i32 = 3;
/// 底色亮度低於這個才算深色底
const DARK_BG: f32 = 80.0;
/// 淺色底：比底色亮這麼多以上的不是陰影
const LIGHT_GLOW: f32 = 10.0;

/// 深色底：陰影範圍照舊交給修補；淺色底塗平底色（P27：B084DRZ4JQ 圖 5、6 金色帶）
pub(super) fn is_dark(bg: [u8; 3]) -> bool {
    luma(bg) < DARK_BG
}
/// 每一圈至少要有這麼多像素才算得出中位數
const MIN_RING: usize = 20;
/// 遠處（陰影外）至少要有這麼多像素才量得出底色雜訊
const MIN_FAR: usize = 200;

/// 字的底色與字色
#[derive(Debug, Clone, Copy)]
pub(super) struct Shade {
    pub bg: [u8; 3],
    pub text: [u8; 3],
}

/// 量出陰影範圍並標進遮罩；回傳擦到筆畫外幾個像素（沒有陰影或不套用時 0）
pub(super) fn mark_shadow(
    img: &RgbaImage,
    area: &Rect,
    strokes: &[(i32, i32, f32)],
    shade: Shade,
    mask: &mut GrayImage,
) -> i32 {
    // 只處理底色上的亮字（深綠底牌白字、金色帶白字）。淺色底的筆刷線貼著字，修補會把白色抹進來，
    // 所以淺色底量到的範圍改塗平底色（`is_dark`、`BoxMask::flat_shadow`）
    if luma(shade.text) <= luma(shade.bg) {
        return 0;
    }
    let near = distance_map(area, strokes);
    let (w, h) = (area.width(), area.height());
    let bg_to_text = dist(&Rgba([shade.bg[0], shade.bg[1], shade.bg[2], 255]), shade.text);
    let mut rings: Vec<Vec<f32>> = vec![Vec::new(); MAX_REACH as usize + 1];
    let mut far = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let r = near[(y * w + x) as usize];
            let p = img.get_pixel((area.x0 + x) as u32, (area.y0 + y) as u32);
            let d = dist(p, shade.bg);
            if r > MAX_REACH {
                far.push(d);
            } else if r > 0 && dist(p, shade.text) > bg_to_text {
                rings[r as usize].push(d);
            }
        }
    }
    if far.len() < MIN_FAR {
        return 0;
    }
    let noise = lower_quartile(&mut far);
    if noise > FLAT_NOISE {
            return 0;
    }
    let threshold = MIN_SHADOW.max(NOISE_RATIO * noise);
    let extent = (1..=MAX_REACH)
        .take_while(|&r| {
            let ring = &mut rings[r as usize];
            ring.len() >= MIN_RING && median(ring) > threshold
        })
        .last()
        .unwrap_or(0);
    if extent <= COVERED {
        return 0;
    }
    let reach = (extent + MARGIN).min(MAX_REACH);
    for y in 0..h {
        for x in 0..w {
            let r = near[(y * w + x) as usize];
            if r == 0 || r > reach {
                continue;
            }
            let (px, py) = ((area.x0 + x) as u32, (area.y0 + y) as u32);
            let p = img.get_pixel(px, py);
            // 陰影、底色都擦；比底色亮的：貼著筆畫的是字邊亮暈（JPEG 光暈）要擦，
            // 離筆畫遠又比底色亮很多的是照片（熊毛）或鄰行的字，不擦
            let d = dist(p, shade.bg);
            let glow = if r <= GLOW_REACH { MIN_THRESHOLD } else { GLOW_RATIO * threshold };
            // P28：淺色底的陰影只會比底色暗；比底色亮的是筆刷線（B084DRZ4JQ 圖 5 左端筆刷尾巴被擦掉），
            // 字邊亮暈已由 `mark_halo` 擦
            let lighter = !is_dark(shade.bg) && luma([p.0[0], p.0[1], p.0[2]]) > luma(shade.bg) + LIGHT_GLOW;
            if lighter {
                continue;
            }
            if d <= glow || dist(p, shade.text) > bg_to_text {
                mask.put_pixel(px, py, Luma([255]));
            }
        }
    }
    reach
}

/// 每個像素到最近筆畫的棋盤距離（兩趟掃描），上限 MAX_REACH+1
fn distance_map(area: &Rect, strokes: &[(i32, i32, f32)]) -> Vec<i32> {
    let (w, h) = (area.width(), area.height());
    let cap = MAX_REACH + 1;
    let mut d = vec![cap; (w.max(0) * h.max(0)) as usize];
    for &(x, y, _) in strokes {
        if area.contains(x, y) {
            d[((y - area.y0) * w + (x - area.x0)) as usize] = 0;
        }
    }
    let at = |x: i32, y: i32| (y * w + x) as usize;
    let forward = [(-1, 0), (-1, -1), (0, -1), (1, -1)];
    let backward = [(1, 0), (1, 1), (0, 1), (-1, 1)];
    for y in 0..h {
        for x in 0..w {
            d[at(x, y)] = relax(&d, w, h, x, y, &forward, cap);
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            d[at(x, y)] = relax(&d, w, h, x, y, &backward, cap);
        }
    }
    d
}

fn relax(d: &[i32], w: i32, h: i32, x: i32, y: i32, steps: &[(i32, i32)], cap: i32) -> i32 {
    steps
        .iter()
        .map(|(dx, dy)| (x + dx, y + dy))
        .filter(|&(nx, ny)| nx >= 0 && ny >= 0 && nx < w && ny < h)
        .map(|(nx, ny)| d[(ny * w + nx) as usize] + 1)
        .fold(d[(y * w + x) as usize], i32::min)
        .min(cap)
}

fn luma(c: [u8; 3]) -> f32 {
    0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32
}

fn median(values: &mut [f32]) -> f32 {
    values.sort_by(f32::total_cmp);
    values[values.len() / 2]
}

fn lower_quartile(values: &mut [f32]) -> f32 {
    values.sort_by(f32::total_cmp);
    values[values.len() / 4]
}

#[cfg(test)]
#[path = "shadow_tests.rs"]
mod tests;
