//! Shopify 商品頁用的開場白（x-post-spec 裁示 73，P52）：和 X／Threads 共用同一筆開場白，
//! 但商品頁沒有人會回答問題，所以把結尾的問句拿掉。

/// 句子分界：分界字元留在前一句
const BOUNDARIES: [char; 6] = ['。', '！', '!', '？', '?', '\n'];

fn is_question_mark(c: char) -> bool {
    c == '？' || c == '?'
}

/// 拿掉結尾的問句（連續好幾句都拿掉）；空白或整段只有問句回 None。
/// 結尾不是問號（例如使用者改成陳述句，或問號後還有括號）整段照用。
pub fn shop_opener(text: &str) -> Option<String> {
    let mut rest = text.trim();
    while rest.chars().last().is_some_and(is_question_mark) {
        let body = &rest[..rest.len() - rest.chars().last().map_or(0, char::len_utf8)];
        let cut = body.char_indices().rfind(|(_, c)| BOUNDARIES.contains(c));
        rest = match cut {
            Some((i, c)) => body[..i + c.len_utf8()].trim(),
            None => "",
        };
    }
    (!rest.is_empty()).then(|| rest.to_owned())
}

#[cfg(test)]
#[path = "opener_shop_tests.rs"]
mod tests;
