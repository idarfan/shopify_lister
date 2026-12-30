//! P7f：字級從框高推算放不下時，用原日文字數推回原字級並把框分行。
//!
//! 起因（P7 第 1、2 件 10 處「縮到六成仍放不進」）：斜的兩行手寫字、兩行小字說明、
//! 兩行大標題，OCR／筆畫分行切不開，整段只有一個框；字級照「框高＝一行字」推算，
//! 比原字大 2～3 倍，譯文怎麼縮都放不下。原文在同樣的框裡排得下多少字，就能推回原字級。

use super::mask::{components, dist};
use super::typeset::{self, Align, Layout};
use super::Rect;
use ab_glyph::FontRef;
use image::RgbaImage;

/// 原文多行時的行距（字級的倍數）；日文說明字實測約 1.2～1.5
const LINE_PITCH: f32 = 1.3;
/// 推回的字級下限（像素）；再小就算放不下
const MIN_PX: f32 = 6.0;
/// 推回的原字級小於這個就不重畫（原圖太小，中文排上去看不清；照舊列為放不下，由使用者選用原圖）
const MIN_DRAW_PX: f32 = 13.0;

/// 原日文的字寬（全形字＝1、半形英數與半形片假名＝0.5、空白不算）
pub fn ja_em(text: &str) -> f32 {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c.is_ascii() || ('\u{FF61}'..='\u{FF9F}').contains(&c) { 0.5 } else { 1.0 })
        .sum()
}

/// 字級 px 時一個框分成幾行（至少一行）
fn rows(b: &Rect, px: f32) -> usize {
    ((b.height() as f32 / (px * LINE_PITCH)).floor() as usize).max(1)
}

/// 字級 px 時這些框排得下幾個全形字
fn capacity(boxes: &[Rect], px: f32) -> f32 {
    boxes.iter().map(|b| rows(b, px) as f32 * (b.width() as f32 / px).floor()).sum()
}

/// 原文 `em` 個字排得進這些框的最大字級（原字級的估計）；排不進 MIN_PX 回 None
pub fn original_px(boxes: &[Rect], em: f32) -> Option<f32> {
    if em <= 0.0 || boxes.is_empty() {
        return None;
    }
    let top = boxes.iter().map(|b| b.height()).max().unwrap_or(0) as f32;
    // 字級越大排得越少，由大往小找第一個排得下的（每次 2%，誤差在半個像素內）
    let mut px = top;
    while px >= MIN_PX {
        if capacity(boxes, px) >= em {
            return Some(px);
        }
        px *= 0.98;
    }
    None
}

/// 每個框依字級切成等高的幾行
fn split(boxes: &[Rect], px: f32) -> Vec<Rect> {
    boxes.iter().flat_map(|b| even_rows(b, rows(b, px) as i32)).collect()
}

/// 框上下等分成 n 行
pub(super) fn even_rows(b: &Rect, n: i32) -> Vec<Rect> {
    (0..n).map(|i| Rect { x0: b.x0, y0: b.y0 + b.height() * i / n, x1: b.x1, y1: b.y0 + b.height() * (i + 1) / n }).collect()
}

/// 上下重疊超過較矮框這個比例的框算同一塊（斜體字兩行的 OCR 框互相疊到，分開排會兩行擠在一起）
const OVERLAP_SHARE: f32 = 0.3;
/// 推回的原字級不到最矮框高的這個比例，才算「多行字擠在一個框」
const DENSE_RATIO: f32 = 0.7;
/// 細直段：寬不到原字級這個比例、高至少是寬的 3 倍（箭頭直桿被格線切開的一段）
const STICK_W: f32 = 0.35;
/// 嚴格擦字：連通塊的寬或高超過原字級這個倍數就不是字（箭頭、括號線、格線）
const MAX_GLYPH: f32 = 2.2;

/// 上下互相重疊的框併成一個（依序比較相鄰兩框）
fn merged(boxes: &[Rect]) -> Vec<Rect> {
    let overlaps = boxes.windows(2).any(|w| {
        let o = w[0].y1.min(w[1].y1) - w[0].y0.max(w[1].y0);
        o as f32 > w[0].height().min(w[1].height()) as f32 * OVERLAP_SHARE
    });
    if !overlaps {
        return boxes.to_vec();
    }
    let u = boxes.iter().skip(1).fold(boxes[0], |a, b| Rect { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) });
    vec![u]
}

