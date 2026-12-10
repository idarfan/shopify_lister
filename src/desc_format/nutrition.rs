//! 營養成分一行一長串 → 每項一行（2026-12-06 使用者裁示 B：小標＋清單，名稱與數值間加「：」）。
//!
//! 例：「番茄湯 營養成分標示（1 袋/160g 含量）熱量 67kcal 蛋白質 2.3g … 鉀 330mg ●數值為…」
//! → 標題「番茄湯 營養成分標示（1 袋/160g 含量）」、項目「熱量：67kcal」…、結尾「●數值為…」。
//! 認法：以空白分隔的「名稱 數字＋單位」連續出現至少 `MIN_PAIRS` 組；除了「：」不增刪字。

/// 至少幾組「名稱 數值」才當成營養成分
const MIN_PAIRS: usize = 3;
/// 數值單位（長的在前，避免 mg 被當成 g）
const UNITS: [&str; 7] = ["kcal", "kJ", "mcg", "μg", "µg", "mg", "g"];
/// 第一個名稱可能黏在右括號後面（「含量）熱量」）
const CLOSERS: [char; 2] = ['）', ')'];

pub(super) struct Nutrition<'a> {
    pub head: &'a str,
    pub pairs: Vec<(&'a str, &'a str)>,
    pub tail: &'a str,
}

/// 認不出營養成分就回 None
pub(super) fn split(text: &str) -> Option<Nutrition<'_>> {
    let tokens = tokens(text);
    (0..tokens.len().saturating_sub(1)).find_map(|start| run_from(text, &tokens, start))
}

/// 從第 start 個字詞開始，連續的「名稱 數值」夠多就成立
fn run_from<'a>(text: &'a str, tokens: &[(usize, &'a str)], start: usize) -> Option<Nutrition<'a>> {
    let (first_at, first_tok) = tokens[start];
    let label_off = first_tok.rfind(CLOSERS).map_or(0, |i| i + first_tok[i..].chars().next().map_or(0, char::len_utf8));
    let first_label = &first_tok[label_off..];
    if !is_label(first_label) || !tokens.get(start + 1).is_some_and(|(_, t)| is_value(t)) {
        return None;
    }
    let mut pairs = vec![(first_label, tokens[start + 1].1)];
    let mut next = start + 2;
    while let (Some((_, label)), Some((_, value))) = (tokens.get(next), tokens.get(next + 1)) {
        if !is_label(label) || !is_value(value) {
            break;
        }
        pairs.push((label, value));
        next += 2;
    }
    if pairs.len() < MIN_PAIRS {
        return None;
    }
    let (last_at, last_tok) = tokens[next - 1];
    Some(Nutrition {
        head: text[..first_at + label_off].trim(),
        pairs,
        tail: text[last_at + last_tok.len()..].trim(),
    })
}

/// 以空白分隔的字詞與其位置
fn tokens(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in text.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(s)) => {
                out.push((s, &text[s..i]));
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, &text[s..]));
    }
    out
}

fn is_label(token: &str) -> bool {
    !token.is_empty() && !is_value(token) && !token.contains(['：', ':', '*']) && !token.chars().next().is_some_and(is_digit)
}

/// 「67kcal」「2.3g」「０.９g」
fn is_value(token: &str) -> bool {
    UNITS.iter().any(|unit| {
        token.strip_suffix(unit).is_some_and(|num| {
            let mut parts = num.split(['.', '．']);
            let int_ok = parts.next().is_some_and(|p| !p.is_empty() && p.chars().all(is_digit));
            let frac_ok = parts.next().is_none_or(|p| !p.is_empty() && p.chars().all(is_digit));
            int_ok && frac_ok && parts.next().is_none()
        })
    })
}

fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || ('０'..='９').contains(&c)
}
