//! P7j：外框字上下兩種字（獎牌：上面紅色大字「発売前に2115人」、下面黑色小字「が予約した大注目商品」）。
//! 使用者裁示：照原圖分兩色兩種大小。譯文只有一整段，照上下兩塊能放的字數比例切開；數字不拆、數字後的單位跟著數字
use super::mask::Rect;
use image::RgbaImage;

/// 下面那塊小字
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lower {
    pub rect: Rect,
    pub color: [u8; 3],
    /// 原圖上下兩塊各約幾個全形字（每行墨跡寬÷行高；估譯文切點用）
    pub upper_em: f32,
    pub em: f32,
    /// 下面小字的行數（排字分行用）
    pub lines: usize,
}

/// 一列至少這個比例的像素是字色才算有字
const ROW_SHARE: f32 = 0.06;
/// 下面小字一列至少這個比例是暗色
const DARK_SHARE: f32 = 0.10;
/// 暗色：亮度上限
pub const DARK_LUMA: f32 = 70.0;
/// 與字身色的色差在這以內算字身
const BODY_DIST: f32 = 90.0;
/// 同一行裡最多空這麼多列
const LINE_GAP: usize = 3;
/// 比最高的行矮於這個倍數的不算一行
const LINE_MIN: f32 = 0.4;
/// 下面小字範圍放寬倍數
const LOWER_WIDEN: f32 = 1.4;
/// 下面小字至少這麼多列（像素）
const LOWER_MIN_H: i32 = 10;

fn luma(p: [u8; 4]) -> f32 {
    0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
}

fn dist(p: [u8; 4], c: [u8; 3]) -> f32 {
    (0..3).map(|i| (p[i] as f32 - c[i] as f32).powi(2)).sum::<f32>().sqrt()
}

/// 每列（字身像素數, 暗色像素數）
fn rows(img: &RgbaImage, area: &Rect, body: [u8; 3]) -> Vec<(usize, usize)> {
    (area.y0..area.y1)
        .map(|y| {
            (area.x0..area.x1).fold((0, 0), |(b, d), x| {
                let p = img.get_pixel(x as u32, y as u32).0;
                (b + (dist(p, body) < BODY_DIST) as usize, d + (luma(p) < DARK_LUMA) as usize)
            })
        })
        .collect()
}

/// 有字的列分成行（中間空不到 `LINE_GAP` 列的併成一行；比最高的行矮於 `LINE_MIN` 倍的不算，例：字身下的光暈）
fn lines(flags: &[bool]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, _) in flags.iter().enumerate().filter(|(_, f)| **f) {
        match out.last_mut() {
            Some(last) if i - last.1 <= LINE_GAP => last.1 = i,
            _ => out.push((i, i)),
        }
    }
    let tallest = out.iter().map(|l| l.1 - l.0 + 1).max().unwrap_or(0) as f32;
    out.into_iter().filter(|l| (l.1 - l.0 + 1) as f32 >= tallest * LINE_MIN).collect()
}

/// 一塊字約幾個全形字：每行（`is_ink` 的像素）墨跡寬（去掉兩端各 5%）÷行高
fn em_of(img: &RgbaImage, area: &Rect, y0: i32, rows: &[(usize, usize)], is_ink: impl Fn([u8; 4]) -> bool) -> f32 {
    rows.iter()
        .map(|&(a, b)| {
            let mut xs: Vec<i32> = (y0 + a as i32..=y0 + b as i32)
                .flat_map(|y| (area.x0..area.x1).map(move |x| (x, y)))
                .filter(|&(x, y)| is_ink(img.get_pixel(x as u32, y as u32).0))
                .map(|p| p.0)
                .collect();
            if xs.is_empty() {
                return 0.0;
            }
            xs.sort_unstable();
            let w = xs[xs.len() - 1 - xs.len() / 20] - xs[xs.len() / 20] + 1;
            w as f32 / (b - a + 1) as f32
        })
        .sum()
}

