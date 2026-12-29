//! 同一行被拆成幾段的標題（裁示 51）：例「母の日ギフトラッピング」依顏色拆成 3 段。
//! 各段各排會被自己的小框限制（「母親節」塞不進「母の日」的框）；同一個 run 合成一行，在各段框的聯集內置中、字級一致，每段用自己的顏色。

use super::mask::Rect;
use super::typeset::{self, px_for_ink, scale_for_em, Align, Layout, Placed, IDEO_CENTER, INK_RATIO};
use super::{Fonts, Group};
use ab_glyph::{Font, ScaleFont};
use image::RgbaImage;

/// 段間字高差超過這個倍數就各段照自己的字高排（超大「2%」接「添加」），
/// 用聯集高度排會把小段放大、或各排各的在框重疊處字疊字
pub(super) const MIXED_SEGMENT_RATIO: f32 = 1.3;
/// 混排段之間的間距（後段字級的倍數）
const SEGMENT_GAP: f32 = 0.06;

/// 這個 run 的成員（依 groups 順序）
pub fn members(groups: &[Group], run: u32) -> Vec<usize> {
    let mut idx: Vec<usize> = groups
        .iter()
        .enumerate()
        .filter(|(_, g)| g.run == Some(run) && !g.unchanged)
        .map(|(i, _)| i)
        .collect();
    // 同一列由左到右（裁示 59：後來併進的段序號可能在後面，但位置在左邊）
    idx.sort_by_key(|i| groups[*i].boxes.first().map_or(0, |b| b.x0));
    idx
}

/// 各段框的聯集
pub fn union(groups: &[Group], idx: &[usize]) -> Option<Rect> {
    let rects: Vec<&Rect> = idx.iter().flat_map(|i| groups[*i].boxes.iter()).collect();
    Some(Rect {
        x0: rects.iter().map(|r| r.x0).min()?,
        y0: rects.iter().map(|r| r.y0).min()?,
        x1: rects.iter().map(|r| r.x1).max()?,
        y1: rects.iter().map(|r| r.y1).max()?,
    })
}

/// 把整行排好的字依各段的字數切開，各段一份 Layout（同字級）
pub fn split(layout: &Layout, counts: &[usize]) -> Vec<Layout> {
    let mut rest = layout.glyphs.as_slice();
    counts
        .iter()
        .map(|n| {
            let (head, tail) = rest.split_at((*n).min(rest.len()));
            rest = tail;
            Layout {
                px: layout.px,
                glyphs: head.to_vec(),
                lines_used: 1,
            }
        })
        .collect()
}

/// 整行對齊：各段都靠左就靠左（段落裡合併的行）；行首跟上下列的行首對齊成一欄
/// （靠左的清單，裁示 66：B084DRZ4JQ 圖 4 勾選清單）也靠左；否則置中（標題）
pub fn align(groups: &[Group], idx: &[usize]) -> Align {
    if !idx.is_empty() && idx.iter().all(|i| groups[*i].align == Align::Left) {
        return Align::Left;
    }
    match union(groups, idx) {
        Some(rect) if in_left_column(groups, idx, &rect) => Align::Left,
        _ => Align::Center,
    }
}

/// 上下列的距離上限（列高的倍數）與行首對齊的容差
const COLUMN_PITCH: f32 = 2.5;
const COLUMN_EDGE: f32 = 0.25;

/// 別的列（不在這個 run 裡，原字保留的也算）行首跟這一行對齊、行尾不對齊：
/// 原圖是靠左排的清單。置中的段落各行中心對齊，行首碰巧對齊時行尾也會對齊
/// （B0DGLNL2H1 圖 7「約1~2行內…」上下兩行）。上下列的左右緣用同一列所有段的聯集算；
/// 這一行只用 run 自己的框：同列不在 run 裡的段（B0HFJBNHFL 圖 9 句尾另成一段的「。」）
/// 併進來，行尾會跟上一行整行一樣寬，被當成置中（P29 質詢 2 試過，行首右移 5 像素）
fn in_left_column(groups: &[Group], idx: &[usize], rect: &Rect) -> bool {
    let h = rect.height() as f32;
    let all: Vec<&Rect> = groups.iter().flat_map(|g| g.boxes.iter()).collect();
    let row_of = |b: &Rect| {
        let same: Vec<&&Rect> = all
            .iter()
            .filter(|o| {
                let overlap = o.y1.min(b.y1) - o.y0.max(b.y0);
                overlap as f32 >= 0.7 * o.height().min(b.height()) as f32
            })
            .collect();
        let x0 = same.iter().map(|o| o.x0).min().unwrap_or(b.x0);
        let x1 = same.iter().map(|o| o.x1).max().unwrap_or(b.x1);
        (x0, x1)
    };
    groups.iter().enumerate().filter(|(j, _)| !idx.contains(j)).any(|(_, g)| {
        g.boxes.iter().any(|b| {
            let gap = (b.y0 - rect.y1).max(rect.y0 - b.y1) as f32;
            let (x0, x1) = row_of(b);
            gap >= 0.0
                && gap <= COLUMN_PITCH * h
                && ((x0 - rect.x0).abs() as f32) <= COLUMN_EDGE * h
                && ((x1 - rect.x1).abs() as f32) > h
        })
    })
}

