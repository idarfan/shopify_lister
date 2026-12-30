//! 文字遮罩（P6b）：在一個文字框內，依顏色分出「字的筆畫」與「背景」，只標出筆畫（不是整塊框）。
//! 背景色取框外一圈的中位數；與背景色差距大於門檻（Otsu 自動決定，至少 MIN_THRESHOLD）的像素算筆畫，再擴張幾個像素蓋住反鋸齒邊。

use image::{GrayImage, Luma, Rgba, RgbaImage};

/// 文字框（像素，含 x0／y0，不含 x1／y1）
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Rect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        self.x1 - self.x0
    }
    pub fn height(&self) -> i32 {
        self.y1 - self.y0
    }
    /// 往外擴（不夾在圖內；用的地方自己夾）
    pub fn expand_by(&self, by: i32) -> Rect {
        Rect {
            x0: self.x0 - by,
            y0: self.y0 - by,
            x1: self.x1 + by,
            y1: self.y1 + by,
        }
    }
    pub(super) fn expand(&self, by: i32, w: u32, h: u32) -> Rect {
        Rect {
            x0: (self.x0 - by).max(0),
            y0: (self.y0 - by).max(0),
            x1: (self.x1 + by).min(w as i32),
            y1: (self.y1 + by).min(h as i32),
        }
    }
    pub(super) fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }
}

/// 字的框往外多取幾個像素才蓋得到邊緣（使用者裁示 4～6 像素）
pub(crate) const PAD: i32 = 5;
/// 背景取樣圈的寬度
const RING: i32 = 3;
/// 筆畫邊緣反鋸齒與 JPEG 色暈的擴張半徑
const DILATE: i32 = 3;
/// 色差門檻下限：低於這個的視為背景紋理（紙紋、螢光筆淡底）
pub(super) const MIN_THRESHOLD: f32 = 45.0;
/// 深底亮字時的色差門檻上限：Otsu 會定到 130 上下，灰階抗鋸齒筆畫（小字、截圖縮放）被擋在門外、
/// 修補抹成糊影；筆畫核心與背景的差距遠大於此，門檻封頂不影響分色
pub(super) const MAX_THRESHOLD: f32 = 80.0;
/// JPEG 色暈：筆畫周圍這個範圍內、與背景色差超過 HALO_THRESHOLD 的像素也去掉（否則修補會把色暈帶進去變斑點）
const HALO: i32 = 6;
const HALO_THRESHOLD: f32 = 22.0;
/// 字高達這個值算大字（標題），色暈範圍與擴張隨字高放大
pub(crate) const BIG_TEXT: i32 = 80;
const BIG_HALO_THRESHOLD: f32 = 12.0;