/// 可以改用多行擠一框排法的段：回傳推回的原字級；一般一行一框、或有多個分開的框的段回 None
pub fn candidate(g: &super::Group) -> Option<f32> {
    if g.unchanged || g.slant.is_some() || g.run.is_some() || !g.pieces.is_empty() || !g.glyphs.is_empty() {
        return None;
    }
    // 只限一個框（或上下重疊併成一個）：second_pass 只縮一個框，多個分開的框會被丟掉（P7f r1 審查問題 1；裁示：限單一框）
    let [b] = merged(&g.boxes)[..] else {
        return None;
    };
    let px = original_px(&[b], g.ja_em?).filter(|p| *p >= MIN_DRAW_PX)?;
    (px < b.height() as f32 * DENSE_RATIO).then_some(px)
}

/// 嚴格擦字的筆畫與字色：只留很接近字色的像素（格線、底牌的顏色差得多），丟掉不像字的連通塊；
/// 新字的顏色用留下的筆畫裡離背景最遠的三成重取（原本的字色可能被灰格線拉偏、畫出來太淡）
/// 筆畫像素（x, y, 色差）
type Stroke = (i32, i32, f32);

/// 嚴格擦字選出的字筆畫
pub struct TextStrokes {
    pub kept: Vec<(i32, i32, f32)>,
    /// 字色（外框字是字身色）
    pub color: [u8; 3],
    /// P7j：外框字（獎牌的紅字包白邊）的外框色；字身與外框兩種筆畫一起擦
    pub outline: Option<[u8; 3]>,
    /// P7j：外框字的外框與外框外陰影（字身外 1..=外框寬＋`OUTLINE_SHADOW`）；一起擦，但不算進字的範圍
    pub halo: Vec<(i32, i32, f32)>,
}

pub fn text_strokes(img: &RgbaImage, strokes: &[(i32, i32, f32)], text: [u8; 3], bg: [u8; 3], char_px: f32) -> TextStrokes {
    // 框內灰格線的像素比細細的粉紅手寫字多時，字色會取成灰色：飽和筆畫夠多就也拿它的顏色試，留下像字的筆畫多的那個
    let vivid: Vec<(i32, i32, f32)> = strokes.iter().copied().filter(|&(x, y, _)| saturation(img.get_pixel(x as u32, y as u32).0) > VIVID).collect();
    let tried: Vec<([u8; 3], Vec<Stroke>)> = std::iter::once(Some(text))
        .chain(std::iter::once((vivid.len() >= VIVID_MIN).then(|| median_of(img, &vivid)).flatten()))
        .flatten()
        .map(|c| (c, glyph_like(img, strokes, c, bg, char_px)))
        .collect();
    let color_of = |kept: &[(i32, i32, f32)], fallback: [u8; 3]| {
        let mut core = kept.to_vec();
        core.sort_by(|a, b| b.2.total_cmp(&a.2));
        core.truncate((core.len() * 3 / 10).max(1));
        median_of(img, &core).unwrap_or(fallback)
    };
    // P7j：外框字（獎牌紅字包白邊）：飽和色的字身外一圈是白邊，白邊也是字，一起擦；所有試過的顏色都擦（第三種顏色的小字）
    // 字身色要跟框外背景色差得夠遠：橘圓、藍牌上的白字，飽和色那組是底牌不是字（白字會被當成外框）
    let body_not_plate = |body: &[Stroke]| median_of(img, body).is_some_and(|c| dist(&image::Rgba([c[0], c[1], c[2], 255]), bg) > OUTLINE_BG_DIST);
    // 飽和色那組也要是字的主體（像素數不少於主色的 `OUTLINE_BODY_SHARE`）：白字在橘底上的邊緣混色只有一小撮，不算字身
    let main_len = tried.first().map_or(0, |t| t.1.len());
    let is_body = |body: &[Stroke]| body.len() as f32 >= main_len as f32 * OUTLINE_BODY_SHARE && body_not_plate(body);
    if let Some((_, body)) = tried.get(1).filter(|t| is_body(&t.1)) {
        if let Some((r, ring_color)) = outline_ring(img, body, char_px) {
            // 只擦紅字身，加上紅字下面小字範圍裡的暗色筆畫（獎牌 3 的黑色小字）；主色那組也會抓到月桂葉的深色邊，
            // 整組擦掉會讓照片修補把葉子一起重畫（審查 P7j r1 問題 1）
            let body_color = color_of(body, text);
            let lower = stroke_box(strokes).and_then(|area| super::two_tone::split_area(img, &area, body_color).2);
            let dark = |p: &Stroke| luma(img.get_pixel(p.0 as u32, p.1 as u32).0) < super::two_tone::DARK_LUMA;
            let small = lower
                .into_iter()
                .flat_map(|l| strokes.iter().copied().filter(move |p| l.rect.contains(p.0, p.1)))
                .filter(dark);
            // 飽和色那組也含金色月桂葉：只留跟字身色接近的像素
            let red = body.iter().copied().filter(|p| dist(img.get_pixel(p.0 as u32, p.1 as u32), body_color) < OUTLINE_BODY_DIST);
            let mut kept: Vec<Stroke> = red.chain(small).collect();
            kept.sort_by_key(|p| (p.0, p.1));
            kept.dedup_by_key(|p| (p.0, p.1));
            // 外框與陰影圍著這些字（下面另一色的小字也有白邊）
            let reach = r + OUTLINE_SHADOW;
            let (dist, x0, y0, w) = distance_from(&kept, reach);
            let halo = dist
                .iter()
                .enumerate()
                .filter(|(_, d)| (1..=reach).contains(*d))
                .map(|(k, _)| (k as i32 % w + x0, k as i32 / w + y0, 0.0))
                .collect();
            return TextStrokes { kept, color: body_color, outline: Some(ring_color), halo };
        }
    }
    let first = tried.into_iter().map(|t| t.1).max_by_key(|kept| kept.len()).unwrap_or_default();
    let color = color_of(&first, text);
    TextStrokes { kept: first, color, outline: None, halo: Vec::new() }
}

