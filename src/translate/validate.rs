//! 翻譯共用驗證（translation-spec P2）：文字（P4）與圖片文字（P5）共用。
//! 輸入原文與譯文，輸出 errors／warnings。D6：本版沒有對照表，對照表規則不實作。

use super::numbers::{extract, Tokens};
use serde::Serialize;
use std::collections::{BTreeSet, HashSet};
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    Number,
    Quantity,
    Model,
    Kana,
    Simplified,
    Headings,
    Schema,
    /// P5：圖片檔不存在、單張圖片呼叫失敗（warning）
    Image,
    /// P7 裁示 1：自動重翻時保留使用者的修改（warning；使用者再改或還原時清掉）
    Edited,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub rule: Rule,
    pub message: String,
}

impl Finding {
    pub fn new(rule: Rule, message: String) -> Self {
        Self { rule, message }
    }
}

/// 有 error 的譯文不能送出（P6）；warning 只提示
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Report {
    pub errors: Vec<Finding>,
    pub warnings: Vec<Finding>,
}

impl Report {
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }
}

/// 簡體專用字清單（tools/gen_simplified_only_chars.py 由 OpenCC 資料檔產生）
const SIMPLIFIED_ONLY: &str = include_str!("simplified_only_chars.txt");

fn simplified_only() -> &'static HashSet<char> {
    static SET: OnceLock<HashSet<char>> = OnceLock::new();
    SET.get_or_init(|| {
        SIMPLIFIED_ONLY
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.chars().next())
            .collect()
    })
}

/// NFKC 正規化（全形英數轉半形、半形片假名轉全形）
pub fn normalize(text: &str) -> String {
    text.nfkc().collect()
}

/// 原文與譯文比對；兩者都先 NFKC 正規化
pub fn validate_text(source: &str, translation: &str) -> Report {
    let source = normalize(source);
    let translation = normalize(translation);
    let errors = check_tokens(&extract(&source), &extract(&translation), &translation)
        .into_iter()
        .chain(check_kana_pub(&translation))
        .chain(check_simplified_pub(&translation))
        .chain(check_headings(&source, &translation))
        .collect();
    Report { errors, warnings: Vec::new() }
}

fn missing_message(what: &str, missing: &BTreeSet<&String>) -> String {
    let list: Vec<&str> = missing.iter().map(|s| s.as_str()).collect();
    format!("譯文缺少原文的{}：{}", what, list.join("、"))
}

/// 原文的每個數字、數量（數字＋單位）、型號都要出現在譯文
fn check_tokens(src: &Tokens, tr: &Tokens, translation: &str) -> Vec<Finding> {
    let mut found = Vec::new();
    let numbers: BTreeSet<&String> = src.numbers.difference(&tr.numbers).collect();
    if !numbers.is_empty() {
        found.push(Finding::new(Rule::Number, missing_message("數字", &numbers)));
    }
    let quantities: BTreeSet<&String> = src.quantities.difference(&tr.quantities).collect();
    if !quantities.is_empty() {
        found.push(Finding::new(Rule::Quantity, missing_message("數量或單位", &quantities)));
    }
    let models: BTreeSet<&String> = src.models.iter().filter(|m| !translation.contains(m.as_str())).collect();
    if !models.is_empty() {
        found.push(Finding::new(Rule::Model, missing_message("型號", &models)));
    }
    found
}

/// 平假名、片假名（含長音符）；中點「・」中文也用，不算
fn is_kana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{3096}' | '\u{309D}'..='\u{309F}' | '\u{30A1}'..='\u{30FA}' | '\u{30FC}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}')
}

/// 列出含假名的片段（以空白、標點切開），最多 5 個
fn kana_snippets(text: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    text.split(|c: char| c.is_whitespace() || "，。、,.:：；;（）()「」【】[]".contains(c))
        .filter(|w| w.chars().any(is_kana))
        .filter(|w| seen.insert(w.to_string()))
        .take(5)
        .map(str::to_owned)
        .collect()
}

pub(crate) fn check_kana_pub(translation: &str) -> Option<Finding> {
    let snippets = kana_snippets(translation);
    (!snippets.is_empty()).then(|| Finding::new(Rule::Kana, format!("譯文殘留日文假名：{}", snippets.join("、"))))
}

pub(crate) fn check_simplified_pub(translation: &str) -> Option<Finding> {
    let set = simplified_only();
    let chars: BTreeSet<char> = translation.chars().filter(|c| set.contains(c)).collect();
    (!chars.is_empty()).then(|| {
        let list: String = chars.into_iter().collect();
        Finding::new(Rule::Simplified, format!("譯文有簡體字：{}", list))
    })
}

/// Markdown 標題層級序列，例：`## 商品特色` → 2
fn heading_levels(text: &str) -> Vec<usize> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let level = line.chars().take_while(|c| *c == '#').count();
            let rest = &line[level..];
            ((1..=6).contains(&level) && (rest.is_empty() || rest.starts_with(' '))).then_some(level)
        })
        .collect()
}

fn check_headings(source: &str, translation: &str) -> Option<Finding> {
    let (src, tr) = (heading_levels(source), heading_levels(translation));
    (src != tr).then(|| {
        Finding::new(Rule::Headings, format!("Markdown 標題層級或數量不同：原文 {:?}，譯文 {:?}", src, tr))
    })
}

#[cfg(test)]
#[path = "validate_tests.rs"]
mod tests;
