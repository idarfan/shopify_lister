//! 換行位置（裁示 66）：只在詞與詞之間換行（「想輕鬆吃點東／西」→「想輕鬆吃點／東西」），
//! 收尾括號與標點不放行首、開頭括號不放行尾（「【雕刻內容／】後確定」）。
//! 斷詞用 Unicode 聯盟 ICU4X 的詞典斷詞（中日文）。

use icu_segmenter::options::WordBreakInvariantOptions;
use icu_segmenter::{WordSegmenter, WordSegmenterBorrowed};
use std::sync::LazyLock;

/// 斷詞器只建一次（`fill` 在縮字迴圈裡會一直呼叫 `breaks`；P29 質詢 3）
static SEGMENTER: LazyLock<WordSegmenterBorrowed<'static>> =
    LazyLock::new(|| WordSegmenter::new_dictionary(WordBreakInvariantOptions::default()));

/// 不可放在行首的字（收尾標點與括號）
pub const NO_LINE_START: &str = "，。、）」』】〕》〉］｝：；！？％・…‥";
/// 不可放在行尾的字（開頭括號）
pub const NO_LINE_END: &str = "（「『【〔《〈［｛";

/// 短的括號內容（「【雕刻內容】」）整段不拆：最多幾個字
const KEEP_BRACKETED: usize = 8;
const PAIRS: [(char, char); 5] = [('【', '】'), ('「', '」'), ('『', '』'), ('（', '）'), ('〔', '〕')];

/// 短括號內的位置（開頭括號之後到收尾括號）
fn inside_short_brackets(chars: &[char]) -> Vec<bool> {
    let mut inside = vec![false; chars.len()];
    for (i, c) in chars.iter().enumerate() {
        let Some((_, close)) = PAIRS.iter().find(|(o, _)| o == c) else {
            continue;
        };
        if let Some(len) = chars[i + 1..].iter().take(KEEP_BRACKETED + 1).position(|d| d == close) {
            inside[i + 1..=i + 1 + len].iter_mut().for_each(|v| *v = true);
        }
    }
    inside
}

/// 範圍符號（「300mm～400mm」）
const TILDES: &str = "～〜~";

/// P7i：範圍符號跟兩邊的英數字黏在一起，不從中間換行（「耐水壓300mm～／400mm」）
fn range_join(prev: char, cur: char) -> bool {
    (TILDES.contains(prev) && cur.is_ascii_alphanumeric()) || (prev.is_ascii_alphanumeric() && TILDES.contains(cur))
}

/// 每個字前面可不可以換行（第 0 個字恆為 false）
pub fn breaks(chars: &[char]) -> Vec<bool> {
    let inside = inside_short_brackets(chars);
    let text: String = chars.iter().collect();
    let mut bound = vec![false; text.len() + 1];
    SEGMENTER.segment_str(&text).for_each(|at| bound[at] = true);
    let mut byte = 0;
    chars
        .iter()
        .enumerate()
        .map(|(i, ch)| {
            let at = byte;
            byte += ch.len_utf8();
            i > 0
                && bound[at]
                && !NO_LINE_START.contains(*ch)
                && !NO_LINE_END.contains(chars[i - 1])
                && !inside[i]
                && !range_join(chars[i - 1], *ch)
        })
        .collect()
}

#[cfg(test)]
#[path = "wrap_tests.rs"]
mod tests;
