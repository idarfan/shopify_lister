//! 商品說明排版：把擠成一行的說明整理成易讀的 Markdown（2026-12-06 使用者裁示）。
//!
//! Amazon「商品の説明」常是一整行，用「■」當小標、「・」當項目、「※」當註記。規則：
//! - 「■◆▼★」開頭 → `### 小標`（小標取到第一個空白為止，後面的字成為內文）
//! - 行首或空白後的「・」→ 清單項目；「名稱: 內容」的名稱加粗
//! - 行首或空白後的「※」→ 獨立一段
//! - 出現句號「。」就斷行：段落每句一行；清單項目的後續句子以兩格縮排接在同一項
//! - 營養成分一長串（「熱量 67kcal 蛋白質 2.3g …」）→ 粗體標題＋每項一行「熱量：67kcal」（見 `nutrition`）
//!
//! 只加換行、Markdown 記號與營養成分的「：」，不增刪其他文字；已整理過的文字再跑一次結果不變。

mod nutrition;

/// 小標記號
const HEADING_MARKS: [char; 4] = ['■', '◆', '▼', '★'];
/// 小標最長字數；超過視為內文
const MAX_HEADING_CHARS: usize = 40;
/// 「名稱: 內容」的名稱最長字數；超過不加粗
const MAX_LABEL_CHARS: usize = 30;
/// 清單項目後續句子的縮排（`models::markdown_to_shopify_html` 接成同一項）
pub const CONTINUATION: &str = "  ";

/// 整理一段說明（可含多行）成 Markdown
pub fn structure(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if raw.starts_with(CONTINUATION) && is_item(out.last()) {
            out.extend(sentences(line).into_iter().map(|s| format!("{}{}", CONTINUATION, s)));
        } else if line.starts_with('#') || line == "---" {
            push_heading(&mut out, line.to_owned());
        } else if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            push_item(&mut out, item.trim(), false);
        } else {
            for segment in segments(line) {
                push_segment(&mut out, &segment);
            }
        }
    }
    out.join("\n").trim().to_owned()
}

fn is_item(line: Option<&String>) -> bool {
    line.is_some_and(|l| l.starts_with("- ") || l.starts_with(CONTINUATION))
}

/// 一行切成以記號開頭的片段（記號留在片段開頭）
fn segments(line: &str) -> Vec<String> {
    let mut parts: Vec<String> = vec![String::new()];
    let mut prev: Option<char> = None;
    for c in line.chars() {
        let after_space = prev.is_none_or(char::is_whitespace);
        let starts = HEADING_MARKS.contains(&c) || ((c == '・' || c == '※') && after_space);
        if starts && !parts.last().is_some_and(|p| p.trim().is_empty()) {
            parts.push(String::new());
        }
        if let Some(last) = parts.last_mut() {
            last.push(c);
        }
        prev = Some(c);
    }
    parts.into_iter().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect()
}

fn push_segment(out: &mut Vec<String>, segment: &str) {
    let mut chars = segment.chars();
    match chars.next() {
        Some(c) if HEADING_MARKS.contains(&c) => {
            let rest = chars.as_str().trim();
            let (title, body) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            if title.is_empty() || title.chars().count() > MAX_HEADING_CHARS {
                push_paragraph(out, segment);
            } else {
                push_heading(out, format!("### {}", title));
                push_paragraph(out, body.trim());
            }
        }
        Some('・') => push_item(out, chars.as_str().trim(), true),
        _ => push_paragraph(out, segment),
    }
}

fn push_heading(out: &mut Vec<String>, line: String) {
    if !out.is_empty() {
        out.push(String::new());
    }
    out.push(line);
}

fn push_paragraph(out: &mut Vec<String>, text: &str) {
    if let Some(n) = nutrition::split(text) {
        return push_nutrition(out, &n);
    }
    let bold_title = text.len() > 4 && text.starts_with("**") && text.ends_with("**");
    if out.last().is_some_and(|l| is_item(Some(l)) || (bold_title && !l.is_empty())) {
        out.push(String::new());
    }
    out.extend(sentences(text));
}

fn push_item(out: &mut Vec<String>, text: &str, bold_label: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(n) = nutrition::split(text) {
        return push_nutrition(out, &n);
    }
    let mut lines = sentences(text).into_iter();
    let first = lines.next().unwrap_or_default();
    let first = if bold_label { bold_label_of(&first) } else { first };
    if !out.is_empty() && !is_item(out.last()) && !out.last().is_some_and(String::is_empty) {
        out.push(String::new());
    }
    out.push(format!("- {}", first));
    out.extend(lines.map(|s| format!("{}{}", CONTINUATION, s)));
}

/// 營養成分：標題加粗成一段、每項一行、結尾註記另成一段
fn push_nutrition(out: &mut Vec<String>, n: &nutrition::Nutrition) {
    if !n.head.is_empty() {
        push_paragraph(out, &format!("**{}**", n.head));
    }
    for (label, value) in &n.pairs {
        push_item(out, &format!("{}：{}", label, value), false);
    }
    push_paragraph(out, n.tail);
}

/// 「番茄湯: 在洋蔥…」→「**番茄湯**: 在洋蔥…」（冒號照原文）
fn bold_label_of(text: &str) -> String {
    let at = [": ", "："].iter().filter_map(|sep| text.find(sep).map(|i| (i, *sep))).min();
    match at {
        Some((i, sep)) if i > 0 && text[..i].chars().count() <= MAX_LABEL_CHARS && !text[..i].contains("**") => {
            format!("**{}**{}{}", &text[..i], sep, &text[i + sep.len()..])
        }
        _ => text.to_owned(),
    }
}

/// 在「。」之後斷句（後面緊跟的右括號、引號留在同一句）
pub fn sentences(text: &str) -> Vec<String> {
    const CLOSERS: [char; 7] = ['」', '』', '）', ')', '】', '"', '”'];
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut ended = false;
    for c in text.chars() {
        if ended && !CLOSERS.contains(&c) {
            out.push(std::mem::take(&mut current));
            ended = false;
        }
        current.push(c);
        if c == '。' {
            ended = true;
        }
    }
    out.push(current);
    out.into_iter().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect()
}

#[cfg(test)]
#[path = "desc_format_tests.rs"]
mod tests;
