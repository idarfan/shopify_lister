//! 字的實際範圍（使用者裁示 2026-12-07）：OCR 框常偏移或切到字邊（實測偏 10～15 像素），
//! Claude 給的大約範圍更粗。這裡依筆畫找出字真正的上下左右邊界，換字與排字都以它為準，
//! 擦字時再往外加寬 `mask::PAD`（4～6 像素）。
//! 做法：外圈取背景色、框內 Otsu 分出筆畫並取字色；在框外一圈搜尋區內，跟字色相近的像素連成塊，
//! 碰到框內筆畫的塊算字（補回被切掉的字邊），框旁邊的小塊（例：句尾「。」）也算；碰到搜尋區邊緣的大塊是背景物件，只取框內部分。

use super::mask::{dist, median_color, otsu, Rect, MAX_THRESHOLD, MIN_THRESHOLD};
use image::RgbaImage;

/// 背景取樣圈的寬度
const RING: i32 = 3;
/// OCR 框左右多搜尋行高的這個倍數（補句尾標點、偏移）
const SEARCH_X: f32 = 1.6;
/// OCR 框上下多搜尋行高的這個倍數
const SEARCH_Y: f32 = 0.35;
/// Claude 給的大約範圍往外多搜尋（範圍高度的倍數，至少 8 像素）
const REGION_MARGIN: f32 = 0.15;
/// 算字的像素離字色要比離背景色近這麼多（倍數）：淡色裝飾線（標題下的筆刷線）介於兩者之間，不算字；
/// 反鋸齒的字邊會漏掉，擦字時的擴張會蓋到
const INK_RATIO: f32 = 0.6;
/// 第二種字色（例：白字行裡的橘色數字）離背景至少是主字色離背景的這個倍數才算字（淡色裝飾線約 0.3）
const SECOND_INK_RATIO: f32 = 0.55;
/// 一塊筆畫至少這麼多成在框內才算框裡的字
const SEED_SHARE: usize = 3;
/// 分行：連續這麼多列沒有筆畫就算行間
const ROW_GAP: i32 = 3;

struct Search {
    area: Rect,
    seed: Rect,
    /// 碰到搜尋區邊緣的大塊（照片、色塊）只取這個框內的部分，不讓框變大
    clip: Rect,
    /// 小塊要落在這個高度範圍內才算同一行的字
    band: (i32, i32),
    max_small: i32,
    /// 行高（框外同行字判定用）
    line_h: i32,
}

/// 一塊相連的筆畫
struct Blob {
    pixels: Vec<(i32, i32)>,
    bounds: Rect,
    touches_edge: bool,
    seeded: bool,
}

fn ring_background(img: &RgbaImage, area: &Rect) -> [u8; 3] {
    let (w, h) = img.dimensions();
    let outer = area.expand(RING, w, h);
    let mut px = Vec::new();
    for y in outer.y0..outer.y1 {
        for x in outer.x0..outer.x1 {
            if !area.contains(x, y) {
                let p = img.get_pixel(x as u32, y as u32).0;
                px.push([p[0], p[1], p[2]]);
            }
        }
    }
    median_color(px)
}

/// 框內的筆畫門檻與字色（色差最大的三成筆畫的中位數）；框內沒有筆畫回 None
fn text_color(img: &RgbaImage, rect: &Rect, bg: [u8; 3]) -> Option<(f32, [u8; 3])> {
    let mut ds = Vec::new();
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            ds.push((x, y, dist(img.get_pixel(x as u32, y as u32), bg)));
        }
    }
    if ds.is_empty() {
        return None;
    }
    let values: Vec<f32> = ds.iter().map(|d| d.2).collect();
    let dark_bg = 0.299 * (bg[0] as f32) + 0.587 * (bg[1] as f32) + 0.114 * (bg[2] as f32) < 80.0;
    let threshold = if dark_bg { otsu(&values).clamp(MIN_THRESHOLD, MAX_THRESHOLD) } else { otsu(&values).max(MIN_THRESHOLD) };
    let mut strokes: Vec<&(i32, i32, f32)> = ds.iter().filter(|d| d.2 > threshold).collect();
    if strokes.is_empty() {
        return None;
    }
    strokes.sort_by(|a, b| b.2.total_cmp(&a.2));
    let core = strokes.iter().take((strokes.len() * 3 / 10).max(1)).map(|&&(x, y, _)| {
        let p = img.get_pixel(x as u32, y as u32).0;
        [p[0], p[1], p[2]]
    });
    Some((threshold, median_color(core.collect())))
}

