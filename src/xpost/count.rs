//! X 的加權字數（P0 實測確認，2026-12-07）：
//! 一般字（U+0000–U+10FF 及少數標點區段）算 1，中日韓等其他字算 2，emoji 算 2，
//! 網址（http://、https://、www. 開頭）不論長短算 23。上限 25,000（設定檔 `x_char_limit`）。

/// 網址一律算 23
pub const URL_WEIGHT: usize = 23;
/// emoji（含膚色、變體選擇符、ZWJ 組合）整組算 2
pub const EMOJI_WEIGHT: usize = 2;

/// twitter-text v3 的權重 1 區段（其餘算 2）
const LIGHT_RANGES: [(u32, u32); 4] = [(0x0000, 0x10FF), (0x2000, 0x200D), (0x2010, 0x201F), (0x2032, 0x2037)];

const ZWJ: char = '\u{200D}';

/// 文字的 X 加權字數
pub fn weighted_len(text: &str) -> usize {
    text.split_inclusive(char::is_whitespace).map(token_weight).sum()
}

/// 一個以空白結尾（或結尾無空白）的片段：網址算 23（加上結尾空白），其餘逐字計
fn token_weight(token: &str) -> usize {
    let word = token.trim_end_matches(char::is_whitespace);
    if is_url(word) {
        return URL_WEIGHT + weigh_chars(&token[word.len()..]);
    }
    weigh_chars(token)
}

pub fn is_url(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    ["http://", "https://", "www."].iter().any(|p| lower.starts_with(p) && lower.len() > p.len())
}

fn weigh_chars(s: &str) -> usize {
    let mut total = 0;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if is_emoji(c) {
            total += EMOJI_WEIGHT;
            absorb_emoji_tail(&mut chars);
        } else {
            total += char_weight(c);
        }
    }
    total
}

/// 吃掉 emoji 後面的變體選擇符、膚色、ZWJ＋下一個 emoji（整組只算一次）
fn absorb_emoji_tail(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    while let Some(&n) = chars.peek() {
        if is_emoji_modifier(n) {
            chars.next();
        } else if n == ZWJ {
            chars.next();
            if chars.peek().is_some_and(|&e| is_emoji(e)) {
                chars.next();
            }
        } else {
            break;
        }
    }
}

fn char_weight(c: char) -> usize {
    let cp = c as u32;
    if LIGHT_RANGES.iter().any(|&(lo, hi)| (lo..=hi).contains(&cp)) {
        1
    } else {
        2
    }
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF   // 麻將、撲克、表情、符號與圖形、交通、補充符號（含國旗字母）
        | 0x2600..=0x27BF   // 雜項符號、裝飾符號（☀ ✋ ✨ 等）
        | 0x2B00..=0x2BFF   // 箭頭與星形（⭐ ⬆ 等）
        | 0x1FC00..=0x1FFFF)
}

fn is_emoji_modifier(c: char) -> bool {
    matches!(c as u32, 0xFE0E | 0xFE0F | 0x1F3FB..=0x1F3FF | 0x20E3 | 0xE0020..=0xE007F)
}