pub(super) fn dist(a: &Rgba<u8>, b: [u8; 3]) -> f32 {
    let d: Vec<f32> = (0..3).map(|i| a.0[i] as f32 - b[i] as f32).collect();
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// 字貼著框的小色塊（底牌）：取樣圈落到底牌外，會把底牌當成字整塊擦掉、字色取成底牌色。
/// 緊貼字框的一圈跟取樣圈顏色差很多、而且框內大半是這個顏色時，改用緊貼那圈當背景（實例：B0DGLNL2H1 圖 17 粉紅底牌上的白字）
fn plate_background(img: &RgbaImage, rect: &Rect, outer: [u8; 3]) -> [u8; 3] {
    let (w, h) = img.dimensions();
    let near_box = rect.expand(PLATE_RING, w, h);
    let mut near = Vec::new();
    for y in near_box.y0..near_box.y1 {
        for x in near_box.x0..near_box.x1 {
            if !rect.contains(x, y) {
                let p = img.get_pixel(x as u32, y as u32).0;
                near.push([p[0], p[1], p[2]]);
            }
        }
    }
    // 框內主色（量化後最多的一群）：色帶/底牌佔框內大半時它就是背景，
    // 外圈取樣被照片污染（橘標籤帶貼著照片，外圈中位數變灰，整條色帶被當筆畫擦掉）
    let mut inside = Vec::new();
    for y in rect.y0.max(0)..rect.y1.min(h as i32) {
        for x in rect.x0.max(0)..rect.x1.min(w as i32) {
            let p = img.get_pixel(x as u32, y as u32).0;
            inside.push([p[0], p[1], p[2]]);
        }
    }
    if inside.is_empty() {
        return outer;
    }
    // 不規則色帶（紅色筆刷帶＋黃白字）：色帶深淺不一，量化分桶每桶都不到 55%；
    // 改看框內中位色周圍（色差 <70）佔多少，佔大半且延伸到框外就是底牌背景，
    // 只擦字、不擦色帶（否則整條帶被當筆畫擦糊、2026 跟著糊掉）
    let median = median_color(inside.clone());
    let near_median = |c: &[u8; 3]| dist(&Rgba([c[0], c[1], c[2], 255]), median) < 70.0;
    let share = inside.iter().filter(|c| near_median(c)).count();
    let near_share = near.iter().filter(|c| near_median(c)).count();
    if share * 2 >= inside.len()
        && !near.is_empty()
        && near_share * 5 >= near.len()
        && dist(&Rgba([median[0], median[1], median[2], 255]), outer) >= MIN_THRESHOLD
    {
        return median;
    }
    let key = |c: [u8; 3]| (c[0] / 32, c[1] / 32, c[2] / 32);
    let mut counts: std::collections::HashMap<(u8, u8, u8), usize> =
        std::collections::HashMap::new();
    inside
        .iter()
        .for_each(|c| *counts.entry(key(*c)).or_insert(0) += 1);
    let Some((top, n)) = counts.iter().max_by_key(|(_, n)| **n) else {
        return outer;
    };
    // 主色至少佔框內 55%，且緊貼字框那圈也常出現（底牌延伸到框外），才認定是底牌背景（漸層/照片底的主色群不到這個比例）
    let near_share = near.iter().filter(|c| key(**c) == *top).count();
    if *n * 20 < inside.len() * 11 || near.is_empty() || near_share * 4 < near.len() {
        // 退回舊判定：緊貼那圈的中位數與外圈差很多、框內大半是它
        let near_med = median_color(near);
        let as_rgba = Rgba([near_med[0], near_med[1], near_med[2], 255]);
        if dist(&as_rgba, outer) < MIN_THRESHOLD {
            return outer;
        }
        let plate = inside
            .iter()
            .filter(|c| dist(&Rgba([c[0], c[1], c[2], 255]), near_med) < MIN_THRESHOLD)
            .count();
        return if plate * 2 >= inside.len() {
            near_med
        } else {
            outer
        };
    }
    let members: Vec<[u8; 3]> = inside.iter().copied().filter(|c| key(*c) == *top).collect();
    let candidate = median_color(members);
    // 主色跟外圈差不多＝一般漸層/照片底，不是底牌，照用外圈
    if dist(
        &Rgba([candidate[0], candidate[1], candidate[2], 255]),
        outer,
    ) < MIN_THRESHOLD
    {
        outer
    } else {
        candidate
    }
}

/// 判斷底牌用的緊貼字框那圈寬度
const PLATE_RING: i32 = 2;
/// 一欄裡離底牌色 < `PLATE_NEAR` 的像素至少佔這個比例，才算底牌還沒結束（字的筆畫會佔掉一部分）
const PLATE_COLUMN_SHARE: f32 = 0.3;
const PLATE_NEAR: f32 = 70.0;
/// 背景色最大與最小色版差超過這個值就算飽和色底牌
const PLATE_SATURATION: u8 = 60;
/// P27：飽和度超過這個的是實心色塊（橘水滴約 210、標章），淺色底的陰影照舊不擦：
/// 色塊邊緣銳利又貼著字，擦了修補會補出斑塊，改塗底色則在色塊外補出方塊、鋸齒（B084DRZ4JQ 圖 8）。
/// 柔和的色帶（金色帶約 87）才擦陰影並改塗底色
const SOLID_SATURATION: u8 = 120;

/// 框內的字色：離底牌色、外面底色都遠的像素的中位數；沒有這種像素時 None
fn plate_ink(img: &RgbaImage, rect: &Rect, plate: [u8; 3], outer: [u8; 3]) -> Option<[u8; 3]> {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let px: Vec<[u8; 3]> = (rect.y0.max(0)..rect.y1.min(h))
        .flat_map(|y| (rect.x0.max(0)..rect.x1.min(w)).map(move |x| (x, y)))
        .map(|(x, y)| img.get_pixel(x as u32, y as u32))
        .filter(|p| dist(p, plate) >= PLATE_NEAR && dist(p, outer) >= PLATE_NEAR)
        .map(|p| [p.0[0], p.0[1], p.0[2]])
        .collect();
    (px.len() >= PLATE_INK_MIN).then(|| median_color(px))
}

/// 框內至少要有這麼多字色像素才量字色
const PLATE_INK_MIN: usize = 20;

/// 底牌從字框往左右延伸到哪裡（最多各 `max_grow`）：逐欄看字框同高的像素，
/// 底牌色不夠多（底牌結束）或連續 `line_h/3` 欄沒有筆畫（字已結束，後面是別的字，例：「刻名」後的「OK」）就停；
/// 回傳最後一欄筆畫再外推 `margin`（不超出底牌）
pub(super) fn plate_span(
    img: &RgbaImage,
    rect: &Rect,
    (plate, outer): ([u8; 3], [u8; 3]),
    line_h: i32,
    margin: i32,
) -> (i32, i32) {
    let w = img.width() as i32;
    let (y0, y1) = (rect.y0.max(0), rect.y1.min(img.height() as i32));
    let near = |x: i32| (y0..y1).filter(|&y| dist(img.get_pixel(x as u32, y as u32), plate) < PLATE_NEAR).count();
    // P27：字只壓在色帶下半（「各種4袋入り」），上半是外面的米白底；不是底牌色的不一定是筆畫。
    // 筆畫要接近框內的字色，否則米白底整欄都算筆畫，一路放寬到旁邊包裝袋的邊框（B084DRZ4JQ 圖 3）
    let ink_color = plate_ink(img, rect, plate, outer);
    let has_ink = |x: i32| match ink_color {
        Some(c) => (y0..y1).any(|y| dist(img.get_pixel(x as u32, y as u32), c) < PLATE_NEAR),
        None => near(x) < (y1 - y0) as usize,
    };
    let gap = (line_h / 3).max(2);
    let is_plate = |x: i32, y: i32| dist(img.get_pixel(x as u32, y as u32), plate) < PLATE_NEAR;
    let capped = |x: i32| y1 - y0 >= 4 && [y0, y0 + 1, y1 - 2, y1 - 1].iter().all(|&y| is_plate(x, y));
    let reach = |xs: &mut dyn Iterator<Item = i32>| -> Option<(i32, i32)> {
        let (mut ink, mut end, mut blank) = (None, None, 0);
        for x in xs.take_while(|&x| x >= 0 && x < w) {
            let n = near(x);
            // 直筆佔一欄七成以上時底牌色不到三成，但字框上下兩端還是底牌（字蓋在底牌中間）仍算底牌；
            // 真正走出底牌時上下兩端先變成外面的底色。不能改成「越過幾欄」或降門檻：會越過真正的底牌邊（水滴凹痕、包裝白斑）
            if y1 <= y0 || ((n as f32) < (y1 - y0) as f32 * PLATE_COLUMN_SHARE && !capped(x)) {
                break;
            }
            end = Some(x);
            if has_ink(x) {
                ink = Some(x);
                blank = 0;
            } else {
                blank += 1;
                if blank > gap {
                    break;
                }
            }
        }
        ink.zip(end)
    };
    let max_grow = line_h * 2;
    let left = reach(&mut (1..=max_grow).map(|d| rect.x0 - d)).map_or(rect.x0, |(i, e)| (i - margin).max(e));
    let right = reach(&mut (0..max_grow).map(|d| rect.x1 + d)).map_or(rect.x1, |(i, e)| (i + 1 + margin).min(e + 1));
    (left, right)
}

pub(super) fn median_color(mut px: Vec<[u8; 3]>) -> [u8; 3] {
    if px.is_empty() {
        return [255, 255, 255];
    }
    let mut out = [0u8; 3];
    for (c, slot) in out.iter_mut().enumerate() {
        px.sort_by_key(|p| p[c]);
        *slot = px[px.len() / 2][c];
    }
    out
}

/// Otsu 門檻（0～442 的色差，分 256 格）
pub(super) fn otsu(values: &[f32]) -> f32 {
    const BINS: usize = 256;
    const MAX: f32 = 442.0;
    let mut hist = [0usize; BINS];
    for v in values {
        hist[((v / MAX) * (BINS - 1) as f32) as usize] += 1;
    }
    let total = values.len() as f64;
    let sum: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, n)| i as f64 * *n as f64)
        .sum();
    let (mut w0, mut sum0, mut best, mut best_t) = (0.0, 0.0, 0.0, 0usize);
    for (t, n) in hist.iter().enumerate() {
        w0 += *n as f64;
        if w0 == 0.0 || w0 == total {
            continue;
        }
        sum0 += t as f64 * *n as f64;
        let (m0, m1) = (sum0 / w0, (sum - sum0) / (total - w0));
        let between = w0 * (total - w0) * (m0 - m1) * (m0 - m1);
        if between > best {
            best = between;
            best_t = t;
        }
    }
    (best_t as f32 + 0.5) * MAX / (BINS - 1) as f32
}