/// 搜尋區內跟字色相近的像素，8 向相連成塊
fn blobs(img: &RgbaImage, s: &Search, bg: [u8; 3], threshold: f32, color: [u8; 3]) -> Vec<Blob> {
    let a = &s.area;
    let (w, h) = (a.width() as usize, a.height() as usize);
    let at = |x: i32, y: i32| (y - a.y0) as usize * w + (x - a.x0) as usize;
    let mut ink = vec![false; w * h];
    for y in a.y0..a.y1 {
        for x in a.x0..a.x1 {
            let p = img.get_pixel(x as u32, y as u32);
            let d_bg = dist(p, bg);
            // 混色行（白標籤＋橘數字）：第二種字色離主字色遠，但離背景夠遠（飽和色）也算字；
            // 淡色裝飾線離背景近，不會被算進來
            let bg_to_text = dist(&image::Rgba([bg[0], bg[1], bg[2], 255]), color);
            ink[at(x, y)] = d_bg > threshold && (dist(p, color) < INK_RATIO * d_bg || d_bg > SECOND_INK_RATIO * bg_to_text);
        }
    }
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    for y in a.y0..a.y1 {
        for x in a.x0..a.x1 {
            if !ink[at(x, y)] || seen[at(x, y)] {
                continue;
            }
            seen[at(x, y)] = true;
            let mut stack = vec![(x, y)];
            let mut pixels = Vec::new();
            while let Some((cx, cy)) = stack.pop() {
                pixels.push((cx, cy));
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let (nx, ny) = (cx + dx, cy + dy);
                        if a.contains(nx, ny) && ink[at(nx, ny)] && !seen[at(nx, ny)] {
                            seen[at(nx, ny)] = true;
                            stack.push((nx, ny));
                        }
                    }
                }
            }
            out.push(blob(pixels, s));
        }
    }
    out
}

fn blob(pixels: Vec<(i32, i32)>, s: &Search) -> Blob {
    let bounds = bounds_of(&pixels).unwrap_or(Rect { x0: 0, y0: 0, x1: 0, y1: 0 });
    let a = &s.area;
    let touches_edge = bounds.x0 <= a.x0 || bounds.y0 <= a.y0 || bounds.x1 >= a.x1 || bounds.y1 >= a.y1;
    // 一塊筆畫要有夠多在框內才算這行的字（OCR 框偏移時會蓋到下一行字的頂端）
    let inside = pixels.iter().filter(|&&(x, y)| s.seed.contains(x, y)).count();
    let seeded = inside * 10 >= pixels.len() * SEED_SHARE;
    Blob { pixels, bounds, touches_edge, seeded }
}

fn bounds_of(pixels: &[(i32, i32)]) -> Option<Rect> {
    Some(Rect {
        x0: pixels.iter().map(|p| p.0).min()?,
        y0: pixels.iter().map(|p| p.1).min()?,
        x1: pixels.iter().map(|p| p.0).max()? + 1,
        y1: pixels.iter().map(|p| p.1).max()? + 1,
    })
}

/// 留下算是字的像素：碰到種子區的塊（碰到搜尋區邊緣的只取種子區內），或落在同一行高度內的小塊
fn keep(blobs: Vec<Blob>, s: &Search) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    for b in blobs {
        if b.touches_edge {
            if b.seeded {
                out.extend(b.pixels.into_iter().filter(|&(x, y)| s.clip.contains(x, y)));
            }
            continue;
        }
        let mid = (b.bounds.y0 + b.bounds.y1) / 2;
        // 小塊（句尾標點）或框外同行的一個字（色帶兩端被 OCR 框切掉的字：
        // 高度跟行高相近、寬度不超過一個字多一點，照片大塊不會符合）
        // 框外小塊要貼著字框（句尾標點）：離框太遠的是列首圖示裡的圖形，
        // 吃進來會把框左緣拉到圖示上、新字壓圖示（規格清單實例）
        let near_seed = b.bounds.x1 >= s.seed.x0 - s.line_h * 7 / 20
            && b.bounds.x0 <= s.seed.x1 + s.line_h * 7 / 20;
        let small = mid >= s.band.0
            && mid <= s.band.1
            && near_seed
            && (b.bounds.height() <= s.max_small
                || (b.bounds.height() * 10 <= s.line_h * 11 && b.bounds.width() * 5 <= s.line_h * 6));
        if b.seeded || small {
            out.extend(b.pixels);
        }
    }
    out
}

