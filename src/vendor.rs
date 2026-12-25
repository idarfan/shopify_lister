//! 廠商（vendor）取值（上架欄位修正規格 P1、P1 決定 1）。
//! 標籤靠翻譯前的原文辨識（ブランド／メーカー），名稱用漢字或英文、不用假名：
//! 1 品牌有漢字 → 漢字；2 品牌有英文 → 英文；3 兩者都有 → 漢字；
//! 4 品牌只有假名、製造商有漢字 → 製造商漢字（去公司字樣）；
//! 5 品牌只有假名、製造商也沒漢字 → 對照表或譯文的英文名（譯文是中文不採用）；6 都沒有 → 留空（填網頁前擋下）。
//! 漢字假名混合的名稱「需要確認」：預填原文，使用者確認才放行（檢查在 `check`）。

pub mod after_save;
pub mod check;
pub mod script;

use script::{classify, compare_key, Script};
use std::collections::BTreeMap;

const RAW_BRAND_LABELS: [&str; 2] = ["ブランド", "ブランド名"];
const RAW_MAKER_LABELS: [&str; 2] = ["メーカー", "メーカー名"];
const ZH_BRAND_LABELS: [&str; 1] = ["品牌"];
const ZH_MAKER_LABELS: [&str; 1] = ["製造商"];
/// 型號標籤（決定 2：型番／型號／モデル，含同義標籤）
const MODEL_LABELS: [&str; 8] = ["型番", "品番・型番", "メーカー型番", "モデル", "モデル名", "型號", "品號・型號", "製造商型號"];

/// 正規化時要拿掉的開頭標籤（值本身被貼成「品牌：XXX」的情況）
const LEADING_LABELS: [&str; 8] = ["ブランド名", "ブランド", "メーカー名", "メーカー", "品牌", "製造商", "Brand", "Manufacturer"];
/// 規則 4：去掉的公司字樣
const COMPANY_WORDS: [&str; 9] = ["株式会社", "有限会社", "合同会社", "(株)", "（株）", "㈱", "(有)", "（有）", "㈲"];

/// 套用了哪一條規則（P1 決定 1 的編號；需要確認另外標）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    BrandKanji,
    BrandLatin,
    BrandKanjiOverLatin,
    MakerKanji,
    EnglishName,
    Blank,
    NeedsConfirm,
}

impl Rule {
    pub fn label(self) -> &'static str {
        match self {
            Rule::BrandKanji => "1 品牌漢字",
            Rule::BrandLatin => "2 品牌英文",
            Rule::BrandKanjiOverLatin => "3 漢字和英文都有→漢字",
            Rule::MakerKanji => "4 品牌只有假名→製造商漢字",
            Rule::EnglishName => "5 對照表或譯文的英文名",
            Rule::Blank => "6 留空（請填漢字或英文品牌名）",
            Rule::NeedsConfirm => "需要確認（漢字假名混合）",
        }
    }
}

/// 從描述抓到的原料（原文與譯文分開；名稱只做去標籤、去前後空白）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VendorInputs {
    pub raw_brand: Option<String>,
    pub raw_maker: Option<String>,
    pub zh_brand: Option<String>,
    pub zh_maker: Option<String>,
    pub models: Vec<String>,
}

/// 審閱畫面的一個選項
#[derive(Debug, Clone, PartialEq)]
pub struct VendorChoice {
    pub label: &'static str,
    pub value: String,
}

/// 預填的廠商與依據
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub value: String,
    pub rule: Rule,
    /// 品牌與製造商（或品牌英文名）不同時的選項；少於 2 個就是空的
    pub choices: Vec<VendorChoice>,
}

/// 去前後空白與開頭標籤（「品牌：」「ブランド:」）；不動括號
pub fn strip_label(raw: &str) -> String {
    let v = raw.trim().trim_start_matches("**").trim();
    for label in LEADING_LABELS {
        if let Some(rest) = v.strip_prefix(label) {
            if let Some(after) = rest.trim_start_matches("**").trim_start().strip_prefix(['：', ':']) {
                return after.trim().to_owned();
            }
        }
    }
    v.to_owned()
}

fn strip_company(name: &str) -> String {
    COMPANY_WORDS.iter().fold(name.to_owned(), |acc, w| acc.replace(w, "")).trim().to_owned()
}

/// 括號內外拆成幾段：`三菱電機(MITSUBISHI ELECTRIC)` → [三菱電機, MITSUBISHI ELECTRIC]
fn segments(name: &str) -> Vec<String> {
    name.split(['(', ')', '（', '）'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// 一個原文名稱能用的部分
#[derive(Debug, Clone, PartialEq)]
enum Pick {
    Kanji { name: String, also_latin: bool },
    Latin(String),
    Mixed(String),
    KanaOnly(String),
    Nothing,
}

fn pick(raw: &str) -> Pick {
    let segs = segments(&strip_company(&strip_label(raw)));
    let find = |want: Script| segs.iter().find(|s| classify(s) == want).cloned();
    if let Some(name) = find(Script::Kanji) {
        return Pick::Kanji { name, also_latin: find(Script::Latin).is_some() };
    }
    if let Some(name) = find(Script::Latin) {
        return Pick::Latin(name);
    }
    if let Some(name) = find(Script::Mixed) {
        return Pick::Mixed(name);
    }
    find(Script::Kana).map(Pick::KanaOnly).unwrap_or(Pick::Nothing)
}

impl Pick {
    /// 審閱畫面可以列出的值（假名與空的不列）
    fn offerable(&self) -> Option<&str> {
        match self {
            Pick::Kanji { name, .. } | Pick::Latin(name) | Pick::Mixed(name) => Some(name),
            Pick::KanaOnly(_) | Pick::Nothing => None,
        }
    }
}

/// 描述 Markdown 裡所有 `- **<標籤>**：值`（也接受半形冒號），依出現順序
fn labeled_values<'a>(text: &'a str, labels: &'a [&'a str]) -> impl Iterator<Item = String> + 'a {
    text.lines().filter_map(move |line| {
        let t = line.trim().strip_prefix("- ")?;
        labels.iter().find_map(|label| {
            let rest = t.strip_prefix(&format!("**{}**", label))?;
            let value = rest.trim_start().strip_prefix(['：', ':'])?;
            Some(strip_label(value)).filter(|v| !v.is_empty())
        })
    })
}

