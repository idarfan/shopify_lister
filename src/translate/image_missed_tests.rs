use super::*;
use crate::retext::ocr::OcrWord;

/// B0DGLNL2H1 圖 6 標題的實際 Windows OCR：「す」疊在刷毛上沒認出來
fn title() -> OcrLine {
    let w = |t: &str, x0, x1| OcrWord { t: t.into(), x0, y0: 464, x1, y1: 504 };
    OcrLine {
        id: 1,
        words: vec![w("名", 56, 93), w("入", 101, 142), w("れ", 151, 190), w("彫", 192, 236), w("刻", 240, 280), w("承", 286, 331), w("り", 342, 358), w("ま", 374, 397)],
    }
}

fn span(from: usize, to: usize) -> LineSpan {
    LineSpan { line: 1, from, to }
}

#[test]
fn missed_last_character_is_covered() {
    let line = title();
    let boxes = cover(vec![line.span_rect(0, 7).unwrap()], &[span(0, 7)], &[&line], "名入れ彫刻承ります");
    assert_eq!(boxes[0].x0, 56);
    assert!(boxes[0].x1 >= 435, "延伸到「す」（約 404～440）：{:?}", boxes[0]);
}

#[test]
fn missed_first_character_is_covered() {
    let mut line = title();
    line.words.remove(0);
    let boxes = cover(vec![line.span_rect(0, 6).unwrap()], &[span(0, 6)], &[&line], "名入れ彫刻承りま");
    assert!(boxes[0].x0 < 101 - 30, "{:?}", boxes[0]);
}

#[test]
fn nothing_changes_when_ocr_has_every_character_or_text_does_not_match() {
    let line = title();
    let full = line.span_rect(0, 7).unwrap();
    assert_eq!(cover(vec![full], &[span(0, 7)], &[&line], "名入れ彫刻承りま"), vec![full]);
    assert_eq!(cover(vec![full], &[span(0, 7)], &[&line], "まったく別の文章です"), vec![full], "對不上（漏太多）不延伸");
}

#[test]
fn span_that_stops_before_the_line_end_is_not_widened() {
    // 範圍沒到行尾：後面的字 OCR 有認出來、屬於別段，不延伸
    let line = title();
    let part = line.span_rect(0, 5).unwrap();
    assert_eq!(cover(vec![part], &[span(0, 5)], &[&line], "名入れ彫刻承り"), vec![part]);
}