/// 淺色（外框白）的飽和度上限與 RGB 總和下限
const PALE_SAT: u8 = 40;
const PALE_SUM: u32 = 600;
/// 外框寬最多＝字級的這個比例
const OUTLINE_MAX: f32 = 0.2;
/// 外框字只擦跟字身色差在這以內的飽和色像素（金色月桂葉不擦）
const OUTLINE_BODY_DIST: f32 = 90.0;
/// 外框字的字身像素至少是主色的這個比例
const OUTLINE_BODY_SHARE: f32 = 0.6;
/// 外框字的字身色與框外背景色最小色差
const OUTLINE_BG_DIST: f32 = 80.0;
/// 外框外的陰影（像素）：一起擦，否則照片修補照陰影的字形補出殘影
const OUTLINE_SHADOW: i32 = 3;
/// 外框寬至少（像素）
const OUTLINE_MIN_R: i32 = 2;
/// 外框外再看這麼寬（像素），那裡要不是淺色（否則是白紙上的字）
const OUTLINE_BEYOND: i32 = 3;
/// 外框一圈至少這個比例是淺色
const OUTLINE_RING: f32 = 0.4;
/// 外框外那圈淺色比例上限
const OUTLINE_OUTSIDE: f32 = 0.35;
/// 字身至少這麼多像素才判（雜點不算）
const OUTLINE_MIN: usize = 200;

/// P7j：外框字（獎牌紅字包白邊）判定與白邊像素。字身往外逐圈（1 像素一圈）量淺色比例：
/// 找一個外框寬 r，使字身外 1..=r 圈大多是淺色、再往外 `OUTLINE_BEYOND` 圈卻不是（金色獎牌）＝白邊；
/// 白紙上的字（外面也是白）不算。回傳外框寬與白邊色
fn outline_ring(img: &RgbaImage, body: &[(i32, i32, f32)], char_px: f32) -> Option<(i32, [u8; 3])> {
    if body.len() < OUTLINE_MIN {
        return None;
    }
    let max_r = ((char_px * OUTLINE_MAX).round() as i32).max(OUTLINE_MIN_R);
    let reach = max_r + OUTLINE_BEYOND;
    let (dist, x0, y0, w) = distance_from(body, reach);
    let (iw, ih) = img.dimensions();
    let pale = |x: i32, y: i32| {
        x >= 0 && y >= 0 && (x as u32) < iw && (y as u32) < ih && {
            let p = img.get_pixel(x as u32, y as u32).0;
            saturation(p) <= PALE_SAT && p[..3].iter().map(|v| *v as u32).sum::<u32>() >= PALE_SUM
        }
    };
    // 每一圈的（像素數, 淺色數）
    let mut rings = vec![(0usize, 0usize); reach as usize + 1];
    for (k, &d) in dist.iter().enumerate() {
        if (1..=reach).contains(&d) {
            rings[d as usize].0 += 1;
            rings[d as usize].1 += pale(k as i32 % w + x0, k as i32 / w + y0) as usize;
        }
    }
    let share = |from: i32, to: i32| {
        let (n, p) = (from..=to).fold((0, 0), |(n, p), d| (n + rings[d as usize].0, p + rings[d as usize].1));
        p as f32 / n.max(1) as f32
    };
    let score = |r: i32| share(1, r) - share(r + 1, r + OUTLINE_BEYOND);
    let r = (OUTLINE_MIN_R..=max_r)
        .filter(|&r| share(1, r) >= OUTLINE_RING && share(r + 1, r + OUTLINE_BEYOND) <= OUTLINE_OUTSIDE)
        .max_by(|&a, &b| score(a).total_cmp(&score(b)))?;
    let at = |d: std::ops::RangeInclusive<i32>| {
        dist.iter().enumerate().filter(move |(_, v)| d.contains(*v)).map(move |(k, _)| (k as i32 % w + x0, k as i32 / w + y0))
    };
    let ring: Vec<(i32, i32, f32)> = at(1..=r).filter(|&(x, y)| pale(x, y)).map(|(x, y)| (x, y, 0.0)).collect();
    let color = median_of(img, &ring)?;
    Some((r, color))
}