/// 畫 `first` 所屬的整個 run（字級不超過 cap）；放不下回各段序號（列為排不下，整組都不畫）
/// 字距依第一段的字型排；各段用自己的字型畫（粗體段接細體段，例：「字體：如下所示。」接粗體紅字）
pub fn draw(
    layer: &mut RgbaImage,
    fonts: &Fonts,
    groups: &[Group],
    colors: &[[u8; 3]],
    first: usize,
    cap: f32,
) -> Vec<usize> {
    let Some(run) = groups[first].run else {
        return Vec::new();
    };
    let chunks = split_at_kept(groups, run, &members(groups, run));
    if chunks.len() > 1 {
        return chunks.iter().flat_map(|c| draw_chunk(layer, fonts, groups, colors, c, cap)).collect();
    }
    draw_chunk(layer, fonts, groups, colors, &chunks[0], cap)
}

/// P7h：同一行中間夾著保留原字的段（譯文跟原文一樣，例：「抗菌と消臭を同時に行う！」的「消臭」），
/// 合成一行排會跨過保留的字、疊上去；在保留段的位置切開，各組排在自己的框裡
pub(super) fn split_at_kept(groups: &[Group], run: u32, idx: &[usize]) -> Vec<Vec<usize>> {
    let kept: Vec<i32> = groups
        .iter()
        .filter(|g| g.run == Some(run) && g.unchanged)
        .flat_map(|g| g.boxes.iter().map(|b| (b.x0 + b.x1) / 2))
        .collect();
    let right = |i: usize| groups[i].boxes.iter().map(|b| b.x1).max().unwrap_or(0);
    let left = |i: usize| groups[i].boxes.iter().map(|b| b.x0).min().unwrap_or(0);
    let mut out: Vec<Vec<usize>> = vec![Vec::new()];
    for (k, i) in idx.iter().enumerate() {
        if k > 0 && kept.iter().any(|c| *c > right(idx[k - 1]) && *c < left(*i)) {
            out.push(Vec::new());
        }
        if let Some(v) = out.last_mut() {
            v.push(*i);
        }
    }
    out
}

/// 排一組相鄰的段（字級一致）；放不下回這組的段序號
fn draw_chunk(
    layer: &mut RgbaImage,
    fonts: &Fonts,
    groups: &[Group],
    colors: &[[u8; 3]],
    idx: &[usize],
    cap: f32,
) -> Vec<usize> {
    let Some(&head) = idx.first() else {
        return Vec::new();
    };
    let Ok(font) = fonts.for_group(&groups[head]) else {
        return idx.to_vec();
    };
    let font = &font;
    let idx = idx.to_vec();
    let texts: Vec<&str> = idx.iter().map(|i| groups[*i].zh.as_str()).collect();
    let all_zh = || idx.clone();
    let Some(rect) = union(groups, &idx) else {
        return all_zh();
    };
    // 大小字混排的分段：各段照自己框高排、依序緊接，整行等比縮小塞進聯集寬
    let heights: Vec<i32> = idx
        .iter()
        .map(|i| groups[*i].boxes.iter().map(Rect::height).max().unwrap_or(0))
        .collect();
    // 裁示 58：各段都有實測字高時用實測字高比（微斜的整行，寬段的框被傾斜撐高，不是字比較大）
    let inks: Vec<i32> = idx.iter().filter_map(|i| groups[*i].ink_height).map(|h| h.round() as i32).collect();
    let compared = if inks.len() == idx.len() { &inks } else { &heights };
    let (h_min, h_max) = (
        compared.iter().min().copied().unwrap_or(0),
        compared.iter().max().copied().unwrap_or(0),
    );
    if h_min > 0 && h_max as f32 > h_min as f32 * MIXED_SEGMENT_RATIO {
        return draw_mixed_segments(layer, fonts, groups, colors, &idx, &rect, cap);
    }
    let text: String = texts.concat();
    // 字級照原段框高（聯集被鄰行撐高時不可跟著變大壓到上方色帶）
    let mut hs = heights.clone();
    hs.sort_unstable();
    let cap = cap.min(hs[hs.len() / 2] as f32 / INK_RATIO * 1.05);
    // 量測制：各段實測墨跡高取中位數當整行字級依據，中心取第一段實測中心
    let mut inks: Vec<f32> = idx.iter().filter_map(|i| groups[*i].ink_height).collect();
    inks.sort_by(f32::total_cmp);
    let ink_h = inks.get(inks.len() / 2).copied();
    let ink_c = idx.iter().find_map(|i| groups[*i].ink_center);
    let Some(layout) = typeset::layout_measured(
        font,
        &text,
        std::slice::from_ref(&rect),
        align(groups, &idx),
        cap,
        ink_h,
        ink_c,
    ) else {
        return all_zh();
    };
    let counts: Vec<usize> = texts
        .iter()
        .map(|t| t.chars().filter(|c| *c != '\n').count())
        .collect();
    for (part, i) in split(&layout, &counts).iter().zip(&idx) {
        let own = fonts
            .get(groups[*i].face, groups[*i].bold)
            .unwrap_or_else(|_| font.clone());
        typeset::draw(
            layer,
            &own,
            part,
            colors.get(*i).copied().unwrap_or([0, 0, 0]),
        );
    }
    Vec::new()
}

