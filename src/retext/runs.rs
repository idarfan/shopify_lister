//! 同一行被拆成幾段的標題（裁示 51）：例「母の日ギフトラッピング」依顏色拆成 3 段。
//! 各段各排會被自己的小框限制（「母親節」塞不進「母の日」的框）；同一個 run 合成一行，在各段框的聯集內置中、字級一致，每段用自己的顏色。

use super::mask::Rect;
use super::typeset::{self, Align, Layout};
use super::{Fonts, Group};
use image::RgbaImage;

/// 這個 run 的成員（依 groups 順序）
pub fn members(groups: &[Group], run: u32) -> Vec<usize> {
    groups.iter().enumerate().filter(|(_, g)| g.run == Some(run) && !g.unchanged).map(|(i, _)| i).collect()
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
            Layout { px: layout.px, glyphs: head.to_vec(), lines_used: 1 }
        })
        .collect()
}

/// 整行對齊：各段都靠左就靠左（段落裡合併的行），否則置中（標題）
pub fn align(groups: &[Group], idx: &[usize]) -> Align {
    if !idx.is_empty() && idx.iter().all(|i| groups[*i].align == Align::Left) {
        Align::Left
    } else {
        Align::Center
    }
}

/// 畫 `first` 所屬的整個 run（字級不超過 cap）；放不下回各段序號（列為排不下，整組都不畫）
/// 字距依第一段的字型排；各段用自己的字型畫（粗體段接細體段，例：「字體：如下所示。」接粗體紅字）
pub fn draw(layer: &mut RgbaImage, fonts: &Fonts, groups: &[Group], colors: &[[u8; 3]], first: usize, cap: f32) -> Vec<usize> {
    let Ok(font) = fonts.get(groups[first].face, groups[first].bold) else { return members(groups, groups[first].run.unwrap_or(0)) };
    let font = &font;
    let Some(run) = groups[first].run else { return Vec::new() };
    let idx = members(groups, run);
    let texts: Vec<&str> = idx.iter().map(|i| groups[*i].zh.as_str()).collect();
    let all_zh = || idx.clone();
    let Some(rect) = union(groups, &idx) else { return all_zh() };
    let text: String = texts.concat();
    let Some(layout) = typeset::layout_capped(font, &text, std::slice::from_ref(&rect), align(groups, &idx), cap) else { return all_zh() };
    let counts: Vec<usize> = texts.iter().map(|t| t.chars().filter(|c| *c != '\n').count()).collect();
    for (part, i) in split(&layout, &counts).iter().zip(&idx) {
        let own = fonts.get(groups[*i].face, groups[*i].bold).unwrap_or_else(|_| font.clone());
        typeset::draw(layer, &own, part, colors.get(*i).copied().unwrap_or([0, 0, 0]));
    }
    Vec::new()
}

#[cfg(test)]
#[path = "runs_tests.rs"]
mod tests;