/// 筆畫的外框
fn stroke_box(strokes: &[Stroke]) -> Option<Rect> {
    let xs = || strokes.iter().map(|p| p.0);
    let ys = || strokes.iter().map(|p| p.1);
    Some(Rect { x0: xs().min()?, y0: ys().min()?, x1: xs().max()? + 1, y1: ys().max()? + 1 })
}

fn luma(p: [u8; 4]) -> f32 {
    0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
}

/// 到字身的棋盤距離（逐圈往外擴，最遠 `reach`；更遠是 i32::MAX）。回傳（距離表, 左上 x, 左上 y, 寬）
fn distance_from(body: &[(i32, i32, f32)], reach: i32) -> (Vec<i32>, i32, i32, i32) {
    let x0 = body.iter().map(|p| p.0).min().unwrap_or(0) - reach;
    let y0 = body.iter().map(|p| p.1).min().unwrap_or(0) - reach;
    let w = body.iter().map(|p| p.0).max().unwrap_or(0) + reach + 1 - x0;
    let h = body.iter().map(|p| p.1).max().unwrap_or(0) + reach + 1 - y0;
    let mut d = vec![i32::MAX; (w * h) as usize];
    let mut frontier: Vec<(i32, i32)> = body.iter().map(|p| (p.0 - x0, p.1 - y0)).collect();
    frontier.iter().for_each(|&(x, y)| d[(y * w + x) as usize] = 0);
    for step in 1..=reach {
        let mut next = Vec::new();
        for &(x, y) in &frontier {
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0 && ny >= 0 && nx < w && ny < h && d[(ny * w + nx) as usize] == i32::MAX {
                    d[(ny * w + nx) as usize] = step;
                    next.push((nx, ny));
                }
            }
        }
        frontier = next;
    }
    (d, x0, y0, w)
}

/// 離留下的字筆畫超過這麼多像素的其他筆畫（箭頭、格線、大括號、底牌邊）要保護，光暈不可擦到它們
const GUARD_GAP: i32 = 2;

/// 嚴格擦字要保護的像素：是筆畫（離背景夠遠）但不是字、也不貼著字
pub fn guard(strokes: &[(i32, i32, f32)], kept: &[(i32, i32, f32)]) -> Vec<(i32, i32)> {
    let text: std::collections::HashSet<(i32, i32)> = kept.iter().map(|p| (p.0, p.1)).collect();
    let close = |x: i32, y: i32| (-GUARD_GAP..=GUARD_GAP).any(|dy| (-GUARD_GAP..=GUARD_GAP).any(|dx| text.contains(&(x + dx, y + dy))));
    strokes.iter().filter(|p| !close(p.0, p.1)).map(|p| (p.0, p.1)).collect()
}

/// 飽和度超過這個算有顏色的筆畫（粉紅、橘）
const VIVID: u8 = 70;
/// 有顏色的筆畫至少要這麼多像素才拿來試字色
const VIVID_MIN: usize = 30;

fn saturation(p: [u8; 4]) -> u8 {
    p[..3].iter().max().unwrap_or(&0) - p[..3].iter().min().unwrap_or(&0)
}

fn median_of(img: &RgbaImage, pts: &[(i32, i32, f32)]) -> Option<[u8; 3]> {
    if pts.is_empty() {
        return None;
    }
    let mut ch: [Vec<u8>; 3] = Default::default();
    for &(x, y, _) in pts {
        let p = img.get_pixel(x as u32, y as u32).0;
        (0..3).for_each(|k| ch[k].push(p[k]));
    }
    Some([0, 1, 2].map(|k| {
        ch[k].sort_unstable();
        ch[k][ch[k].len() / 2]
    }))
}

