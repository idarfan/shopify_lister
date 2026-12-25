//! SEO 翻譯產出驗證（SEO 規格設計第 1 節）。T2：五項各自判斷，不合格的那一項清空走 SEO-1 備援、其他照用，不假裝成功。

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

/// 網址關鍵字最多幾個字（T2 裁示 2：超過只留前 6 個）
pub const HANDLE_MAX_WORDS: usize = 6;

fn title_errors(field: &str, value: &str) -> Vec<Finding> {
    let mut errors = Vec::new();
    check_common(field, value, &mut errors);
    let n = chars(value);
    if n == 0 || n > 60 {
        errors.push(Finding::new(Rule::Schema, format!("{} 長度 {} 字，須 1～60 字", field, n)));
    }
    errors
}

fn seo_title_errors(output: &TextOutput) -> Vec<Finding> {
    let mut errors = title_errors("seo_title", &output.seo_title);
    if !output.title_zh.trim().is_empty() && output.title_zh.trim() == output.seo_title.trim() {
        errors.push(Finding::new(Rule::Schema, "title_zh 與 seo_title 不可整句相同".to_owned()));
    }
    errors
}

fn description_errors(value: &str) -> Vec<Finding> {
    let mut errors = Vec::new();
    check_common("seo_description", value, &mut errors);
    let n = chars(value);
    if !(70..=160).contains(&n) {
        errors.push(Finding::new(Rule::Schema, format!("seo_description 長度 {} 字，須 70～160 字", n)));
    }
    let desc = value.trim();
    if desc.starts_with("- ") || desc.starts_with('*') || desc.contains('\n') {
        errors.push(Finding::new(Rule::Schema, "seo_description 須為完整句子，不可條列或多行".to_owned()));
    }
    for w in ["運費", "售價", "價格", "NT$", "TWD", "日圓", "円"] {
        if desc.contains(w) {
            errors.push(Finding::new(Rule::Schema, format!("seo_description 不可含價格/運費字樣「{}」", w)));
        }
    }
    errors
}

/// 網址關鍵字：合格（超過 6 個字時已截成前 6 個）回 Ok，否則回不合格原因
fn handle_keywords_check(value: &str) -> Result<String, Finding> {
    let kw = value.trim();
    let words: Vec<&str> = kw.split('-').filter(|w| !w.is_empty()).collect();
    let bad = kw.is_empty()
        || !kw.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        || kw.starts_with('-')
        || kw.ends_with('-')
        || kw.contains("--")
        || words.len() < 3;
    if bad {
        return Err(Finding::new(
            Rule::Schema,
            format!("handle_keywords「{}」不合格：須 3～6 個小寫英文字以 - 連接，只准 a-z0-9-", kw),
        ));
    }
    Ok(words.iter().take(HANDLE_MAX_WORDS).copied().collect::<Vec<_>>().join("-"))
}

fn tags_errors(tags: &[String]) -> Vec<Finding> {
    let mut errors = Vec::new();
    if !(5..=8).contains(&tags.len()) {
        errors.push(Finding::new(Rule::Schema, format!("tags {} 個，須 5～8 個", tags.len())));
    }
    let mut seen = std::collections::BTreeSet::new();
    for tag in tags {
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

/// 逐項檢查的結果（T2 裁示 1）：不合格的那一項清空走備援，其他照用
#[derive(Debug, Clone, PartialEq)]
pub struct SeoCheck {
    pub title_zh: String,
    pub seo_title: String,
    pub seo_description: String,
    pub handle_keywords: String,
    pub tags: Vec<String>,
    /// 被丟掉的項目與原因
    pub dropped: Vec<String>,
    /// 自動修正的說明（網址關鍵字截成前 6 個字）
    pub notes: Vec<String>,
}

impl SeoCheck {
    /// 五項都被丟掉
    pub fn all_dropped(&self) -> bool {
        self.title_zh.is_empty()
            && self.seo_title.is_empty()
            && self.seo_description.is_empty()
            && self.handle_keywords.is_empty()
            && self.tags.is_empty()
    }
}

fn keep(label: &str, value: &str, errors: Vec<Finding>, dropped: &mut Vec<String>) -> String {
    if errors.is_empty() {
        return value.trim().to_owned();
    }
    let why = errors.iter().map(|f| f.message.as_str()).collect::<Vec<_>>().join("、");
    dropped.push(format!("{}（{}）", label, why));
    String::new()
}

/// 逐項檢查五個 SEO 欄位
pub fn check_seo(output: &TextOutput) -> SeoCheck {
    let mut dropped = Vec::new();
    let mut notes = Vec::new();
    let title_zh = keep("中文標題", &output.title_zh, title_errors("title_zh", &output.title_zh), &mut dropped);
    let seo_title = keep("SEO 標題", &output.seo_title, seo_title_errors(output), &mut dropped);
    let seo_description =
        keep("SEO 描述", &output.seo_description, description_errors(&output.seo_description), &mut dropped);
    let handle_keywords = match handle_keywords_check(&output.handle_keywords) {
        Ok(kw) => {
            let raw = output.handle_keywords.trim();
            if kw != raw {
                notes.push(format!("網址關鍵字「{}」超過 {} 個字，只留前 {} 個：「{}」", raw, HANDLE_MAX_WORDS, HANDLE_MAX_WORDS, kw));
            }
            kw
        }
        Err(f) => {
            dropped.push(format!("網址關鍵字（{}）", f.message));
            String::new()
        }
    };
    let tag_errs = tags_errors(&output.tags);
    let tags = if tag_errs.is_empty() {
        output.tags.iter().map(|t| t.trim().to_owned()).collect()
    } else {
        keep("標籤", "", tag_errs, &mut dropped);
        Vec::new()
    };
    SeoCheck { title_zh, seo_title, seo_description, handle_keywords, tags, dropped, notes }
}

/// 驗證五個 SEO 欄位；回傳 errors（空＝五項全部合格；超過 6 個字的網址關鍵字截短後算合格）
pub fn validate_seo(output: &TextOutput) -> Vec<Finding> {
    let mut errors = title_errors("title_zh", &output.title_zh);
    errors.extend(seo_title_errors(output));
    errors.extend(description_errors(&output.seo_description));
    if let Err(f) = handle_keywords_check(&output.handle_keywords) {
        errors.push(f);
    }
    errors.extend(tags_errors(&output.tags));
    errors
}

#[cfg(test)]
#[path = "seo_tests.rs"]
mod tests;