/// 筆畫周圍 HALO 內、色差超過 HALO_THRESHOLD 的像素（JPEG 色暈）標進遮罩。
/// 大字（標題）另外擦掉周圍較大範圍的柔和陰影，但只擦「站在背景另一側、離字色更遠」的像素：
/// 白字的陰影比背景深會擦掉；比背景淺的裝飾（標題下的米色筆刷線，使用者要保留）不動。
/// 回傳每個像素離最近筆畫的距離（棋盤距離；超過陰影範圍是 i32::MAX）
fn mark_halo(
    img: &RgbaImage,
    ds: &[(i32, i32, f32)],
    strokes: &[(i32, i32, f32)],
    inner: &Rect,
    mask: &mut GrayImage,
    tone: Tone,
) -> Vec<i32> {
    let big = tone.line_h >= BIG_TEXT;
    let reach = if big { HALO.max(tone.line_h / 5) } else { HALO };
    let (w, h) = (inner.width() as usize, inner.height() as usize);
    let at = |x: i32, y: i32| (y - inner.y0) as usize * w + (x - inner.x0) as usize;
    let mut near = vec![i32::MAX; w * h];
    for &(x, y, _) in strokes {
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                if inner.contains(x + dx, y + dy) {
                    let slot = &mut near[at(x + dx, y + dy)];
                    *slot = (*slot).min(dx.abs().max(dy.abs()));
                }
            }
        }
    }
    let bg_to_text = dist(&Rgba([tone.bg[0], tone.bg[1], tone.bg[2], 255]), tone.text);
    for &(x, y, d) in ds {
        let r = near[at(x, y)];
        // 飽和字色（橘字）的暗色暈比一般光暈寬，修補會拿它當來源
        // 把整塊字內部填成橘色糊塊：飽和像素暈範圍加倍
        let p = img.get_pixel(x as u32, y as u32).0;
        let vivid = p[..3].iter().max().unwrap_or(&0) - p[..3].iter().min().unwrap_or(&0) > 90;
        let halo = (d > HALO_THRESHOLD && r <= HALO) || (vivid && d > 15.0 && r <= HALO * 2);
        let shadow = big
            && r <= reach
            && d > BIG_HALO_THRESHOLD
            && dist(img.get_pixel(x as u32, y as u32), tone.text) > bg_to_text;
        if halo || shadow {
            mask.put_pixel(x as u32, y as u32, Luma([255]));
        }
    }
    near
}

/// 一個框的背景色、字色與字高（擦色暈用）
#[derive(Clone, Copy)]
struct Tone {
    bg: [u8; 3],
    text: [u8; 3],
    line_h: i32,
}

/// 大字的筆畫要離字色比離背景色近這麼多（倍數），淡色裝飾線不算筆畫
const BIG_INK_RATIO: f32 = 0.6;
/// P26：整框的第二種字色離背景至少是主字色離背景的這個倍數
/// （黑底橘「2%」約 0.50 要留；營火前白字抓到的火光約 0.26 要去掉）
const SECOND_COLOR_MIN_RATIO: f32 = 0.4;
/// 第二種字色離背景至少是主字色離背景的這個倍數（同 glyph 的混色判定）
const SECOND_INK_RATIO: f32 = 0.55;
/// 裝飾（筆刷線）離背景最多是主字色離背景的這個倍數；更遠的是第二種字色，要擦掉不是保護
const DECO_MAX_RATIO: f32 = 0.52;

/// 一個文字框的遮罩結果
#[derive(Debug, Clone)]
pub struct BoxMask {
    /// 原字主色（筆畫中色差最大的那三成像素的中位數）
    pub text_color: [u8; 3],
    pub pixels: usize,
    /// 框外一圈的背景色（中位數）
    pub background: [u8; 3],
    /// 第二種字色（混色行：白標籤＋橘數字）；沒有明顯第二色時 None。
    /// 裁示：原本字是什麼色就應該是什麼色，數字照原色畫
    pub second_color: Option<[u8; 3]>,
    /// 實測原字墨跡高（筆畫列跨度，排除光暈/擴張；量測制字級依據）
    pub ink_height: Option<f32>,
    /// 實測筆畫垂直中心（基線對齊用）
    pub ink_center: Option<f32>,
    /// 裁示 56：筆畫粗細＝平均筆畫寬（未擴張的筆畫像素÷水平筆段數）÷墨跡高；選細體／一般／粗體用
    pub stroke: Option<f32>,
    /// 混色行第二種字色（數字）的筆畫粗細
    pub second_stroke: Option<f32>,
    /// P27：淺色平底上的字帶柔和陰影時，修補後這個範圍內擦掉的位置直接塗 `background`
    /// （修補會把貼著字的白色筆刷線抹成白斑）
    pub flat_shadow: Option<Rect>,
    /// P7f 嚴格擦字：留下來的字筆畫（未擴張）的外框；新字排在這裡，不壓到保留的線
    pub text_area: Option<Rect>,
    /// P7j：外框字的外框色（獎牌紅字的白邊）；新字照樣畫外框
    pub outline: Option<[u8; 3]>,
}

/// 在 `mask` 上標出這個框的筆畫（255），回傳字色與筆畫像素數
#[cfg(test)]
pub fn mark_text(img: &RgbaImage, rect: &Rect, mask: &mut GrayImage) -> BoxMask {
    mark_text_sized(img, rect, PAD, rect.height(), mask)
}

/// 外擴區裡一整排筆畫佔框寬（或框高）這個比例以上＝框線／分隔線，不是字
const RULE_RATIO: f32 = 0.6;
/// 直線要超出字框上下緣這麼多像素（字筆畫的反鋸齒邊可能多出 1px）
const RULE_PAST: i32 = 1;