/// 離字色不到「字色與背景距離」的這個比例才算字的像素
const NEAR_TEXT: f32 = 0.5;

fn glyph_like(img: &RgbaImage, strokes: &[(i32, i32, f32)], text: [u8; 3], bg: [u8; 3], char_px: f32) -> Vec<(i32, i32, f32)> {
    let gap = dist(&image::Rgba([bg[0], bg[1], bg[2], 255]), text);
    let near: Vec<(i32, i32, f32)> = strokes
        .iter()
        .copied()
        .filter(|&(x, y, _)| dist(img.get_pixel(x as u32, y as u32), text) < gap * NEAR_TEXT)
        // P7h：字色鮮豔時，飽和度不到字色一半的不算字（粉紅手寫字貼著的棕色斜線：圖 5「差這麼多」斜線被擦）
        .filter(|&(x, y, _)| {
            let ts = saturation([text[0], text[1], text[2], 255]) as u32;
            ts <= VIVID as u32 || saturation(img.get_pixel(x as u32, y as u32).0) as u32 * 2 >= ts
        })
        .collect();
    let (Some(x0), Some(y0)) = (near.iter().map(|p| p.0).min(), near.iter().map(|p| p.1).min()) else {
        return near;
    };
    let w = (near.iter().map(|p| p.0).max().unwrap_or(x0) - x0 + 1) as usize;
    let h = (near.iter().map(|p| p.1).max().unwrap_or(y0) - y0 + 1) as usize;
    let mut all = vec![false; w * h];
    near.iter().for_each(|p| all[(p.1 - y0) as usize * w + (p.0 - x0) as usize] = true);
    let keep = text_pixels(&all, w, h, char_px);
    near.into_iter().filter(|p| keep[(p.1 - y0) as usize * w + (p.0 - x0) as usize]).collect()
}

/// 一個連通塊：像素、外框（格子座標 x0, y0, x1, y1）、是否貼著被拿掉的線
struct Blob {
    pixels: Vec<usize>,
    bbox: (usize, usize, usize, usize),
    touches_line: bool,
}

fn blobs(all: &[bool], on: &[bool], w: usize, h: usize) -> Vec<Blob> {
    let is_line = |i: usize| all[i] && !on[i];
    let touches = |i: usize| {
        let (x, y) = (i % w, i / w);
        [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)]
            .into_iter()
            .flatten()
            .any(is_line)
    };
    components(on, w, h)
        .into_iter()
        .map(|pixels| {
            let xs = || pixels.iter().map(|i| i % w);
            let ys = || pixels.iter().map(|i| i / w);
            let bbox = (xs().min().unwrap_or(0), ys().min().unwrap_or(0), xs().max().unwrap_or(0), ys().max().unwrap_or(0));
            let touches_line = pixels.iter().any(|i| touches(*i));
            Blob { pixels, bbox, touches_line }
        })
        .collect()
}

/// 細長的塊（長度超過一個字、粗不到長度的 1/LINE_ASPECT）是線段：格線交叉處切斷的箭頭桿
const LINE_ASPECT: usize = 6;
/// 字的範圍往外放寬原字級的這個比例
const TEXT_AREA_MARGIN: f32 = 0.15;
/// 長邊超過原字級這個倍數、像素又少到像一筆畫的塊是線（大括號的弧、斜的箭頭桿），不是字
const STROKE_LONG: f32 = 1.2;
/// 一筆畫的像素約是「長邊×筆畫寬」；少於這個倍數就當一筆畫
const ONE_STROKE: f32 = 1.8;

