//! 規格行「名稱:數值」（例：「毛丈:35mm」）Claude 常只翻名稱（zh「毛長」），數值被擦掉或範圍只指到名稱。
//! 譯文缺原文冒號後的數字時，補回「譯名:數值」；範圍沒包到該行後面的字時延伸到行尾（那些字沒有別的區塊用到才延伸）。

use super::schema::ImageBlock;
use crate::retext::ocr::OcrLine;

const SEPARATORS: [char; 2] = [':', '：'];

/// 原文冒號後含數字的部分（分隔字、數值）；沒有回 None
fn value_tail(ja: &str) -> Option<(char, &str)> {
    let at = ja.find(SEPARATORS)?;
    let sep = ja[at..].chars().next()?;
    let tail = ja[at + sep.len_utf8()..].trim();
    tail.chars().any(|c| c.is_ascii_digit()).then_some((sep, tail))
}

fn digits(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// 補回數值後的譯文；不用補回 None
pub fn with_value(ja: &str, zh: &str) -> Option<String> {
    let (sep, tail) = value_tail(ja)?;
    let zh = zh.trim();
    if zh.is_empty() || zh.contains(&digits(tail)) || zh.contains(SEPARATORS) {
        return None;
    }
    Some(format!("{zh}{sep}{tail}"))
}

/// 這段在該行的範圍延伸到行尾；行尾的字被別的區塊用到就不延伸
fn widen_to_line_end(blocks: &[ImageBlock], me: usize, lines: &[OcrLine]) -> Vec<super::schema::LineSpan> {
    let mut spans = blocks[me].lines.clone();
    let Some(last) = spans.last_mut() else { return spans };
    let Some(line) = lines.iter().find(|l| l.id == last.line) else { return spans };
    let end = line.words.len().saturating_sub(1);
    let taken = blocks.iter().enumerate().filter(|(i, _)| *i != me).flat_map(|(_, b)| &b.lines).any(|s| s.line == last.line && s.to > last.to);
    if !taken && last.to < end {
        last.to = end;
    }
    spans
}

/// 各區塊補回漏掉的規格數值
pub fn keep(blocks: Vec<ImageBlock>, lines: &[OcrLine]) -> Vec<ImageBlock> {
    let fixed: Vec<Option<String>> = blocks.iter().map(|b| if b.cells.is_empty() { with_value(&b.ja, &b.zh) } else { None }).collect();
    let spans: Vec<_> = fixed.iter().enumerate().map(|(i, f)| f.as_ref().map(|_| widen_to_line_end(&blocks, i, lines))).collect();
    blocks
        .into_iter()
        .zip(fixed.into_iter().zip(spans))
        .map(|(b, (zh, lines))| match (zh, lines) {
            (Some(zh), Some(lines)) => ImageBlock { zh, lines, ..b },
            _ => b,
        })
        .collect()
}

#[cfg(test)]
#[path = "image_values_tests.rs"]
mod tests;