/// 字框外（外擴區）的橫線、直線不算筆畫（實例：營養表下方「●数値は…」外擴 5px 碰到表格下框線，框線被擦掉變糊）
/// 回傳判定為線的列與欄（擦字遮罩外擴後也要把它們清掉）
fn drop_rules(
    strokes: &mut Vec<(i32, i32, f32)>,
    rect: &Rect,
    inner: &Rect,
) -> (Vec<i32>, Vec<i32>) {
    let mut rows = std::collections::HashMap::new();
    let mut cols = std::collections::HashMap::new();
    // 直線的欄在字框上方、下方的外擴區也要有筆畫：框線比字長；
    // 字框左右緣外的字筆畫（OCR 框少框到「日」的左直筆）只在字高範圍內（裁示 66，B0G2HHNF2D 圖 4）
    let mut col_ends = std::collections::HashMap::new();
    for &(x, y, _) in strokes.iter() {
        if y < rect.y0 || y >= rect.y1 {
            *rows.entry(y).or_insert(0usize) += 1;
        }
        if x < rect.x0 || x >= rect.x1 {
            *cols.entry(x).or_insert(0usize) += 1;
            let ends: &mut (bool, bool) = col_ends.entry(x).or_default();
            ends.0 |= y < rect.y0 - RULE_PAST;
            ends.1 |= y >= rect.y1 + RULE_PAST;
        }
    }
    let row_min = (inner.width() as f32 * RULE_RATIO) as usize;
    let col_min = (inner.height() as f32 * RULE_RATIO) as usize;
    let rule_rows: Vec<i32> = rows
        .iter()
        .filter(|(_, n)| **n >= row_min)
        .map(|(y, _)| *y)
        .collect();
    let rule_cols: Vec<i32> = cols
        .iter()
        .filter(|(x, n)| **n >= col_min && col_ends.get(*x).is_some_and(|(up, down)| *up && *down))
        .map(|(x, _)| *x)
        .collect();
    strokes.retain(|(x, y, _)| !rule_rows.contains(y) && !rule_cols.contains(x));
    (rule_rows, rule_cols)
}

/// 線往外（字框的反方向）到外擴區邊緣、線往內多 RULE_EDGE 像素（線的反鋸齒邊）都還原成這個框標記前的遮罩
/// （`before` 是標記前 inner 範圍的遮罩值；別的框標的不動）：擦到線邊的話，修補會把線的深色抹進字與線之間
fn unmark_rules(
    mask: &mut GrayImage,
    before: &[u8],
    rect: &Rect,
    inner: &Rect,
    (rows, cols): &(Vec<i32>, Vec<i32>),
) {
    let top = rows
        .iter()
        .filter(|y| **y < rect.y0)
        .max()
        .map_or(inner.y0, |y| y + 1 + RULE_EDGE);
    let bottom = rows
        .iter()
        .filter(|y| **y >= rect.y1)
        .min()
        .map_or(inner.y1, |y| y - RULE_EDGE);
    let left = cols
        .iter()
        .filter(|x| **x < rect.x0)
        .max()
        .map_or(inner.x0, |x| x + 1 + RULE_EDGE);
    let right = cols
        .iter()
        .filter(|x| **x >= rect.x1)
        .min()
        .map_or(inner.x1, |x| x - RULE_EDGE);
    for y in inner.y0..inner.y1 {
        for x in inner.x0..inner.x1 {
            let i = ((y - inner.y0) * inner.width() + (x - inner.x0)) as usize;
            let on_rule = rows.contains(&y) || cols.contains(&x);
            if on_rule
                || (y >= top - 1 - RULE_EDGE && y < top)
                || (y >= bottom && y < bottom + 1 + RULE_EDGE)
            {
                // 線與線邊標成裝飾：修補不拿它當填色來源（否則深色被抹進字底），修補後放回原像素
                if (top > inner.y0 && y < top) || (bottom < inner.y1 && y >= bottom) || on_rule {
                    // 別的框已標記要擦的像素不可改成保護（上下行框重疊時會把上一行字放回來）
                    if before[i] != 255 {
                        mask.put_pixel(x as u32, y as u32, Luma([super::inpaint::PROTECTED]));
                    }
                    continue;
                }
            }
            if y < top || y >= bottom || x < left || x >= right {
                mask.put_pixel(x as u32, y as u32, Luma([before[i]]));
            }
        }
    }
}

/// 線的反鋸齒邊（像素）
const RULE_EDGE: i32 = 1;

/// 字框背後的背景色：外圈中位數，或框內延伸到框外的底牌色
fn box_background(img: &RgbaImage, rect: &Rect, inner: &Rect) -> [u8; 3] {
    plate_background(img, rect, ring_median(img, inner))
}

/// `inner` 外面一圈（寬 `RING`）的中位色
fn ring_median(img: &RgbaImage, inner: &Rect) -> [u8; 3] {
    let (w, h) = img.dimensions();
    let outer = inner.expand(RING, w, h);
    let mut ring = Vec::new();
    for y in outer.y0..outer.y1 {
        for x in outer.x0..outer.x1 {
            if !inner.contains(x, y) {
                let p = img.get_pixel(x as u32, y as u32).0;
                ring.push([p[0], p[1], p[2]]);
            }
        }
    }
    median_color(ring)
}

/// 背景色最大與最小色版差
fn saturation(c: [u8; 3]) -> u8 {
    c.iter().max().unwrap_or(&0) - c.iter().min().unwrap_or(&0)
}

/// 底牌/色帶背景是飽和色（橘標籤帶、紅筆刷帶）
fn is_plate(background: [u8; 3]) -> bool {
    saturation(background) > PLATE_SATURATION
}

/// 字是不是壓在飽和色底牌上（橘標籤）；照片修補只收不在底牌上的小字，
/// 否則標籤的形狀會被 AI 修補改掉
/// 不飽和的淡色底牌（淡綠標籤）也算：框內延伸到框外的底色跟外圈不同
pub(crate) fn on_plate(img: &RgbaImage, rect: &Rect) -> bool {
    let (w, h) = img.dimensions();
    let inner = rect.expand(PAD, w, h);
    let background = box_background(img, rect, &inner);
    is_plate(background) || background != ring_median(img, &inner)
}

/// 第二種字色離背景夠遠（至少主字色離背景的 `SECOND_COLOR_MIN_RATIO` 倍），不是字背後的火光、照片
fn far_enough_second(second: [u8; 3], background: [u8; 3], text_color: [u8; 3]) -> bool {
    let rgba = |c: [u8; 3]| Rgba([c[0], c[1], c[2], 255]);
    dist(&rgba(second), background) >= SECOND_COLOR_MIN_RATIO * dist(&rgba(background), text_color)
}

/// 同 `mark_text`，框往外多取 `pad` 像素（表格格子用較小的值）；字高另外給（大小字混排的行框被大字撐高，要用一般字的高度判斷是不是大字標題）
pub fn mark_text_sized(
    img: &RgbaImage,
    rect: &Rect,
    pad: i32,
    line_h: i32,
    mask: &mut GrayImage,
) -> BoxMask {
    mark_text_with(img, rect, pad, line_h, None, mask)
}