/// 是字的像素：先拿掉長直線；不貼線、大小像字、不是單一長筆畫的塊是確定的字，圈出字的範圍；
/// 貼著線的塊（碰到箭頭的「す」）整塊在字的範圍內才算字；拿掉的長直線也只有在字的範圍內的才算（「一」的橫畫）
fn text_pixels(all: &[bool], w: usize, h: usize, char_px: f32) -> Vec<bool> {
    let on = without_long_runs(all, w, h, (char_px * LONG_RUN) as usize);
    let limit = (char_px * MAX_GLYPH) as usize;
    let len = char_px as usize;
    let pen = stroke_width(all, w);
    let glyph_sized = |b: &Blob| {
        let (bw, bh) = (b.bbox.2 - b.bbox.0 + 1, b.bbox.3 - b.bbox.1 + 1);
        let long = bw.max(bh) as f32;
        let thin = (bw >= len && bh * LINE_ASPECT <= bw) || (bh >= len && bw * LINE_ASPECT <= bh);
        let one_stroke = long >= char_px * STROKE_LONG && (b.pixels.len() as f32) < long * pen * ONE_STROKE;
        // 「一」也是細長的：只有貼著線的細長塊才算線段
        bw <= limit && bh <= limit && !(thin && b.touches_line) && !one_stroke
    };
    let found = blobs(all, &on, w, h);
    // 扁平的細橫段（大括號的一小段、「一」）不能用來圈字的範圍，在範圍內才算字；
    // P7h：細直段也一樣（箭頭的直桿被格線切成一段段，每段跟字一樣高：圖 5「差這麼多」範圍被撐到箭頭、箭頭被擦）
    let flat = |b: &Blob| {
        let (bw, bh) = (b.bbox.2 - b.bbox.0 + 1, b.bbox.3 - b.bbox.1 + 1);
        (bh as f32 <= pen * 2.0 && bw >= bh * 3) || ((bw as f32) <= char_px * STICK_W && bh >= bw * 3)
    };
    let m = (char_px * TEXT_AREA_MARGIN) as usize;
    let Some(a) = found
        .iter()
        .filter(|b| glyph_sized(b) && !b.touches_line && !flat(b))
        .map(|b| b.bbox)
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
    else {
        return vec![false; w * h];
    };
    let in_area = |x: usize, y: usize| x + m >= a.0 && y + m >= a.1 && x <= a.2 + m && y <= a.3 + m;
    let mut keep = vec![false; w * h];
    found
        .iter()
        .filter(|b| glyph_sized(b) && ((!b.touches_line && !flat(b)) || (in_area(b.bbox.0, b.bbox.1) && in_area(b.bbox.2, b.bbox.3))))
        .for_each(|b| b.pixels.iter().for_each(|i| keep[*i] = true));
    (0..w * h).filter(|&i| all[i] && !on[i] && in_area(i % w, i / w)).for_each(|i| keep[i] = true);
    keep
}

/// 筆畫寬：所有橫向連續段長度的中位數（至少 1）
fn stroke_width(on: &[bool], w: usize) -> f32 {
    let mut runs = Vec::new();
    for row in on.chunks(w) {
        let mut n = 0;
        for &v in row.iter().chain([false].iter()) {
            if v {
                n += 1;
            } else if n > 0 {
                runs.push(n);
                n = 0;
            }
        }
    }
    runs.sort_unstable();
    runs.get(runs.len() / 2).copied().unwrap_or(1).max(1) as f32
}

/// 直或橫連續超過原字級這個倍數的筆畫是線（箭頭桿、格線），不是手寫字
const LONG_RUN: f32 = 1.5;

/// 拿掉直向或橫向連續太長的像素：字碰到箭頭桿時，兩者才分得開
fn without_long_runs(on: &[bool], w: usize, h: usize, limit: usize) -> Vec<bool> {
    let mut long = vec![false; on.len()];
    let mut mark = |idx: &[usize]| {
        let mut start = 0;
        for k in 0..=idx.len() {
            if k == idx.len() || !on[idx[k]] {
                if k - start > limit {
                    idx[start..k].iter().for_each(|i| long[*i] = true);
                }
                start = k + 1;
            }
        }
    };
    (0..h).for_each(|y| mark(&(0..w).map(|x| y * w + x).collect::<Vec<_>>()));
    (0..w).for_each(|x| mark(&(0..h).map(|y| y * w + x).collect::<Vec<_>>()));
    on.iter().zip(&long).map(|(o, l)| *o && !l).collect()
}

/// 第二輪（第一輪照一般方式排不下）：多行擠一框的段記下推回的原字級（之後嚴格擦字、分行排），
/// 框縮到實際手寫字的範圍（框是 Claude 估的，常含下面的大括號、旁邊的箭頭），新字才排在原字的位置、不壓到保留下來的線。
/// 只給第一輪放不下的段用：原本排得下的段照舊（嚴格擦字會漏掉照片上的字、斜線上的字）
/// P7h：整塊區域的段第一輪就推回原字級的條件：推回後原文至少兩行、而且不是直書的窄長框
/// （一行的標籤推回只會把字縮小：圖 6「低亮度モード」；直書「コンパクトヘッド」會被拆成橫的兩截）
pub fn multi_row_block(g: &super::Group) -> bool {
    let Some(px) = candidate(g) else { return false };
    merged(&g.boxes).first().is_some_and(|b| b.height() <= b.width() * 2 && rows(b, px) >= 2)
}