/// 字身（紅字）的範圍與下面的暗色小字。字身只取到最後一列紅字；下面接著一塊夠密的暗色列才算兩色
pub fn split_area(img: &RgbaImage, area: &Rect, body: [u8; 3]) -> (Rect, usize, Option<Lower>) {
    let w = area.width().max(1) as f32;
    let r = rows(img, area, body);
    let has_body: Vec<bool> = r.iter().map(|&(b, _)| b as f32 / w >= ROW_SHARE).collect();
    let (Some(top), Some(bottom)) = (has_body.iter().position(|&f| f), has_body.iter().rposition(|&f| f)) else {
        return (*area, 1, None);
    };
    let (uy0, uy1) = (area.y0 + top as i32, area.y0 + bottom as i32 + 1);
    // 橫向只到原紅字墨跡的左右（去掉兩端各 5%）：新字不排到月桂葉上（審查 P7j r1 問題 2）
    let mut red_x: Vec<i32> = (uy0..uy1)
        .flat_map(|y| (area.x0..area.x1).map(move |x| (x, y)))
        .filter(|&(x, y)| dist(img.get_pixel(x as u32, y as u32).0, body) < BODY_DIST)
        .map(|p| p.0)
        .collect();
    red_x.sort_unstable();
    let (ux0, ux1) = match red_x.len() {
        0 => (area.x0, area.x1),
        n => (red_x[n / 20], red_x[n - 1 - n / 20] + 1),
    };
    let upper = Rect { x0: ux0, y0: uy0, x1: ux1, y1: uy1 };
    let up_rows = lines(&has_body[top..=bottom]);
    let up_lines = up_rows.len().max(1);
    let dark: Vec<bool> = r.iter().map(|&(_, d)| d as f32 / w >= DARK_SHARE).collect();
    let below = &dark[bottom + 1..];
    let (Some(l0), Some(l1)) = (below.iter().position(|&f| f), below.iter().rposition(|&f| f)) else {
        return (upper, up_lines, None);
    };
    if (l1 - l0 + 1) < LOWER_MIN_H as usize {
        return (upper, up_lines, None);
    }
    let (y0, y1) = (upper.y1 + l0 as i32, upper.y1 + l1 as i32 + 1);
    let dark_px: Vec<(i32, i32)> = (y0..y1)
        .flat_map(|y| (area.x0..area.x1).map(move |x| (x, y)))
        .filter(|&(x, y)| luma(img.get_pixel(x as u32, y as u32).0) < DARK_LUMA)
        .collect();
    let mut xs: Vec<i32> = dark_px.iter().map(|p| p.0).collect();
    xs.sort_unstable();
    let (x0, x1) = (xs[xs.len() / 20], xs[xs.len() - 1 - xs.len() / 20] + 1);
    // 譯文字數跟原文不同：照原小字的中心往兩邊放寬 `LOWER_WIDEN` 倍，不超過整個範圍
    let (mid_x, half) = ((x0 + x1) as f32 / 2.0, (x1 - x0) as f32 * LOWER_WIDEN / 2.0);
    let (x0, x1) = (((mid_x - half) as i32).max(area.x0), ((mid_x + half) as i32).min(area.x1));
    let mut c: Vec<[u8; 4]> = dark_px.iter().map(|&(x, y)| img.get_pixel(x as u32, y as u32).0).collect();
    c.sort_by(|a, b| luma(*a).total_cmp(&luma(*b)));
    let mid = c[c.len() / 2];
    let low_rows = lines(&dark[bottom + 1 + l0..=bottom + 1 + l1]);
    let em = em_of(img, area, y0, &low_rows, |p| luma(p) < DARK_LUMA);
    let upper_em = em_of(img, area, upper.y0, &up_rows, |p| dist(p, body) < BODY_DIST);
    let lower = Lower { rect: Rect { x0, y0, x1, y1 }, color: [mid[0], mid[1], mid[2]], upper_em, em, lines: low_rows.len().max(1) };
    (upper, up_lines, Some(lower))
}

/// 字寬（全形＝1、半形 ASCII＝0.5）
fn em(c: char) -> f32 {
    if c.is_ascii() {
        0.5
    } else {
        1.0
    }
}

/// 把譯文切成上下兩段：上段字數占全部的 `share`（以字寬計）；切點落在數字中間或數字剛結束時，
/// 切到數字和它後面一個字（單位，例：「2115人」）之後
pub fn split_text(zh: &str, share: f32) -> (String, String) {
    let chars: Vec<char> = zh.chars().collect();
    let total: f32 = chars.iter().map(|&c| em(c)).sum();
    let target = total * share.clamp(0.0, 1.0);
    let mut acc = 0.0;
    let mut cut = chars.len();
    for (i, &c) in chars.iter().enumerate() {
        if acc + em(c) / 2.0 > target {
            cut = i;
            break;
        }
        acc += em(c);
    }
    let digit = |i: usize| chars.get(i).is_some_and(|c| c.is_ascii_digit());
    if cut > 0 && (digit(cut) || digit(cut - 1)) {
        while digit(cut) {
            cut += 1;
        }
        if cut < chars.len() && !chars[cut].is_ascii() {
            cut += 1;
        }
    }
    let cut = cut.clamp(1, chars.len().saturating_sub(1).max(1));
    (chars[..cut].iter().collect(), chars[cut..].iter().collect())
}

#[cfg(test)]
#[path = "two_tone_tests.rs"]
mod tests;

fn inset(r: &Rect, by: f32) -> Rect {
    let by = by.round() as i32;
    Rect { x0: r.x0 + by, y0: r.y0 + by, x1: (r.x1 - by).max(r.x0 + by + 1), y1: (r.y1 - by).max(r.y0 + by + 1) }
}