/// P7f 嚴格擦字：原文是多行字擠在一個框（Claude 估的範圍）裡時，框內除了字還有箭頭、格線、底牌；
/// 只擦接近字色、大小像一個字的筆畫（char_px＝原文推回的字級），不擦陰影
pub fn mark_text_strict(
    img: &RgbaImage,
    rect: &Rect,
    pad: i32,
    line_h: i32,
    char_px: f32,
    mask: &mut GrayImage,
) -> BoxMask {
    mark_text_with(img, rect, pad, line_h, Some(char_px), mask)
}

fn mark_text_with(
    img: &RgbaImage,
    rect: &Rect,
    pad: i32,
    line_h: i32,
    strict: Option<f32>,
    mask: &mut GrayImage,
) -> BoxMask {
    let (w, h) = img.dimensions();
    // 大字的陰影會超出字框，擦字範圍跟著放寬
    let pad = if line_h >= BIG_TEXT {
        pad + line_h / 5
    } else {
        pad
    };
    let mut inner = rect.expand(pad, w, h);
    let mut before: Vec<u8> = (inner.y0..inner.y1)
        .flat_map(|y| (inner.x0..inner.x1).map(move |x| (x, y)))
        .map(|(x, y)| mask.get_pixel(x as u32, y as u32).0[0])
        .collect();
    let background = box_background(img, rect, &inner);
    // 底牌/色帶上的字（橘標籤帶白字）：OCR 框常比文字窄，兩端字在框外留殘影。
    // 背景認定為底牌時水平擴大擦字範圍到框外字尾；色帶本身是背景色不會被擦，
    // 照片區像素離底牌色遠可能被標，但只在色帶同高範圍內、且鄰段會重畫/保護
    // 底牌/色帶背景是飽和色（橘標籤帶、紅筆刷帶）；外圈取樣也可能是色帶本身，
    // 不能只看 background 與外圈是否不同
    let plate = is_plate(background) && pad >= PAD;
    if plate {
        // P25：只放寬到底牌結束的地方；以前固定放寬 2 個字高，底牌外的灰底、刷子也被當筆畫擦掉，
        // 修補再用底牌色補出尖角（B0DGLNL2H1 圖 17 標籤變箭頭、B084DRZ4JQ 圖 8 水滴缺口）
        let (x0, x1) = plate_span(img, rect, (background, ring_median(img, &inner)), line_h, pad);
        inner = Rect {
            x0: x0.min(inner.x0),
            x1: x1.max(inner.x1),
            ..inner
        };
        before = (inner.y0..inner.y1)
            .flat_map(|y| (inner.x0..inner.x1).map(move |x| (x, y)))
            .map(|(x, y)| mask.get_pixel(x as u32, y as u32).0[0])
            .collect();
    }
    let mut ds = Vec::new();
    for y in inner.y0..inner.y1 {
        for x in inner.x0..inner.x1 {
            ds.push((x, y, dist(img.get_pixel(x as u32, y as u32), background)));
        }
    }
    let values: Vec<f32> = ds.iter().map(|d| d.2).collect();
    let threshold = if luma(background) < 80.0 {
        otsu(&values).clamp(MIN_THRESHOLD, MAX_THRESHOLD)
    } else {
        otsu(&values).max(MIN_THRESHOLD)
    };
    let mut strokes: Vec<(i32, i32, f32)> =
        ds.iter().copied().filter(|d| d.2 > threshold).collect();
    strokes.sort_by(|a, b| b.2.total_cmp(&a.2));
    let core: Vec<[u8; 3]> = strokes
        .iter()
        .take((strokes.len() * 3 / 10).max(1))
        .map(|&(x, y, _)| {
            let p = img.get_pixel(x as u32, y as u32).0;
            [p[0], p[1], p[2]]
        })
        .collect();
    // 混色行（白標籤＋橘數字）整框一起量時，核心中位數會混成米色、
    // 第二色也判不出來：飽和與不飽和筆畫都夠多時，主色取不飽和
    // （白標籤）、第二色取飽和（橘數字），照原色畫（裁示）
    let sat_of = |x: i32, y: i32| {
        let p = img.get_pixel(x as u32, y as u32).0;
        p[..3].iter().max().unwrap_or(&0) - p[..3].iter().min().unwrap_or(&0)
    };
    let mut pale_strokes: Vec<&(i32, i32, f32)> =
        strokes.iter().filter(|&&(x, y, _)| sat_of(x, y) <= 70).collect();
    pale_strokes.sort_by(|a, b| b.2.total_cmp(&a.2));
    let pale: Vec<[u8; 3]> = pale_strokes
        .iter()
        .take((pale_strokes.len() * 3 / 10).max(1))
        .map(|&&(x, y, _)| { let p = img.get_pixel(x as u32, y as u32).0; [p[0], p[1], p[2]] })
        .collect();
    let pale_len = pale_strokes.len();
    let vivid: Vec<[u8; 3]> = strokes
        .iter()
        .filter(|&&(x, y, _)| sat_of(x, y) > 70)
        .map(|&(x, y, _)| { let p = img.get_pixel(x as u32, y as u32).0; [p[0], p[1], p[2]] })
        .collect();
    let mixed_color = pale_len * 20 >= strokes.len() * 3
        && vivid.len() * 20 >= strokes.len() * 3;
    let text_color = if mixed_color {
        median_color(pale.clone())
    } else {
        median_color(core)
    };
    let mut guarded = Vec::new();
    let mut outline = None;
    // 字的範圍只算字身（外框字的外框、陰影也擦，但不算）
    let mut area: Option<Vec<(i32, i32, f32)>> = None;
    let text_color = match strict {
        Some(char_px) => {
            let found = super::density::text_strokes(img, &strokes, text_color, background, char_px);
            area = Some(found.kept.clone());
            let erased: Vec<(i32, i32, f32)> = found.kept.into_iter().chain(found.halo).collect();
            guarded = super::density::guard(&strokes, &erased);
            strokes = erased;
            outline = found.outline;
            found.color
        }
        None => text_color,
    };
    // 表格格子（外擴小於 PAD）不判斷線：格子貼著表框，背景色取樣會偏，整排白底會被當成線；格子本來就只擴 1～2px
    // 底牌/色帶擴大範圍內的框外筆畫是字尾，不可當框線還原（橘標籤帶殘影）
    let rules = if pad >= PAD && !plate {
        drop_rules(&mut strokes, rect, &inner)
    } else {
        (Vec::new(), Vec::new())
    };
    let big = line_h >= BIG_TEXT;
    let mut deco_lines = Vec::new();
    if big {
        // 擦字範圍放寬是為了陰影；筆畫只認字框內的（框外同色的分隔線、筆刷線是裝飾，要保留）
        let glyph_area = rect.expand(PAD, w, h);
        // 先只留跟字同色的筆畫，再找越過字框的線（筆刷線顏色不同，不可跟字連成一塊）
        // 混色大標（白字＋橘字）：第二種字色離背景夠遠也算筆畫，不可當裝飾留下來
        let bg_to_text = dist(
            &Rgba([background[0], background[1], background[2], 255]),
            text_color,
        );
        strokes.retain(|&(x, y, d)| {
            dist(img.get_pixel(x as u32, y as u32), text_color) < BIG_INK_RATIO * d
                || d > SECOND_INK_RATIO * bg_to_text
        });
        deco_lines = split_crossing(&mut strokes, &inner, &glyph_area);
        strokes.retain(|&(x, y, _)| glyph_area.contains(x, y));
    }
    let near = mark_halo(
        img,
        &ds,
        &strokes,
        &inner,
        mask,
        Tone {
            bg: background,
            text: text_color,
            line_h,
        },
    );
    let dilate = if big {
        DILATE.max(rect.height() / 16)
    } else {
        DILATE
    };
    for &(x, y, _) in &strokes {
        for dy in -dilate..=dilate {
            for dx in -dilate..=dilate {
                let (nx, ny) = (x + dx, y + dy);
                if inner.contains(nx, ny) {
                    mask.put_pixel(nx as u32, ny as u32, Luma([255]));
                }
            }
        }
    }
    if big {
        keep_only_decoration(
            img,
            &ds,
            rect,
            &inner,
            &near,
            mask,
            Tone {
                bg: background,
                text: text_color,
                line_h,
            },
        );
    }
    // 裁示 57：平坦底色上的柔和陰影一起擦（大字照片底不套用，雜訊判斷在裡面）。
    // P27：淺色底只限柔和的色帶；實心色塊（橘水滴）照舊不擦，擦了修補會補出斑塊
    let soft_light = !super::shadow::is_dark(background) && saturation(background) <= SOLID_SATURATION;
    let shadow_reach = if strict.is_none() && (super::shadow::is_dark(background) || soft_light) {
        let area = rect.expand(pad + super::shadow::AREA, w, h);
        let shade = super::shadow::Shade { bg: background, text: text_color };
        super::shadow::mark_shadow(img, &area, &strokes, shade, mask)
    } else {
        0
    };
    protect(mask, &inner, &deco_lines);
    guard_lines(mask, &inner, &before, &guarded);
    unmark_rules(mask, &before, rect, &inner, &rules);
    // 第二種字色：離主色遠、離背景也遠的筆畫夠多（橘數字佔一成上下）才算
    // 只取飽和像素：抗鋸齒/照片混入會把橘色沖淡成米色
    let saturated = |p: &Rgba<u8>| {
        p.0[..3].iter().max().unwrap_or(&0) - p.0[..3].iter().min().unwrap_or(&0) > 70
    };
    let second: Vec<[u8; 3]> = strokes
        .iter()
        .filter(|&&(x, y, d)| {
            d > threshold
                && dist(img.get_pixel(x as u32, y as u32), text_color) > 90.0
                && saturated(img.get_pixel(x as u32, y as u32))
        })
        .map(|&(x, y, _)| {
            let p = img.get_pixel(x as u32, y as u32).0;
            [p[0], p[1], p[2]]
        })
        .collect();
    // P7h：嚴格擦字只認一種字色；第二色是用篩選前的筆畫算的，會把色塊（圖 4 紅圓）當成數字的字色，「20秒」被畫成淡粉紅
    let second_color = if strict.is_some() {
        None
    } else if mixed_color {
        Some(median_color(vivid))
    } else {
        (second.len() >= 20 && second.len() * 20 >= strokes.len()).then(|| median_color(second))
    }
    // P26：照片上的字（營火前的白字）會把背後的火光當成第二種字色，數字被畫成暗咖啡色；
    // 真正的第二種字色（深底上的橘數字）離背景跟主色一樣遠，火光離背景近
    .filter(|c| far_enough_second(*c, background, text_color));
    // 量測原字高：只算字框內的筆畫列（光暈/擴張不算），每列至少幾個像素
    // 才算（避開雜點）；跨度就是原字墨跡高，中心是基線對齊位置
    let (ink_height, ink_center) = {
        let mut rows: std::collections::HashMap<i32, usize> = std::collections::HashMap::new();
        for &(x, y, _) in &strokes {
            if rect.contains(x, y) {
                *rows.entry(y).or_insert(0) += 1;
            }
        }
        let need = (rect.width() / 100).max(2) as usize;
        let mut ys: Vec<i32> = rows
            .iter()
            .filter(|(_, n)| **n >= need)
            .map(|(y, _)| *y)
            .collect();
        ys.sort_unstable();
        // 只取最密列所在的連續帶：框內混入的點線/鄰列殘筆在帶外，
        // 不可把墨跡高撐大、中心拉偏（規格列整列下移實例）
        if let Some(&densest) = ys.iter().max_by_key(|y| rows[y]) {
            let mut top = densest;
            while ys.contains(&(top - 1)) || ys.contains(&(top - 2)) {
                top -= if ys.contains(&(top - 1)) { 1 } else { 2 };
            }
            let mut bottom = densest;
            while ys.contains(&(bottom + 1)) || ys.contains(&(bottom + 2)) {
                bottom += if ys.contains(&(bottom + 1)) { 1 } else { 2 };
            }
            ys.retain(|y| *y >= top && *y <= bottom);
        }
        match (ys.iter().min(), ys.iter().max()) {
            (Some(&top), Some(&bottom)) if bottom > top => {
                // 裁示 58：微斜的整行，列範圍含傾斜爬升，改用局部字高
                let band: Vec<(i32, i32)> = strokes
                    .iter()
                    .filter(|&&(x, y, _)| rect.contains(x, y) && y >= top && y <= bottom)
                    .map(|&(x, y, _)| (x, y))
                    .collect();
                let height = (bottom - top + 1) as f32;
                let height = super::ink::tilt_corrected(&band, rect.height()).map_or(height, |h| h.min(height));
                (Some(height), Some((top + bottom + 1) as f32 / 2.0))
            }
            _ => (None, None),
        }
    };
    // 只算比較接近字色的像素（抗鋸齒邊緣、光暈不算），筆畫寬才分得出細／粗
    // 混色行（白標籤＋橘數字）：兩種字色的筆畫分開量，數字可以比標籤粗（圖 3 規格列）
    let mut solid = Vec::new();
    let mut solid_second = Vec::new();
    for &(x, y, _) in &strokes {
        let p = img.get_pixel(x as u32, y as u32);
        let to_text = dist(p, text_color);
        let to_second = second_color.map_or(f32::MAX, |c| dist(p, c));
        if to_text.min(to_second) >= dist(p, background) {
            continue;
        }
        if to_second < to_text {
            // 白字邊緣跟深底混出的灰也可能比較接近數字色：數字色只算飽和的像素
            if sat_of(x, y) > 70 {
                solid_second.push((x, y));
            }
        } else {
            solid.push((x, y));
        }
    }
    let stroke = ink_height.and_then(|ih| stroke_ratio(&solid, rect, ih));
    let second_stroke = ink_height.and_then(|ih| stroke_ratio(&solid_second, rect, ih));
    BoxMask {
        text_color,
        pixels: strokes.len(),
        background,
        second_color,
        ink_height,
        ink_center,
        stroke,
        second_stroke,
        flat_shadow: (shadow_reach > 0 && soft_light).then(|| rect.expand(pad + shadow_reach, w, h)),
        text_area: strict.and_then(|_| {
            let body = area.as_deref().unwrap_or(&strokes);
            let xs = || body.iter().map(|p| p.0);
            let ys = || body.iter().map(|p| p.1);
            Some(Rect { x0: xs().min()?, y0: ys().min()?, x1: xs().max()? + 1, y1: ys().max()? + 1 })
        }),
        outline,
    }
}