/// 底牌形狀量測的細帶高（像素）
const PLATE_STRIP: i32 = 4;
/// 一欄在細帶裡至少這個比例的像素是底牌色或字筆畫，才算在底牌內
const PLATE_SHARE: f32 = 0.6;
/// 擦字遮罩裡算字筆畫的值（PROTECTED=128 是保護，不算）
const STROKE_MARK: u8 = 200;
/// 接近底牌色的色差上限
const PLATE_NEAR: f32 = 40.0;

/// P7i：量 `b` 範圍內底牌的形狀：每條細帶取包含框中心、接近底牌色（框內像素中位數）或已標為字筆畫（`strokes` 遮罩）的連續欄。
/// 每條都跟框一樣寬（方形底、格線紙）回空，排字照舊
pub fn plate_shape(img: &RgbaImage, b: &Rect, strokes: &image::GrayImage) -> Vec<Rect> {
    let pts: Vec<(i32, i32, f32)> = (b.y0..b.y1).flat_map(|y| (b.x0..b.x1).map(move |x| (x, y, 0.0))).collect();
    let Some(color) = median_of(img, &pts) else { return Vec::new() };
    let mid = (b.x0 + b.x1) / 2;
    let strips: Vec<Rect> = (b.y0..b.y1)
        .step_by(PLATE_STRIP as usize)
        .map(|y0| {
            let y1 = (y0 + PLATE_STRIP).min(b.y1);
            let on = |x: i32| {
                let near = (y0..y1)
                    .filter(|y| strokes.get_pixel(x as u32, *y as u32).0[0] > STROKE_MARK || dist(img.get_pixel(x as u32, *y as u32), color) < PLATE_NEAR)
                    .count();
                near as f32 >= (y1 - y0) as f32 * PLATE_SHARE
            };
            let x0 = (b.x0..mid).rev().find(|x| !on(*x)).map_or(b.x0, |x| x + 1);
            let x1 = (mid..b.x1).find(|x| !on(*x)).unwrap_or(b.x1);
            Rect { x0, y0, x1, y1 }
        })
        .collect();
    if strips.iter().all(|s| s.x0 == b.x0 && s.x1 == b.x1) {
        return Vec::new();
    }
    strips
}

/// 每行左右裁到這行高度內所有細帶的底牌範圍（取最窄）；沒有形狀或裁完太窄就照原行
fn clip_rows(rows: &[Rect], plate: &[Rect]) -> Vec<Rect> {
    rows.iter()
        .map(|r| {
            let over: Vec<&Rect> = plate.iter().filter(|s| s.y1 > r.y0 && s.y0 < r.y1).collect();
            let x0 = over.iter().map(|s| s.x0).max().map_or(r.x0, |x| x.max(r.x0));
            let x1 = over.iter().map(|s| s.x1).min().map_or(r.x1, |x| x.min(r.x1));
            if x1 - x0 < r.width() / 2 { *r } else { Rect { x0, x1, ..*r } }
        })
        .collect()
}

pub fn second_pass(img: &RgbaImage, g: &super::Group) -> super::Group {
    let Some(px) = candidate(g) else {
        return g.clone();
    };
    let with_px = super::Group { text_px: Some(px), ..g.clone() };
    let b = merged(&g.boxes)[0];
    let mut scratch = image::GrayImage::new(img.width(), img.height());
    let marked = super::mask::mark_text_strict(img, &b, super::mask::PAD, px as i32, px, &mut scratch);
    let Some(tight) = marked.text_area else {
        return with_px;
    };
    // 縮得太小（只抓到幾個點）就照舊用原框
    if marked.outline.is_none() && (tight.width() < b.width() / 2 || tight.height() < b.height() / 3) {
        return with_px;
    }
    if marked.outline.is_some() {
        // P7j：外框字（獎牌）：字身只取紅字那幾列（上面的小字是別段），下面另一色的小字另外排
        // 框照舊是整個擦字範圍（重畫時照框擦字）；新字排在 `text`
        // 外框字不縮框：只擦字身後縮出來的框比原字小，重畫時照小框再擦一次會漏擦（審查 P7j r1 修正時發現）
        let (upper, lines, lower) = super::two_tone::split_area(img, &b, marked.text_color);
        let outline = marked.outline.map(|color| super::outline::Outline { color, area: b, text: upper, lines });
        return super::Group { boxes: vec![b], outline, lower, ..with_px };
    }
    super::Group { boxes: vec![tight], plate: plate_shape(img, &tight, &scratch), ..with_px }
}