/// 最小字級＝行高的這個比例；再小就算放不下
const MIN_SHRINK: f32 = 0.5;
/// 每次縮字的比例
const SHRINK_STEP: f32 = 0.95;

/// 照原字行數排在範圍內（各行平分範圍高、置中）：從行高的字級起，橫向放不下或數字被拆到兩行就縮字
/// （審查 P7j r1 問題 2：字不排到月桂葉上）。數字前面只剩一個字被擠到下一行時（「上市前已／有2115人」）
/// 也再縮字，改在數字前換行（使用者裁示：「上市前已有／2115人」）；縮到下限都做不到才接受
fn fit_rows(font: &ab_glyph::FontRef, text: &str, rect: &Rect, lines: usize) -> Option<super::typeset::Layout> {
    let rows = super::density::even_rows(rect, lines as i32);
    let start = rect.height() as f32 / lines as f32;
    let fits: Vec<super::typeset::Layout> = std::iter::successors(Some(start), |px| Some(px * SHRINK_STEP))
        .take_while(|px| *px >= start * MIN_SHRINK)
        .filter_map(|px| super::typeset::layout_wrapped(font, text, &rows, super::typeset::Align::Center, px))
        .filter(|l| !splits_number(l))
        .collect();
    let tidy = fits.iter().position(|l| !orphan_before_number(l));
    let pick = tidy.or(if fits.is_empty() { None } else { Some(0) })?;
    fits.into_iter().nth(pick)
}

/// 兩行以上的字：換行照 `joint`（整段共用一個字級排好的），每行再各自用自己那列放得下的最大字級
/// （使用者裁示：「2115人」不跟著「上市前已有」縮小）。行數跟列數不同就照原樣一個字級
fn per_line(font: &ab_glyph::FontRef, joint: &super::typeset::Layout, rect: &Rect, lines: usize) -> Vec<super::typeset::Layout> {
    let mut texts: Vec<(f32, String)> = Vec::new();
    for g in &joint.glyphs {
        match texts.last_mut() {
            Some((b, t)) if *b == g.baseline => t.push(g.ch),
            _ => texts.push((g.baseline, g.ch.to_string())),
        }
    }
    if lines < 2 || texts.len() != lines {
        return vec![joint.clone()];
    }
    let rows = super::density::even_rows(rect, lines as i32);
    let each: Option<Vec<super::typeset::Layout>> = texts
        .iter()
        .zip(&rows)
        .map(|((_, t), row)| fit_rows(font, t, row, 1).filter(|l| l.px >= joint.px))
        .collect();
    each.unwrap_or_else(|| vec![joint.clone()])
}

/// 有沒有一行開頭只有一個字、緊接著就是數字（那個字應該留在上一行：「有／2115人」）
fn orphan_before_number(l: &super::typeset::Layout) -> bool {
    l.glyphs.windows(3).any(|w| {
        w[0].baseline != w[1].baseline && w[1].baseline == w[2].baseline && !w[1].ch.is_ascii_digit() && w[2].ch.is_ascii_digit()
    })
}

/// 排好的字裡，有沒有相鄰兩個數字落在不同行（「突破1／0萬個」）
fn splits_number(l: &super::typeset::Layout) -> bool {
    l.glyphs.windows(2).any(|w| w[0].ch.is_ascii_digit() && w[1].ch.is_ascii_digit() && w[0].baseline != w[1].baseline)
}

/// 畫外框字：排在原字身範圍（`ring.text`），用推回的原字級。下面有另一色小字時，譯文照上下兩塊原字數比例切開，
/// 下段照小字的行數排在小字範圍；都畫外框
pub fn draw(layer: &mut RgbaImage, font: &ab_glyph::FontRef, g: &super::Group, color: [u8; 3], ring: super::outline::Outline) -> bool {
    let (top, bottom) = match g.lower {
        Some(low) => split_text(&g.zh, low.upper_em / (low.upper_em + low.em).max(1.0)),
        None => (g.zh.clone(), String::new()),
    };
    // 字級照原字身實際行數推（照日文字數推的會偏小：獎牌 2 的「非常用／トイレセット」）；
    // 範圍往內縮一個外框寬，外框也留在原字身範圍內（不壓到上面別段的小字、獎牌邊）
    let text = inset(&ring.text, ring.text.height() as f32 / ring.lines as f32 * super::outline::WIDTH);
    let Some(upper) = fit_rows(font, &top, &text, ring.lines) else {
        return false;
    };
    let lower = match g.lower {
        Some(low) => match fit_rows(font, &bottom, &low.rect, low.lines) {
            Some(l) => Some((l, low.color)),
            None => return false,
        },
        None => None,
    };
    for l in per_line(font, &upper, &text, ring.lines) {
        super::outline::draw(layer, font, &l, color, ring.color);
    }
    if let Some((l, c)) = lower {
        super::outline::draw(layer, font, &l, c, ring.color);
    }
    true
}