/// 字框內筆畫的平均水平寬度÷墨跡高（跟字大小無關：細體約 0.06～0.08、一般約 0.09～0.11、粗體 0.13 以上）
fn stroke_ratio(solid: &[(i32, i32)], rect: &Rect, ink_height: f32) -> Option<f32> {
    let mut pts: Vec<(i32, i32)> = solid.iter().filter(|p| rect.contains(p.0, p.1)).map(|p| (p.1, p.0)).collect();
    if pts.len() < MIN_STROKE_PIXELS || ink_height <= 0.0 {
        return None;
    }
    pts.sort_unstable();
    // 每段水平筆段的長度；取中位數（橫筆很長，平均會被拉高）
    let mut runs = Vec::new();
    let mut len = 1;
    for w in pts.windows(2) {
        if w[1] == (w[0].0, w[0].1 + 1) {
            len += 1;
        } else {
            runs.push(len);
            len = 1;
        }
    }
    runs.push(len);
    runs.sort_unstable();
    Some(runs[runs.len() / 2] as f32 / ink_height)
}

/// 筆畫像素太少（雜點）不判粗細
const MIN_STROKE_PIXELS: usize = 50;

/// 大字：只重補筆畫附近的光暈/陰影，乾淨背景與照片主體原樣保留；留下裝飾（比背景淺、偏向字色那一側、不是筆畫、且成片的像素，例：標題下的筆刷線），
/// 標成 PROTECTED：修補時不拿它當顏色來源，修補完原樣放回。零星的紙紋亮點不算裝飾。
/// 字與字之間殘留的陰影若留著，修補時會被當成顏色來源，留下偏暗的字形殘影。
fn luma(c: [u8; 3]) -> f32 {
    0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32
}