/// 退回排法：原文推回的字級當上限、框照那個字級分行；用到的行比分出來的少時，
/// 改分成實際用到的行數重排（字在框內上下置中，不擠在上面幾行）
/// `text_px`：縮框時已推回的原字級（框只有字那麼高，行數用框高÷字級）
/// 推回原字級排字的條件：已推回的字級（P7f），與底牌形狀（P7i，空＝不限）
#[derive(Clone, Copy, Default)]
pub struct Fit<'a> {
    pub text_px: Option<f32>,
    pub plate: &'a [Rect],
}

pub fn layout(font: &FontRef, text: &str, boxes: &[Rect], align: Align, cap: f32, em: f32, fit: Fit) -> Option<Layout> {
    let Fit { text_px, plate } = fit;
    let boxes = &merged(boxes);
    let px = text_px.or_else(|| original_px(boxes, em)).filter(|p| *p >= MIN_DRAW_PX)?.min(cap);
    let lines = match text_px {
        Some(tp) => boxes.iter().flat_map(|b| even_rows(b, ((b.height() as f32 / tp).round() as i32).max(1))).collect(),
        None => split(boxes, px),
    };
    let first = typeset::layout_wrapped(font, text, &lines, align, px)?;
    if boxes.len() != 1 {
        return Some(first);
    }
    let best = if first.lines_used >= lines.len() {
        first
    } else {
        let fewer = even_rows(&boxes[0], first.lines_used.max(1) as i32);
        typeset::layout_wrapped(font, text, &fewer, align, first.px).unwrap_or(first)
    };
    if plate.is_empty() {
        return Some(best);
    }
    // P7i：行數照不裁時排出的，每行再裁到底牌內，放不下就縮字（不多分一行，免得「300mm～400mm」被拆開）
    let in_plate = |n: usize| {
        let free = even_rows(&boxes[0], n.max(1) as i32);
        let rows = clip_rows(&free, plate);
        typeset::layout_wrapped(font, text, &rows, align, best.px).map(|l| if align == Align::Center { keep_axis(font, l, &free, &rows) } else { l })
    };
    let Some(clipped) = in_plate(best.lines_used) else {
        return Some(best);
    };
    // 裁窄後縮了字、用的行數變少：照實際行數重分，上下才置中
    if clipped.lines_used < best.lines_used {
        return in_plate(clipped.lines_used).or(Some(clipped));
    }
    Some(clipped)
}

/// P7i 質詢 1：置中的行照整框的中軸置中（各行對齊同一條中軸，跟原圖一樣），
/// 碰到底牌邊（圓角）才往內推，只推需要的距離；`rows[k]` 是第 k 行裁過的範圍、`free[k]` 是沒裁的
fn keep_axis(font: &FontRef, l: Layout, free: &[Rect], rows: &[Rect]) -> Layout {
    use ab_glyph::{Font, ScaleFont};
    let mut bases: Vec<f32> = l.glyphs.iter().map(|g| g.baseline).collect();
    bases.sort_by(f32::total_cmp);
    bases.dedup();
    let adv = |g: &typeset::Placed| font.as_scaled(g.size.unwrap_or(l.px)).h_advance(font.glyph_id(g.ch));
    let shift: Vec<(f32, f32)> = bases
        .iter()
        .enumerate()
        .filter_map(|(k, b)| {
            let (row, whole) = (rows.get(k)?, free.get(k)?);
            let line: Vec<&typeset::Placed> = l.glyphs.iter().filter(|g| g.baseline == *b).collect();
            let left = line.iter().map(|g| g.x).fold(f32::MAX, f32::min);
            let right = line.iter().map(|g| g.x + adv(g)).fold(f32::MIN, f32::max);
            let w = right - left;
            let axis = (whole.x0 + whole.x1) as f32 / 2.0;
            let start = (axis - w / 2.0).min(row.x1 as f32 - w).max(row.x0 as f32);
            Some((*b, start - left))
        })
        .collect();
    let glyphs = l
        .glyphs
        .iter()
        .map(|g| {
            let d = shift.iter().find(|(b, _)| *b == g.baseline).map_or(0.0, |s| s.1);
            typeset::Placed { x: g.x + d, ..g.clone() }
        })
        .collect();
    Layout { glyphs, ..l }
}

#[cfg(test)]
#[path = "density_tests.rs"]
mod tests;
