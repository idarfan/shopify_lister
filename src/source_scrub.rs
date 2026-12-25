//! 送到 Shopify 的文字去掉進貨來源（上架欄位 P3；使用者 2026-12-25 決定 3：自動刪掉該字樣、本機文字不改）。
//!
//! 刪掉的東西：
//! 1. 這件商品自己的 ASIN（不分大小寫）；
//! 2. `B0` 開頭共 10 碼英數字、前後不是英數字的字串（別件的 ASIN）；
//! 3. 含 amazon／amzn 的網址；
//! 4. 字樣 amazon（不分大小寫）、アマゾン、亞馬遜、亚马逊。
//!
//! 刪完把多出來的空白、空括號收掉。

/// 要刪的來源字樣（英文不分大小寫）
const SOURCE_WORDS: [&str; 4] = ["amazon", "アマゾン", "亞馬遜", "亚马逊"];
/// 網址含這些字就整段刪
const SOURCE_URL_MARKS: [&str; 2] = ["amazon", "amzn"];
/// 刪完後留下的空括號
const EMPTY_BRACKETS: [&str; 6] = ["()", "（）", "[]", "【】", "「」", "<>"];
/// ASIN 長度
const ASIN_LEN: usize = 10;

/// 去掉來源後的文字，與刪了哪些東西（給填寫結果說明用；同一個只列一次）
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scrubbed {
    pub text: String,
    pub removed: Vec<String>,
}

fn note(removed: &mut Vec<String>, what: &str) {
    if !removed.iter().any(|r| r == what) {
        removed.push(what.to_owned());
    }
}

/// 去掉含 amazon／amzn 的網址（到空白、引號、角括號為止）
fn strip_source_urls(text: &str, removed: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find("http") {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '）' | ')' | '」'))
            .unwrap_or(tail.len());
        let url = &tail[..end];
        let lower = url.to_lowercase();
        if SOURCE_URL_MARKS.iter().any(|m| lower.contains(m)) {
            note(removed, "來源網址");
        } else {
            out.push_str(url);
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// 不分大小寫刪掉 needle（只處理 ASCII 大小寫，中日文照原樣比對）
fn strip_ci(text: &str, needle: &str) -> (String, bool) {
    if needle.is_empty() {
        return (text.to_owned(), false);
    }
    let lower = text.to_ascii_lowercase();
    let n = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut hit = false;
    for (pos, _) in lower.match_indices(&n) {
        out.push_str(&text[last..pos]);
        last = pos + n.len();
        hit = true;
    }
    out.push_str(&text[last..]);
    (out, hit)
}

/// 刪掉 `B0` 開頭共 10 碼、前後不是英數字的字串
fn strip_asin_like(text: &str, removed: &mut Vec<String>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let starts = i + ASIN_LEN <= chars.len()
            && chars[i].eq_ignore_ascii_case(&'b')
            && chars[i + 1] == '0'
            && chars[i..i + ASIN_LEN].iter().all(|c| c.is_ascii_alphanumeric())
            && (i == 0 || !chars[i - 1].is_ascii_alphanumeric())
            && chars.get(i + ASIN_LEN).is_none_or(|c| !c.is_ascii_alphanumeric());
        if starts {
            note(removed, "B0 開頭的商品編號");
            i += ASIN_LEN;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// 收掉刪除後留下的空括號與多餘空白（換行保留）
fn tidy(text: &str) -> String {
    let mut t = text.to_owned();
    for b in EMPTY_BRACKETS {
        t = t.replace(b, "");
    }
    t.split('\n')
        .map(|line| line.split([' ', '\t']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 去掉進貨來源；沒有要刪的就原樣回傳（不動空白）
pub fn scrub(text: &str, asin: Option<&str>) -> Scrubbed {
    let mut removed = Vec::new();
    let mut t = strip_source_urls(text, &mut removed);
    if let Some(a) = asin.map(str::trim).filter(|a| !a.is_empty()) {
        let (next, hit) = strip_ci(&t, a);
        if hit {
            note(&mut removed, &format!("商品編號 {}", a));
        }
        t = next;
    }
    t = strip_asin_like(&t, &mut removed);
    for w in SOURCE_WORDS {
        let (next, hit) = strip_ci(&t, w);
        if hit {
            note(&mut removed, &format!("「{}」字樣", w));
        }
        t = next;
    }
    if removed.is_empty() {
        return Scrubbed { text: text.to_owned(), removed };
    }
    Scrubbed { text: tidy(&t), removed }
}

/// 文字裡還有沒有來源（驗證用：scrub 後應為 false）
pub fn has_source(text: &str, asin: Option<&str>) -> bool {
    !scrub(text, asin).removed.is_empty()
}

#[cfg(test)]
#[path = "source_scrub_tests.rs"]
mod tests;