/// 筆刷線最粗是行高的 1/DECO_MAX_THICK
const DECO_MAX_THICK: i32 = 8;

/// 每一欄的候選段 (欄, 起, 迄)
fn column_runs(deco: &[bool], w: usize, h: usize) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    for x in 0..w {
        let mut y = 0;
        while y < h {
            if !deco[y * w + x] {
                y += 1;
                continue;
            }
            let start = y;
            while y < h && deco[y * w + x] {
                y += 1;
            }
            out.push((x, start, y));
        }
    }
    out
}

/// 筆刷線是細長的橫帶：同一欄裡連續超過 `max` 像素的候選段，是字的光暈黏在線上（白字字腳壓在米色筆刷線上會留下淺色三角）。
/// 字腳在線的上方，所以只留下段底部「一般線粗」（細段粗細的中位數）那一截，上面的不算裝飾
/// 貼著字筆畫（離筆畫 `touch` 內）的段也一樣只留底部一般線粗：字腳光暈較薄時不會超過 `max`，但會在線上方留下小三角
fn drop_thick_runs(
    deco: &mut [bool],
    w: usize,
    h: usize,
    max: usize,
    near: &[i32],
    touch: i32,
    rect_y: (usize, usize),
) -> usize {
    let runs = column_runs(deco, w, h);
    let mut thin: Vec<usize> = runs
        .iter()
        .map(|(_, s, e)| e - s)
        .filter(|t| *t <= max)
        .collect();
    thin.sort_unstable();
    let line = thin.get(thin.len() / 2).copied().unwrap_or(max);
    let touches = |x: usize, s: usize, e: usize| (s..e).any(|y| near[y * w + x] <= touch);
    // 伸到字框下方/上方的裝飾（標題下的山形 logo）整塊保留，不照筆刷線厚度裁掉上半
    let outside = |s: usize, e: usize| e > rect_y.1 + 2 || s + 2 < rect_y.0;
    for (x, s, e) in runs
        .into_iter()
        .filter(|&(x, s, e)| !outside(s, e) && (e - s > max || (e - s > line && touches(x, s, e))))
    {
        (s..e - line).for_each(|y| deco[y * w + x] = false);
    }
    line
}