/// 讀原料：原文標籤依序看每份原始資料，再看目前描述；譯文標籤只看目前描述
pub fn inputs(raw_sources: &[String], current: &str) -> VendorInputs {
    let texts: Vec<&str> = raw_sources.iter().map(String::as_str).chain(std::iter::once(current)).collect();
    let first_raw = |labels: &[&str]| texts.iter().find_map(|t| labeled_values(t, labels).next());
    let mut models: Vec<String> = Vec::new();
    for v in texts.iter().flat_map(|t| labeled_values(t, &MODEL_LABELS)) {
        if !models.iter().any(|m| compare_key(m) == compare_key(&v)) {
            models.push(v);
        }
    }
    VendorInputs {
        raw_brand: first_raw(&RAW_BRAND_LABELS),
        raw_maker: first_raw(&RAW_MAKER_LABELS),
        zh_brand: labeled_values(current, &ZH_BRAND_LABELS).next(),
        zh_maker: labeled_values(current, &ZH_MAKER_LABELS).next(),
        models,
    }
}

/// 對照表的鍵：假名名稱正規化
pub fn alias_key(kana: &str) -> String {
    compare_key(kana)
}

/// 規則 5：對照表優先，再看譯文（只收英文；中文可能是翻譯自創的，不採用）
fn english_name(kana: Option<&str>, zh: Option<&str>, aliases: &BTreeMap<String, String>) -> Option<String> {
    kana.and_then(|k| aliases.get(&alias_key(k)).cloned())
        .or_else(|| match zh.map(pick) {
            Some(Pick::Latin(name)) => Some(name),
            _ => None,
        })
}

/// 預填的廠商（P1 決定 1）。沒有原文品牌時，製造商當作品牌看。
pub fn decide(inp: &VendorInputs, aliases: &BTreeMap<String, String>) -> Decision {
    let (primary, second, zh) = match &inp.raw_brand {
        Some(b) => (Some(pick(b)), inp.raw_maker.as_deref().map(pick), inp.zh_brand.as_deref()),
        None => (inp.raw_maker.as_deref().map(pick), None, inp.zh_brand.as_deref().or(inp.zh_maker.as_deref())),
    };
    let kana = match &primary {
        Some(Pick::KanaOnly(k)) => Some(k.as_str()),
        _ => None,
    };
    let english = english_name(kana, zh, aliases);
    let (value, rule) = match &primary {
        Some(Pick::Kanji { name, also_latin }) => {
            (name.clone(), if *also_latin { Rule::BrandKanjiOverLatin } else { Rule::BrandKanji })
        }
        Some(Pick::Latin(name)) => (name.clone(), Rule::BrandLatin),
        Some(Pick::Mixed(name)) => (name.clone(), Rule::NeedsConfirm),
        _ => match (&second, &english) {
            (Some(Pick::Kanji { name, .. }), _) => (name.clone(), Rule::MakerKanji),
            (_, Some(en)) => (en.clone(), Rule::EnglishName),
            _ => (String::new(), Rule::Blank),
        },
    };
    let mut choices: Vec<VendorChoice> = Vec::new();
    let mut offer = |label: &'static str, v: Option<&str>| {
        if let Some(v) = v.filter(|v| !v.is_empty()) {
            if !choices.iter().any(|c| compare_key(&c.value) == compare_key(v)) {
                choices.push(VendorChoice { label, value: v.to_owned() });
            }
        }
    };
    offer("品牌", primary.as_ref().and_then(Pick::offerable));
    offer("品牌（英文）", if kana.is_some() { english.as_deref() } else { None });
    offer("製造商", second.as_ref().and_then(Pick::offerable));
    if choices.len() < 2 {
        choices.clear();
    }
    Decision { value, rule, choices }
}

/// 原文品牌只有假名時回傳該假名（規則 5 的對照表鍵來源）；其他情況 None
pub fn kana_brand(inp: &VendorInputs) -> Option<String> {
    match inp.raw_brand.as_deref().map(pick) {
        Some(Pick::KanaOnly(k)) => Some(k),
        _ => None,
    }
}

/// 61 欄 #04 的預設值（相容舊呼叫端）：抓原料後依決定 1 取值
pub fn default_vendor(raw_sources: &[String], current: &str, aliases: &BTreeMap<String, String>) -> String {
    decide(&inputs(raw_sources, current), aliases).value
}

#[cfg(test)]
#[path = "vendor_tests.rs"]
mod tests;
