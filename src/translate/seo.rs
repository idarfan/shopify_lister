//! SEO 翻譯產出驗證（SEO 規格設計第 1 節）：不合格整段標 failed、走 SEO-1 備援，不假裝成功。

use super::schema::TextOutput;
use super::validate::{check_kana_pub, check_simplified_pub, normalize, Finding, Rule};

/// 進貨來源禁字（比照團購文 xpost forbidden_words 預設）
const SOURCE_WORDS: [&str; 12] = [
    "Amazon", "アマゾン", "亞馬遜", "亞瑪遜", "樂天", "楽天", "Rakuten", "BicCamera",
    "ビックカメラ", "Yahoo", "メルカリ", "Mercari",
];

fn chars(s: &str) -> usize {
    s.trim().chars().count()
}

fn check_common(field: &str, value: &str, errors: &mut Vec<Finding>) {
    let v = normalize(value);
    if let Some(f) = check_kana_pub(&v) {
        errors.push(Finding::new(Rule::Kana, format!("{}：{}", field, f.message)));
    }
    if let Some(f) = check_simplified_pub(&v) {
        errors.push(Finding::new(Rule::Simplified, format!("{}：{}", field, f.message)));
    }
    for w in SOURCE_WORDS {
        if v.to_lowercase().contains(&w.to_lowercase()) {
            errors.push(Finding::new(Rule::Schema, format!("{}含進貨來源字樣「{}」", field, w)));
        }
    }
}

/// 驗證五個 SEO 欄位；回傳 errors（空＝合格，可存 product_seo）
pub fn validate_seo(output: &TextOutput) -> Vec<Finding> {
    let mut errors = Vec::new();

    for (field, value) in [("title_zh", &output.title_zh), ("seo_title", &output.seo_title)] {
        check_common(field, value, &mut errors);
        let n = chars(value);
        if n == 0 || n > 60 {
            errors.push(Finding::new(Rule::Schema, format!("{} 長度 {} 字，須 1～60 字", field, n)));
        }
    }
    if !output.title_zh.trim().is_empty() && output.title_zh.trim() == output.seo_title.trim() {
        errors.push(Finding::new(Rule::Schema, "title_zh 與 seo_title 不可整句相同".to_owned()));
    }

    check_common("seo_description", &output.seo_description, &mut errors);
    let n = chars(&output.seo_description);
    if !(70..=160).contains(&n) {
        errors.push(Finding::new(Rule::Schema, format!("seo_description 長度 {} 字，須 70～160 字", n)));
    }
    let desc = output.seo_description.trim();
    if desc.starts_with("- ") || desc.starts_with('*') || desc.contains('\n') {
        errors.push(Finding::new(Rule::Schema, "seo_description 須為完整句子，不可條列或多行".to_owned()));
    }
    for w in ["運費", "售價", "價格", "NT$", "TWD", "日圓", "円"] {
        if desc.contains(w) {
            errors.push(Finding::new(Rule::Schema, format!("seo_description 不可含價格/運費字樣「{}」", w)));
        }
    }

    let kw = output.handle_keywords.trim();
    let words: Vec<&str> = kw.split('-').filter(|w| !w.is_empty()).collect();
    if kw.is_empty()
        || !kw.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        || kw.starts_with('-')
        || kw.ends_with('-')
        || kw.contains("--")
        || !(3..=6).contains(&words.len())
    {
        errors.push(Finding::new(
            Rule::Schema,
            format!("handle_keywords「{}」不合格：須 3～6 個小寫英文字以 - 連接，只准 a-z0-9-", kw),
        ));
    }

    if !(5..=8).contains(&output.tags.len()) {
        errors.push(Finding::new(Rule::Schema, format!("tags {} 個，須 5～8 個", output.tags.len())));
    }
    let mut seen = std::collections::BTreeSet::new();
    for tag in &output.tags {
        check_common("tags", tag, &mut errors);
        let n = chars(tag);
        if n == 0 || n > 20 {
            errors.push(Finding::new(Rule::Schema, format!("標籤「{}」長度 {} 字，須 1～20 字", tag, n)));
        }
        if tag.contains(',') || tag.contains('，') {
            errors.push(Finding::new(Rule::Schema, format!("標籤「{}」不可含逗號", tag)));
        }
        if !seen.insert(tag.trim().to_owned()) {
            errors.push(Finding::new(Rule::Schema, format!("標籤「{}」重複", tag)));
        }
    }
    errors
}

#[cfg(test)]
#[path = "seo_tests.rs"]
mod tests;