fn keep_only_decoration(
    img: &RgbaImage,
    ds: &[(i32, i32, f32)],
    rect: &Rect,
    inner: &Rect,
    near: &[i32],
    mask: &mut GrayImage,
    tone: Tone,
) {
    let bg_to_text = dist(&Rgba([tone.bg[0], tone.bg[1], tone.bg[2], 255]), tone.text);
    let (w, h) = (inner.width() as usize, inner.height() as usize);
    let at = |x: i32, y: i32| (y - inner.y0) as usize * w + (x - inner.x0) as usize;
    let mut deco = vec![false; w * h];
    for &(x, y, d) in ds {
        let free = mask.get_pixel(x as u32, y as u32).0[0] == 0;
        let d_text = dist(img.get_pixel(x as u32, y as u32), tone.text);
        // 字框外的飽和色裝飾（標題下金色山形 logo、色帶邊）離背景遠，
        // 照框內的淡色門檻會被當字擦糊；框外且離字色夠遠的算裝飾保護
        // （第二種字色在框內，不受影響）
        let outside = x < rect.x0 - 2 || x >= rect.x1 + 2 || y < rect.y0 - 2 || y >= rect.y1 + 2;
        // 框內飽和色是第二種字色（橘「簡單」），不是裝飾：保護它會把
        // 原字邊緣原樣放回成橘色殘影
        let p = img.get_pixel(x as u32, y as u32).0;
        let vivid_inside = !outside
            && p[..3].iter().max().unwrap_or(&0) - p[..3].iter().min().unwrap_or(&0) > 70
            && d > 0.35 * bg_to_text;
        deco[at(x, y)] = free
            && !vivid_inside
            && d > BIG_HALO_THRESHOLD
            && d_text < bg_to_text
            && (d <= DECO_MAX_RATIO * bg_to_text || (outside && d_text > 0.3 * bg_to_text));
    }
    // 字的光暈會延伸到陰影範圍（行高 1/5）
    let touch = HALO.max(tone.line_h / 5);
    let rect_y = (
        (rect.y0 - inner.y0).max(0) as usize,
        (rect.y1 - inner.y0).max(0) as usize,
    );
    drop_thick_runs(
        &mut deco,
        w,
        h,
        (tone.line_h / DECO_MAX_THICK) as usize,
        near,
        touch,
        rect_y,
    );
    // 筆刷線被字切成好幾小段，每段都要留著當接線的錨點（門檻太高會整段被擦掉、中間缺一截）
    let keep = large_components(&deco, w, h, tone.line_h as usize);
    // 只重補筆畫附近的光暈/陰影，乾淨背景與離筆畫遠的像素原樣保留：
    // 整塊字框重補會把鄰近金色邊框的顏色滲成色塊（規格圖標題左後方 tan 色塊），
    // 也會把背景照片主體抹糊（圖7「配合」下的熊毛）。裁示：修補不可傷及照片主體。
    let reach = HALO.max(tone.line_h / 10);
    for &(x, y, d) in ds {
        if mask.get_pixel(x as u32, y as u32).0[0] != 0 {
            continue;
        }
        if !keep[at(x, y)] && (near[at(x, y)] > reach || d <= BIG_HALO_THRESHOLD) {
            continue;
        }
        // 字框外擴 PAD 以外、又不是陰影（站在背景另一側）的像素不整片重補：
        // 標題下 logo、旁邊圖示的暗部被抹掉會糊（陰影照擦）
        let outside =
            x < rect.x0 - PAD || x >= rect.x1 + PAD || y < rect.y0 - PAD || y >= rect.y1 + PAD;
        let shadow = dist(img.get_pixel(x as u32, y as u32), tone.text) > bg_to_text;
        if outside && !shadow && !keep[at(x, y)] {
            continue;
        }
        let v = if keep[at(x, y)] {
            super::inpaint::PROTECTED
        } else {
            255
        };
        mask.put_pixel(x as u32, y as u32, Luma([v]));
    }
}

/// 4 向相連、像素數至少 `min` 的塊
fn large_components(on: &[bool], w: usize, h: usize, min: usize) -> Vec<bool> {
    let mut keep = vec![false; on.len()];
    for comp in components(on, w, h).into_iter().filter(|c| c.len() >= min) {
        comp.into_iter().for_each(|i| keep[i] = true);
    }
    keep
}

/// 4 向相連的塊（每塊是索引清單）
pub(super) fn components(on: &[bool], w: usize, h: usize) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    let mut seen = vec![false; on.len()];
    for start in 0..on.len() {
        if !on[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut comp = Vec::new();
        while let Some(i) = stack.pop() {
            comp.push(i);
            let (x, y) = (i % w, i / w);
            let next = [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then(|| i + 1),
                (y > 0).then(|| i - w),
                (y + 1 < h).then(|| i + w),
            ];
            for n in next.into_iter().flatten() {
                if on[n] && !seen[n] {
                    seen[n] = true;
                    stack.push(n);
                }
            }
        }
        out.push(comp);
    }
    out
}

/// 大字：越過字框的深色筆畫是裝飾線（例：標題兩側的「＼」「／」末端伸進擦字範圍），從筆畫拿掉，回傳它們的位置
fn split_crossing(
    strokes: &mut Vec<(i32, i32, f32)>,
    inner: &Rect,
    glyph_area: &Rect,
) -> Vec<(i32, i32)> {
    let (w, h) = (inner.width() as usize, inner.height() as usize);
    let at = |x: i32, y: i32| (y - inner.y0) as usize * w + (x - inner.x0) as usize;
    let mut on = vec![false; w * h];
    strokes.iter().for_each(|&(x, y, _)| on[at(x, y)] = true);
    let mut crossing = vec![false; w * h];
    for comp in components(&on, w, h) {
        let outside = comp
            .iter()
            .any(|i| !glyph_area.contains(inner.x0 + (i % w) as i32, inner.y0 + (i / w) as i32));
        if outside {
            comp.into_iter().for_each(|i| crossing[i] = true);
        }
    }
    strokes.retain(|&(x, y, _)| !crossing[at(x, y)]);
    crossing
        .iter()
        .enumerate()
        .filter(|(_, c)| **c)
        .map(|(i, _)| (inner.x0 + (i % w) as i32, inner.y0 + (i / w) as i32))
        .collect()
}

/// 裝飾線與它外圍 1px（反鋸齒邊）標成 PROTECTED：修補不拿它當來源，修補後放回
/// P7f 嚴格擦字：不是字的筆畫（箭頭、格線、底牌邊）連同四鄰還原成這一框標記前的值，不被光暈、擴張擦到；
/// 不設成保護：保護的像素不當修補顏色來源，底牌色會補不回來。這一框之前已標記要擦的（別的框的字）不動
fn guard_lines(mask: &mut GrayImage, inner: &Rect, before: &[u8], pixels: &[(i32, i32)]) {
    let w = inner.width();
    for &(x, y) in pixels {
        for (dx, dy) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
            let (nx, ny) = (x + dx, y + dy);
            if inner.contains(nx, ny) {
                let old = before[((ny - inner.y0) * w + (nx - inner.x0)) as usize];
                if old != 255 {
                    mask.put_pixel(nx as u32, ny as u32, Luma([old]));
                }
            }
        }
    }
}

fn protect(mask: &mut GrayImage, inner: &Rect, pixels: &[(i32, i32)]) {
    for &(x, y) in pixels {
        for (dx, dy) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
            // 已標記要擦的像素（別的框的字）不可改成保護，否則修補後原字被放回
            if inner.contains(x + dx, y + dy)
                && mask.get_pixel((x + dx) as u32, (y + dy) as u32).0[0] != 255
            {
                mask.put_pixel(
                    (x + dx) as u32,
                    (y + dy) as u32,
                    Luma([super::inpaint::PROTECTED]),
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "mask_tests.rs"]
mod tests;
