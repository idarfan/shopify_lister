//! OCR 漏認行頭或行尾的字（例：B0DGLNL2H1 圖 6「名入れ彫刻承ります」的「す」疊在刷毛上，OCR 只認到「ま」），
//! 框只到 OCR 認出的字，漏掉的字沒擦、留在換字圖上（「提供刻名服務　す」）。
//! 原文比 OCR 多出結尾（或開頭）的字、而且範圍已到行尾（行頭）時，依平均字寬把框延伸過去。

use super::schema::LineSpan;
use crate::retext::ocr::OcrLine;
use crate::retext::Rect;

/// 最多補幾個漏認的字（漏太多多半是原文跟 OCR 對不上，不是漏認）
const MAX_MISSED: usize = 2;

fn compact(text: &str) -> Vec<char> {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// 延伸後的框（跟 spans 一一對應）；不用延伸照原樣
pub fn cover(boxes: Vec<Rect>, spans: &[LineSpan], lines: &[&OcrLine], ja: &str) -> Vec<Rect> {
    let (Some(first), Some(last)) = (spans.first(), spans.last()) else { return boxes };
    let span_text = |s: &LineSpan, l: &OcrLine| -> String { l.words.get(s.from..=s.to).map(|w| w.iter().map(|w| w.t.as_str()).collect()).unwrap_or_default() };
    let ocr: Vec<char> = compact(&spans.iter().zip(lines).map(|(s, l)| span_text(s, l)).collect::<String>());
    let ja = compact(ja);
    let missed = ja.len().saturating_sub(ocr.len());
    if ocr.is_empty() || missed == 0 || missed > MAX_MISSED {
        return boxes;
    }
    let advance = |i: usize| -> Option<i32> {
        let b = boxes.get(i)?;
        let n = compact(&span_text(&spans[i], lines[i])).len().max(1) as i32;
        (b.width() >= b.height()).then_some(b.width() / n)
    };
    let mut out = boxes.clone();
    let end = boxes.len() - 1;
    if ja.starts_with(&ocr) && last.to + 1 == lines[end].words.len() {
        if let Some(adv) = advance(end) {
            out[end].x1 += adv * missed as i32;
        }
    } else if ja.ends_with(&ocr) && first.from == 0 {
        if let Some(adv) = advance(0) {
            out[0].x0 = (out[0].x0 - adv * missed as i32).max(0);
        }
    }
    out
}

#[cfg(test)]
#[path = "image_missed_tests.rs"]
mod tests;
