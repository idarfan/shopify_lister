//! 大小字混排（使用者裁示 2026-12-07：照原版面的字大小排，例：「各種4袋入り」的「4」比其他字大一號）。
//! 原圖每個字的框來自 OCR（一個字一個框，英數連在一起算一個）。譯文切成單位（漢字一字一個、英數連續算一個），
//! 英數單位對應原圖的英數字框、其他單位依序對應原圖的非英數字框，字高跟著原字，垂直中心也跟著原字；
//! 單位從左到右緊接排開，整行放不下就等比縮小（下限同一般排字）。

use super::mask::Rect;
use super::typeset::{px_for_ink, scale_for_em, Align, Layout, Placed, IDEO_CENTER, INK_RATIO, SHRINK_STEP};
use ab_glyph::{Font, FontRef, ScaleFont};

/// 原圖一個字（英數連續算一個）的 OCR 文字與字框
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct GlyphBox {
    pub t: String,
    pub rect: Rect,
}

/// 最高字到一般字（只看漢字、英數）的這個倍數才算大小字混排（否則照一般排字）。B0DGLNL2H1 圖 7「日本語の場合:HGP教科書体」是 30／25＝1.2，剛好在邊上
pub const MIXED_RATIO: f32 = 1.15;
/// 單位之間的字距（字級的倍數）
const UNIT_GAP: f32 = 0.04;

fn is_alnum(c: char) -> bool {
    c.is_ascii_alphanumeric() || ".%,/".contains(c)
}

/// 譯文切成單位：英數連續算一個，空白丟掉，其他一字一個
fn units(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut prev_alnum = false;
    let mut prev_digit = false;
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        let alnum = is_alnum(c);
        // 數字與單位字母分開（「50mm」→「50」「mm」）：原圖數字大、
        // 單位跟標籤一樣大，整串同高會寬度膨脹逼整列縮小
        match out.last_mut() {
            Some(last) if alnum && prev_alnum && c.is_ascii_digit() == prev_digit => last.push(c),
            _ => out.push(c.to_string()),
        }
        prev_alnum = alnum;
        prev_digit = c.is_ascii_digit();
    }
    out
}

/// 算英數單位：全是半形、而且至少有一個字母或數字。OCR 單獨認出的標點（「:」認成「.」）不算，否則「Ginyanma」會對到小小的「.」；
/// 黏著標點的英文字（OCR 的「:Constantia」）照樣算英數
fn is_alnum_word(t: &str) -> bool {
    t.chars().all(|c| c.is_ascii() && !c.is_ascii_whitespace())
        && t.chars().any(|c| c.is_ascii_alphanumeric())
}

/// 依英數項目切段：回傳（英數項目、各段非英數項目）；第 k 段是第 k 個英數之前的非英數
fn segments<T: Clone>(items: &[T], alnum: impl Fn(&T) -> bool) -> (Vec<T>, Vec<Vec<T>>) {
    let mut words = Vec::new();
    let mut segs = vec![Vec::new()];
    for it in items {
        if alnum(it) {
            words.push(it.clone());
            segs.push(Vec::new());
        } else if let Some(last) = segs.last_mut() {
            last.push(it.clone());
        }
    }
    (words, segs)
}

/// 段內依比例對應：頭對頭、尾對尾（例：「日文：」對「日本語の場合:」，「：」對到「:」）
fn spread(n: usize, pool: &[Rect]) -> Vec<Option<Rect>> {
    (0..n)
        .map(|i| match (n, pool.len()) {
            (_, 0) => None,
            (1, _) => pool.first().copied(),
            (n, m) => pool.get((i * (m - 1) + (n - 1) / 2) / (n - 1)).copied(),
        })
        .collect()
}

/// 非英數單位依序對應的原字框：以英數為界分段、段內依比例；段數對不上就整串依比例
fn other_refs(units: &[String], glyphs: &[GlyphBox]) -> Vec<Option<Rect>> {
    let (_, gsegs) = segments(glyphs, |g| is_alnum_word(&g.t));
    let gsegs: Vec<Vec<Rect>> = gsegs
        .iter()
        .map(|s| s.iter().map(|g| g.rect).collect())
        .collect();
    let (_, usegs) = segments(units, |u| is_alnum_word(u));
    let all: Vec<Rect> = gsegs.concat();
    if usegs.len() != gsegs.len() {
        return spread(usegs.iter().map(Vec::len).sum(), &all);
    }
    usegs
        .iter()
        .zip(&gsegs)
        .flat_map(|(u, g)| {
            if g.is_empty() {
                vec![all.last().copied(); u.len()]
            } else {
                spread(u.len(), g)
            }
        })
        .collect()
}