/// 校正後的框不可越過同一列別組的框（同一行黑字段接橘字段時，各自校正會互相吃進去）
pub fn clip_to_neighbours(refined: Rect, ocr: &Rect, others: &[Rect]) -> Rect {
    // 真正同一列：垂直中心落在對方框內（上一行的段框與大標頂端重疊不算同列，
    // 否則大標左緣會被上一段裁掉一截）
    let same_row = |o: &Rect| {
        let overlap = o.y1.min(ocr.y1) - o.y0.max(ocr.y0);
        overlap * 2 >= o.height().min(ocr.height())
            && (o.y0 + o.y1) / 2 >= ocr.y0
            && (o.y0 + o.y1) / 2 < ocr.y1
            && (ocr.y0 + ocr.y1) / 2 >= o.y0
            && (ocr.y0 + ocr.y1) / 2 < o.y1
    };
    let same_column = |o: &Rect| o.x1.min(ocr.x1) > o.x0.max(ocr.x0);
    // 上下行（行距很密的段落）：校正後不可越過兩行框的中線（實例：B0DGLNL2H1 圖 7 一行吃進上下行，字被放大、疊在一起）
    let refined = others.iter().filter(|o| !same_row(o) && same_column(o)).fold(refined, |r, o| {
        if o.y0 + o.y1 >= ocr.y0 + ocr.y1 {
            Rect { y1: r.y1.min((ocr.y1 + o.y0 + 1) / 2), ..r }
        } else {
            Rect { y0: r.y0.max((o.y1 + ocr.y0) / 2), ..r }
        }
    });
    others.iter().filter(|o| same_row(o)).fold(refined, |r, o| {
        if o.x0 >= ocr.x1 - 2 {
            Rect { x1: r.x1.min(o.x0), ..r }
        } else if o.x1 <= ocr.x0 + 2 {
            Rect { x0: r.x0.max(o.x1), ..r }
        } else {
            r
        }
    })
}

fn find(img: &RgbaImage, s: &Search) -> Vec<(i32, i32)> {
    if s.area.width() <= 0 || s.area.height() <= 0 || s.seed.width() <= 0 || s.seed.height() <= 0 {
        return Vec::new();
    }
    let bg = ring_background(img, &s.area);
    let Some((threshold, color)) = text_color(img, &s.seed, bg) else {
        return Vec::new();
    };
    keep(blobs(img, s, bg, threshold, color), s)
}

/// OCR 框 → 緊貼筆畫的框（含被切掉的字邊與句尾標點）；框內找不到筆畫回原框
pub fn refine_line(img: &RgbaImage, rect: &Rect) -> Rect {
    let (w, h) = img.dimensions();
    let lh = rect.height().max(1);
    let (mx, my) = ((lh as f32 * SEARCH_X) as i32, (lh as f32 * SEARCH_Y) as i32);
    let area = Rect { x0: (rect.x0 - mx).max(0), y0: (rect.y0 - my).max(0), x1: (rect.x1 + mx).min(w as i32), y1: (rect.y1 + my).min(h as i32) };
    let seed = rect.expand(super::mask::PAD, w, h);
    let s = Search { area, seed, clip: *rect, band: (rect.y0, rect.y1), max_small: lh * 3 / 5, line_h: lh };
    let pixels = find(img, &s);
    match bounds_of(&pixels) {
        // 字在色塊（底牌）上：找到的「筆畫」其實是整塊底牌，照用 OCR 框（實例：圖 17 粉紅底牌被當成字整塊擦掉）
        Some(b) if encloses(&b, rect) && pixels.len() as f32 >= PLATE_COVERAGE * (b.width() * b.height()) as f32 => *rect,
        // 校正後比 OCR 框窄/矮太多＝有一種字色沒被認出來（混色行截短），照用 OCR 框，擦字範圍才蓋得住
        Some(b) if b.width() * 4 < rect.width() * 3 || b.height() * 10 < rect.height() * 7 => *rect,
        // 擴張上限：OCR 框常把行首/行尾字切掉大半（色帶兩端殘影、大標左緣被切、
        // 「10万本」只框到「万本」），左右放寬到 1.4 行高才蓋得住；筆畫判定已要求
        // 跟字色相近或飽和第二字色，照片亮部吃進來的機率低。上下 0.4 行高
        // （橘數字比標籤高，頂端殘影）。垂直範圍與原框取聯集：基線中心不漂移，
        // 列與圖示的對齊照原圖
        Some(b) => {
            // 中心偏太多＝OCR 框本身偏移，照筆畫框走，不取聯集（會吞到下一行）
            let centred = ((b.y0 + b.y1) - (rect.y0 + rect.y1)).abs() * 5 <= rect.height();
            Rect {
                x0: b.x0.max(rect.x0 - rect.height() * 7 / 5),
                y0: if centred { b.y0.max(rect.y0 - rect.height() * 2 / 5).min(rect.y0) } else { b.y0.max(rect.y0 - rect.height() * 2 / 5) },
                x1: b.x1.min(rect.x1 + rect.height() * 7 / 5),
                y1: if centred { b.y1.min(rect.y1 + rect.height() * 2 / 5).max(rect.y1) } else { b.y1.min(rect.y1 + rect.height() * 2 / 5) },
            }
        }
        None => *rect,
    }
}