/// 大小字混排分段（例：橘色超大「2%」接白色「添加」）：各段字級照自己框高，
/// 從聯集左緣依序緊接排（段間留小間距），總寬超出聯集就整行等比縮小；
/// 各段垂直中心對齊自己原框。回傳放不下的段序號（空＝成功）
fn draw_mixed_segments(
    layer: &mut RgbaImage,
    fonts: &Fonts,
    groups: &[Group],
    colors: &[[u8; 3]],
    idx: &[usize],
    rect: &Rect,
    cap: f32,
) -> Vec<usize> {
    // 每段：譯文、自己的框、照原框高的字級（裁示：右側字級多少左側就多少，
    // 上限不可把大段壓成小段大小；上限只在低於最小段時整行等比縮）
    let mut segs: Vec<(&str, Rect, f32)> = idx
        .iter()
        .filter_map(|i| {
            let b = groups[*i].boxes.first().copied()?;
            // 量測制：段字級照實測墨跡高（框高只當上限），不用框高推估
            let font = fonts.for_group(&groups[*i]).ok()?;
            let px = groups[*i]
                .ink_height
                .filter(|h| *h > 0.0)
                .map_or(b.height() as f32 / INK_RATIO, |h| {
                    px_for_ink(&font, &groups[*i].zh, h).min(b.height() as f32 / INK_RATIO)
                });
            Some((groups[*i].zh.as_str(), b, px))
        })
        .collect();
    if segs.len() != idx.len() {
        return idx.to_vec();
    }
    // 段高差不大（混色小行）多半是框高誤差：同行字級一致取中位數；
    // 差很大（2%＋添加）才照各段原字高。裁示：原圖字級多大譯文就多大
    let (lo, hi) = segs
        .iter()
        .map(|(_, _, px)| *px)
        .fold((f32::INFINITY, 0.0f32), |(lo, hi), px| {
            (lo.min(px), hi.max(px))
        });
    if hi <= lo * 1.6 {
        let mut pxs: Vec<f32> = segs.iter().map(|(_, _, px)| *px).collect();
        pxs.sort_by(f32::total_cmp);
        let med = pxs[pxs.len() / 2];
        segs.iter_mut().for_each(|seg| seg.2 = med);
    }
    let width_at = |s: f32| -> f32 {
        segs.iter()
            .enumerate()
            .map(|(k, (text, _, px))| {
                let Ok(font) = fonts.for_group(&groups[idx[k]]) else {
                    return 0.0;
                };
                let scaled = font.as_scaled(scale_for_em(&font, px * s));
                text.chars()
                    .filter(|c| *c != '\n')
                    .map(|c| scaled.h_advance(font.glyph_id(c)))
                    .sum::<f32>()
                    + if k + 1 < segs.len() {
                        SEGMENT_GAP * px * s
                    } else {
                        0.0
                    }
            })
            .sum()
    };
    let min_px = segs
        .iter()
        .map(|(_, _, px)| *px)
        .fold(f32::INFINITY, f32::min);
    let mut s = (cap / min_px).min(1.0);
    while width_at(s) > rect.width() as f32 {
        s *= typeset::SHRINK_STEP;
        if s < 0.45 {
            return idx.to_vec();
        }
    }
    let total = width_at(s);
    let mut x = match align(groups, idx) {
        Align::Left => rect.x0 as f32,
        _ => rect.x0 as f32 + (rect.width() as f32 - total).max(0.0) / 2.0,
    };
    for (k, (text, b, px)) in segs.iter().enumerate() {
        let i = idx[k];
        let Ok(font) = fonts.for_group(&groups[i]) else {
            return idx.to_vec();
        };
        let size = px * s;
        let scaled = font.as_scaled(scale_for_em(&font, size));
        let baseline = groups[i].ink_center.unwrap_or((b.y0 + b.y1) as f32 / 2.0) + IDEO_CENTER * size;
        let mut glyphs = Vec::new();
        for c in text.chars().filter(|c| *c != '\n') {
            glyphs.push(Placed {
                ch: c,
                x,
                baseline,
                size: Some(size),
            });
            x += scaled.h_advance(font.glyph_id(c));
        }
        typeset::draw(
            layer,
            &font,
            &Layout {
                px: size,
                glyphs,
                lines_used: 1,
            },
            colors.get(i).copied().unwrap_or([0, 0, 0]),
        );
        x += SEGMENT_GAP * size;
    }
    Vec::new()
}

#[cfg(test)]
#[path = "runs_tests.rs"]
mod tests;