/// 原字高度的中位數；沒有字回 None
pub fn median_height(glyphs: &[GlyphBox]) -> Option<i32> {
    let mut hs: Vec<i32> = glyphs.iter().map(|g| g.rect.height()).collect();
    hs.sort_unstable();
    hs.get(hs.len() / 2).copied()
}

fn is_kana(c: char) -> bool {
    ('\u{3040}'..='\u{30FF}').contains(&c)
}

/// 原圖有明顯比一般字大的字（最高字 ≥ 中位數 × MIXED_RATIO）才算混排。
/// 只有假名比較小、沒有放大字的不算（使用者裁示：不然小號會落到「餓」這種中文字上）
pub fn is_mixed(glyphs: &[GlyphBox]) -> bool {
    // 只看漢字與英數：括號本來就比字高、假名的字高隨字形差很多（「ラ」高「シ」矮、小「ッ」）。
    // 實例：B0DGLNL2H1 圖 12「ブラック×シルバー」字一樣大，被當成混排後「黑」「銀」落到小框上
    let mut hs: Vec<i32> = glyphs
        .iter()
        .filter(|g| g.t.chars().any(|c| c.is_alphanumeric() && !is_kana(c)))
        .map(|g| g.rect.height())
        .filter(|h| *h > 0)
        .collect();
    hs.sort_unstable();
    match (hs.last(), hs.get(hs.len() / 2)) {
        (Some(max), Some(med)) => *max as f32 >= *med as f32 * MIXED_RATIO,
        _ => false,
    }
}

/// 每個單位對應的原字框：英數依序對英數（用完沿用最後一個）、非英數見 `other_refs`；那一組沒有字就用另一組的最後一個
fn assign(units: &[String], glyphs: &[GlyphBox]) -> Option<Vec<Rect>> {
    let words: Vec<Rect> = glyphs
        .iter()
        .filter(|g| is_alnum_word(&g.t))
        .map(|g| g.rect)
        .collect();
    let others: Vec<Rect> = glyphs
        .iter()
        .filter(|g| !is_alnum_word(&g.t))
        .map(|g| g.rect)
        .collect();
    let refs = other_refs(units, glyphs);
    let (mut a, mut o) = (0, 0);
    let picked: Option<Vec<Rect>> = units
        .iter()
        .map(|u| {
            if is_alnum_word(u) {
                a += 1;
                match words.get(a - 1) {
                    Some(r) => Some(*r),
                    // OCR 把「50mm」認成一個字框、譯文拆成「50」「mm」：
                    // 單位字母用一般字高，不跟數字同高
                    None if u.chars().all(|c| c.is_ascii_alphabetic()) => {
                        let base = words.last().or(others.last()).copied()?;
                        let h = median_height(glyphs).unwrap_or(base.height());
                        let c = (base.y0 + base.y1) / 2;
                        Some(Rect { y0: c - h / 2, y1: c - h / 2 + h, ..base })
                    }
                    None => words.last().or(others.last()).copied(),
                }
            } else {
                o += 1;
                refs.get(o - 1)
                    .copied()
                    .flatten()
                    .or(others.last().copied())
                    .or(words.last().copied())
            }
        })
        .collect();
    Some(without_dots(picked?, median_height(glyphs).unwrap_or(0)))
}

/// 對到標點小框（不到一般字高的 1/3，例：OCR 的「.」只有 3 像素）的單位改用前一個單位的框，不然「：」會小到看不見
fn without_dots(refs: Vec<Rect>, median: i32) -> Vec<Rect> {
    let tiny = |r: &Rect| r.height() * 3 < median;
    let mut out: Vec<Rect> = Vec::with_capacity(refs.len());
    for (i, r) in refs.iter().enumerate() {
        let near = out
            .last()
            .copied()
            .or_else(|| refs[i + 1..].iter().find(|n| !tiny(n)).copied());
        out.push(if tiny(r) { near.unwrap_or(*r) } else { *r });
    }
    out
}

/// 混排的基準字級（一般字/標籤的中位字高換算）；清單字級一致的上限以此為準，
/// 數字等大字照原比例放大，不被上限壓成標籤大小
pub fn base_px(glyphs: &[GlyphBox]) -> Option<f32> {
    median_height(glyphs).map(|h| h as f32 / INK_RATIO)
}