/// 四邊都比 OCR 框大（底牌把字整個包住）
fn encloses(outer: &Rect, inner: &Rect) -> bool {
    outer.x0 < inner.x0 && outer.y0 < inner.y0 && outer.x1 > inner.x1 && outer.y1 > inner.y1
}

/// 找到的筆畫佔外框比例到這裡就算底牌（粗體字實測最多 0.38）
const PLATE_COVERAGE: f32 = 0.6;

/// Claude 給的大約範圍（OCR 沒抓到的大字標題等）→ 每一行字的緊貼框；找不到筆畫回空
pub fn rows_in_region(img: &RgbaImage, region: &Rect) -> Vec<Rect> {
    let (w, h) = img.dimensions();
    let m = ((region.height() as f32 * REGION_MARGIN) as i32).max(8);
    let area = region.expand(m, w, h);
    // 左右不夾在 region 內：Claude 範圍常比色帶文字窄，兩端字被夾掉留殘影；
    // 上下仍夾，避免吃進上下行
    let clip = Rect { x0: area.x0, y0: region.y0, x1: area.x1, y1: region.y1 };
    let s = Search { area, seed: area, clip, band: (area.y0, area.y1), max_small: area.height(), line_h: area.height() };
    let rows = split_rows(find(img, &s));
    // 裁示 56：比最高字列矮很多的列是雜訊（實例：B0HFJBNHFL 圖 7「配合」字列高 168，旁邊多出高 15、2 的列，
    // 譯文被分到雜訊列縮成很小）；丟掉
    let tallest = rows.iter().map(Rect::height).max().unwrap_or(0);
    rows.into_iter().filter(|r| r.height() * NOISE_ROW_RATIO >= tallest).collect()
}

/// 字列高不到最高字列的 1/NOISE_ROW_RATIO 就當雜訊
const NOISE_ROW_RATIO: i32 = 4;

/// 依水平投影分行：連續 ROW_GAP 列沒有筆畫就斷開
fn split_rows(pixels: Vec<(i32, i32)>) -> Vec<Rect> {
    let Some(all) = bounds_of(&pixels) else {
        return Vec::new();
    };
    let mut count = vec![0usize; all.height() as usize];
    for &(_, y) in &pixels {
        count[(y - all.y0) as usize] += 1;
    }
    let mut ranges = Vec::new();
    let (mut start, mut gap) = (None, 0);
    for (i, n) in count.iter().enumerate() {
        let y = all.y0 + i as i32;
        match (*n > 0, start) {
            (true, None) => (start, gap) = (Some(y), 0),
            (true, Some(_)) => gap = 0,
            (false, Some(s)) => {
                gap += 1;
                if gap >= ROW_GAP {
                    ranges.push((s, y - gap + 1));
                    start = None;
                }
            }
            (false, None) => {}
        }
    }
    if let Some(s) = start {
        ranges.push((s, all.y1 - gap));
    }
    ranges
        .into_iter()
        .filter_map(|(y0, y1)| bounds_of(&pixels.iter().copied().filter(|p| p.1 >= y0 && p.1 < y1).collect::<Vec<_>>()))
        .collect()
}

#[cfg(test)]
#[path = "glyph_tests.rs"]
mod tests;
