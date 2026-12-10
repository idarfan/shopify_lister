//! 從（已 NFKC 正規化的）文字抽出數字、數量（數字＋英文單位）、型號，供譯文比對（translation-spec P2）。

use std::collections::BTreeSet;

/// 一段文字中的可比對記號；數字一律轉成標準十進位字串（去千分位、去多餘的零、套用万／萬／億）
#[derive(Debug, Default, PartialEq)]
pub(super) struct Tokens {
    pub numbers: BTreeSet<String>,
    /// 「標準數字＋小寫單位」，例：`860 g`、`860g` → `860g`
    pub quantities: BTreeSet<String>,
    /// 英數混合的型號，例：`CP518-GR`、`SO-50`
    pub models: BTreeSet<String>,
}

/// 不算單位的字母（「25.7 x 12.8」的 x 是乘號）
const NOT_UNITS: [&str; 2] = ["x", "X"];

pub(super) fn extract(text: &str) -> Tokens {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Tokens::default();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let (canon, end) = read_number(&chars, i);
        let (unit, after_unit) = read_unit(&chars, end);
        if let Some(unit) = unit {
            tokens.quantities.insert(format!("{}{}", canon, unit.to_lowercase()));
        }
        tokens.numbers.insert(canon);
        i = after_unit.max(end);
    }
    tokens.models = extract_models(text);
    tokens
}

/// 從 `start`（一定是數字）讀一個數，回傳（標準字串, 結束位置）
fn read_number(chars: &[char], start: usize) -> (String, usize) {
    let digits_from = |mut i: usize| {
        let s = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        (chars[s..i].iter().collect::<String>(), i)
    };
    let (mut int, mut i) = digits_from(start);
    // 千分位：逗號後面剛好三位數
    while chars.get(i) == Some(&',') {
        let (group, next) = digits_from(i + 1);
        if group.len() != 3 {
            break;
        }
        int.push_str(&group);
        i = next;
    }
    let mut frac = String::new();
    if chars.get(i) == Some(&'.') && chars.get(i + 1).is_some_and(char::is_ascii_digit) {
        let (f, next) = digits_from(i + 1);
        frac = f;
        i = next;
    }
    // 數字和万／萬／億之間可以有空白（P4 實測 Claude 會寫「1 萬日圓」）
    let mut unit_at = i;
    while chars.get(unit_at).is_some_and(|c| *c == ' ') {
        unit_at += 1;
    }
    let shift = match chars.get(unit_at) {
        Some('万' | '萬') => 4,
        Some('億' | '亿') => 8,
        _ => 0,
    };
    if shift > 0 {
        i = unit_at + 1;
    }
    (canonical(&int, &frac, shift), i)
}

/// 整數／小數部分＋乘以 10^shift → 標準字串（`084` → `84`、`3.60` → `3.6`、`1`＋萬 → `10000`）
fn canonical(int: &str, frac: &str, shift: usize) -> String {
    let mut frac: String = frac.to_owned();
    while frac.len() < shift {
        frac.push('0');
    }
    let (moved, rest) = frac.split_at(shift);
    let int = format!("{}{}", int, moved);
    let int = int.trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    let rest = rest.trim_end_matches('0');
    if rest.is_empty() {
        int.to_owned()
    } else {
        format!("{}.{}", int, rest)
    }
}

/// 數字後面（可隔一個半形空白）的英文字母或 % 當作單位
fn read_unit(chars: &[char], end: usize) -> (Option<String>, usize) {
    let start = if chars.get(end) == Some(&' ') { end + 1 } else { end };
    let mut i = start;
    while i < chars.len() && (chars[i].is_ascii_alphabetic() || chars[i] == '%') {
        i += 1;
    }
    let unit: String = chars[start..i].iter().collect();
    if unit.is_empty() || NOT_UNITS.contains(&unit.as_str()) {
        (None, end)
    } else {
        (Some(unit), i)
    }
}

fn is_model_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | '+')
}

/// 英數混合（至少一個字母、一個數字）的連續字串；「數字＋單位」（4L、160g）不算型號，由數量比對
fn extract_models(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !is_model_char(c))
        .map(|t| t.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|t| t.chars().any(|c| c.is_ascii_alphabetic()) && t.chars().any(|c| c.is_ascii_digit()))
        .filter(|t| !is_quantity_like(t))
        .map(str::to_owned)
        .collect()
}

fn is_quantity_like(token: &str) -> bool {
    let unit_start = token.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(token.len());
    let (num, unit) = token.split_at(unit_start);
    num.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',')
        && unit.chars().all(|c| c.is_ascii_alphabetic())
}