/// 一般排字的字級上限：原字框中位高（框被鄰行/筆刷帶撐高時，
/// 字級仍照原字大小，不可變大壓到上方色帶。裁示：原圖字級多大譯文就多大）
pub fn glyph_cap(glyphs: &[GlyphBox]) -> f32 {
    base_px(glyphs).map_or(f32::INFINITY, |px| px * 1.05)
}

/// 混排；放不下（縮到下限仍超出行框）回 None
pub fn layout(
    font: &FontRef,
    text: &str,
    line: &Rect,
    glyphs: &[GlyphBox],
    align: Align,
) -> Option<Layout> {
    layout_capped(font, text, line, glyphs, align, f32::INFINITY, None)
}

/// 同 `layout`，但基準字級不超過 cap（同清單字級一致用）；
/// 超框會壓到其它物品時整行等比小一級塞入（下限 0.45，同單行排字），絕不溢出
pub fn layout_capped(
    font: &FontRef,
    text: &str,
    line: &Rect,
    glyphs: &[GlyphBox],
    align: Align,
    cap: f32,
    ink_h: Option<f32>,
) -> Option<Layout> {
    let units = units(text);
    let refs = assign(&units, glyphs)?;
    // 量測制：實測墨跡高對齊一般字（中位字框高）換算，各單位照比例縮放，
    // 大字（2%）與小字（添加）都照原字實測比例，不照框高推估
    let measure = ink_h
        .filter(|h| *h > 0.0)
        .zip(median_height(glyphs))
        .map_or(1.0, |(h, med)| {
            (px_for_ink(font, text, h) * INK_RATIO / med as f32).clamp(0.7, 1.05)
        });
    let width_at = |s: f32| -> f32 {
        units
            .iter()
            .zip(&refs)
            .map(|(u, r)| {
                let px = r.height() as f32 / INK_RATIO * measure * s;
                let scaled = font.as_scaled(scale_for_em(font, px));
                u.chars()
                    .map(|c| scaled.h_advance(font.glyph_id(c)))
                    .sum::<f32>()
                    + UNIT_GAP * px
            })
            .sum()
    };
    // 右側的字級是多少左側就多少：先照原字高排，只有清單一致上限或超框時才縮。
    // cap 是最終基準字級（含超寬縮放的 natural px）：分母要含 measure，
    // 只除 base 會把量測換算再縮一次，整列字變小（圖10碎段實例）
    let mut s = base_px(glyphs).map_or(1.0, |base| (cap / (base * measure)).min(1.0));
    while width_at(s) > line.width() as f32 {
        s *= SHRINK_STEP;
        if s < 0.45 {
            return None;
        }
    }
    let total = width_at(s);
    let mut x = match align {
        Align::Center => line.x0 as f32 + (line.width() as f32 - total).max(0.0) / 2.0,
        _ => line.x0 as f32,
    };
    let mut placed = Vec::new();
    for (u, r) in units.iter().zip(&refs) {
        let px = r.height() as f32 / INK_RATIO * measure * s;
        let scaled = font.as_scaled(scale_for_em(font, px));
        let baseline = (r.y0 + r.y1) as f32 / 2.0 + IDEO_CENTER * px;
        for c in u.chars() {
            placed.push(Placed {
                ch: c,
                x,
                baseline,
                size: Some(px),
            });
            x += scaled.h_advance(font.glyph_id(c));
        }
        x += UNIT_GAP * px;
    }
    if align == Align::ValueEnd {
        push_value_to_end(font, &mut placed, line.x1 as f32);
    }
    let px = base_px(glyphs)? * measure * s;
    Some(Layout {
        px,
        glyphs: placed,
        lines_used: 1,
    })
}

/// 裁示 56：結尾連續的數字往右推到 `right`（原圖單位保留在框右邊），空白留在標籤與數字之間
fn push_value_to_end(font: &FontRef, placed: &mut [Placed], right: f32) {
    let tail = placed.iter().rev().take_while(|g| g.ch.is_ascii_digit() || g.ch == '.' || g.ch == ',').count();
    let Some(last) = placed.last() else { return };
    if tail == 0 || tail == placed.len() {
        return;
    }
    let size = last.size.unwrap_or(0.0);
    let end = last.x + font.as_scaled(scale_for_em(font, size)).h_advance(font.glyph_id(last.ch));
    let shift = right - end;
    if shift > 0.0 {
        let n = placed.len();
        placed[n - tail..].iter_mut().for_each(|g| g.x += shift);
    }
}

#[cfg(test)]
#[path = "mixed_tests.rs"]
mod tests;
