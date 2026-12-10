//! 同一行被拆成幾段的標題（裁示 51）：Claude 依顏色把「母の日ギフトラッピング」拆成 3 段，
//! 但指的字範圍常偏掉（「母の日」只指到「の」）。各段原文接起來對得上該行 OCR 文字時，
//! 各段的框改用 OCR 字位置重算，並標同一個 run（排字時合成一行）。

use super::schema::ImageBlock;
use crate::retext::files::BlockStyle;
use crate::retext::ocr::OcrLine;

const HEADING: &str = "標題";

fn compact(text: &str) -> Vec<char> {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// 可以併的段：標題、只指一行、一般排字（不是表格、範圍估計、斜字、直書）
fn candidate(block: &ImageBlock, style: &Option<BlockStyle>) -> Option<u32> {
    let s = style.as_ref()?;
    let plain = s.pieces.is_empty() && !s.region && s.slant.is_none() && s.vertical != Some(true);
    (block.role == HEADING && block.lines.len() == 1 && plain).then(|| block.lines[0].line)
}

/// 每段在 OCR 行裡的字範圍（OCR 每個 word 一個字時才算）；對不上回 None
pub fn locate(parts: &[&str], line: &OcrLine) -> Option<Vec<(usize, usize)>> {
    if line.words.iter().any(|w| w.t.chars().count() != 1) {
        return None;
    }
    let ocr: Vec<char> = line.words.iter().filter_map(|w| w.t.chars().next()).collect();
    let joined: Vec<char> = parts.iter().flat_map(|p| compact(p)).collect();
    if joined.is_empty() || joined.len() > ocr.len() {
        return None;
    }
    let start = (0..=ocr.len() - joined.len()).find(|i| ocr[*i..*i + joined.len()] == joined[..])?;
    let mut at = start;
    Some(
        parts
            .iter()
            .map(|p| {
                let n = compact(p).len();
                let span = (at, at + n - 1);
                at += n;
                span
            })
            .collect(),
    )
}

/// 找出可以合成一行的標題段，改寫它們的框並標 run（run 編號＝第一段在 blocks 裡的序號）
pub fn link(blocks: &[ImageBlock], styles: Vec<Option<BlockStyle>>, lines: &[OcrLine]) -> Vec<Option<BlockStyle>> {
    let mut out = styles;
    let mut line_ids: Vec<u32> = blocks.iter().zip(&out).filter_map(|(b, s)| candidate(b, s)).collect();
    line_ids.sort();
    line_ids.dedup();
    for id in line_ids {
        let mut idx: Vec<usize> = (0..blocks.len()).filter(|i| candidate(&blocks[*i], &out[*i]) == Some(id)).collect();
        if idx.len() < 2 {
            continue;
        }
        idx.sort_by_key(|i| blocks[*i].lines[0].from);
        let Some(line) = lines.iter().find(|l| l.id == id) else { continue };
        let parts: Vec<&str> = idx.iter().map(|i| blocks[*i].ja.as_str()).collect();
        let Some(spans) = locate(&parts, line) else { continue };
        let run = idx[0] as u32;
        for (i, (from, to)) in idx.iter().zip(spans) {
            if let (Some(s), Some(rect)) = (out[*i].as_mut(), line.span_rect(from, to)) {
                s.boxes = vec![rect];
                s.glyphs = Vec::new();
                s.run = Some(run);
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "image_runs_tests.rs"]
mod tests;
