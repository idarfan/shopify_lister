use super::*;
use crate::retext::ocr::OcrWord;

/// B0DGLNL2H1 圖 15 的實際 Windows OCR（第 2 行數字辨識錯：「13第れm」）
fn lines() -> Vec<OcrLine> {
    let line = |id, text: &[&str], y0| {
        let words = text.iter().enumerate().map(|(i, t)| OcrWord { t: (*t).into(), x0: 112 + 24 * i as i32, y0, x1: 134 + 24 * i as i32, y1: y0 + 24 }).collect();
        OcrLine { id, words }
    };
    vec![line(1, &["毛", "丈", ":", "35mm"], 115), line(2, &["全", "長", "・", "13第れm"], 147)]
}

fn block(ja: &str, zh: &str, line: u32, to: usize) -> ImageBlock {
    serde_json::from_value(serde_json::json!({ "role": "規格", "ja": ja, "zh": zh, "lines": [{"line": line, "from": 0, "to": to}] })).unwrap()
}

#[test]
fn missing_value_is_added_back_with_the_original_separator() {
    assert_eq!(with_value("毛丈:35mm", "毛長").as_deref(), Some("毛長:35mm"));
    assert_eq!(with_value("全長：135mm", "全長").as_deref(), Some("全長：135mm"));
}

#[test]
fn translations_that_keep_the_value_or_have_no_value_are_left_alone() {
    assert_eq!(with_value("毛丈:10mm", "毛長:10mm"), None);
    assert_eq!(with_value("彫刻位置：", "雕刻位置："), None);
    assert_eq!(with_value("書体：以下の通りとなります。", "字體：如下所示。"), None);
    assert_eq!(with_value("山羊毛", "山羊毛"), None);
}

#[test]
fn label_only_span_is_widened_to_the_line_end() {
    // 實例：「全長:135mm」Claude 只指「全長」（0～1），譯文只有「全長」→ 數值補回、範圍延伸到行尾
    let out = keep(vec![block("毛丈:35mm", "毛長", 1, 3), block("全長:135mm", "全長", 2, 1)], &lines());
    assert_eq!(out[0].zh, "毛長:35mm");
    assert_eq!(out[0].lines[0].to, 3);
    assert_eq!(out[1].zh, "全長:135mm");
    assert_eq!(out[1].lines[0].to, 3, "範圍延伸到行尾，原圖的「:135mm」一起擦掉重畫");
}

#[test]
fn span_is_not_widened_over_words_another_block_uses() {
    let mut other = block("135mm", "135mm", 2, 3);
    other.lines[0].from = 2;
    let out = keep(vec![block("全長:135mm", "全長", 2, 1), other], &lines());
    assert_eq!(out[0].zh, "全長:135mm");
    assert_eq!(out[0].lines[0].to, 1, "行尾的字已有別的區塊，不延伸");
}
