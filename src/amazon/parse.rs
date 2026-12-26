//! Amazon 商品頁原始資料 → `ScrapedProduct`（SPEC-amazon-scraper.md）。
//! 頁面端 `extract.js` 只回傳原始資料；挑圖、規格排除與去重、說明組合、重量解析都在這裡，方便單元測試。

use crate::models::{ProductIds, ScrapedProduct};
use serde::Deserialize;
use std::collections::HashSet;

/// `extract.js` 回傳的原始資料
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct RawPage {
    pub title: String,
    pub price_text: String,
    /// ImageBlockATF `colorImages.initial` 的 hiRes／large（目前選定款式的圖庫）
    pub gallery: Vec<String>,
    /// 主圖區的圖（圖庫找不到時的退路）
    pub main_image: Vec<String>,
    /// A+「メーカーによる説明」區的圖（data-src 優先）
    pub aplus: Vec<String>,
    pub bullets: Vec<String>,
    pub spec_rows: Vec<(String, String)>,
    pub size_label: String,
    /// `#productDescription`（商品の説明）全文
    pub description: String,
    /// 頁面文字中含重量關鍵字的行（規格表沒有重量時的退路）
    pub weight_lines: Vec<String>,
}

/// 解析結果；`notes` 給狀態列顯示（例如只抓到主圖、重量未知）
#[derive(Debug)]
pub(crate) struct Parsed {
    pub product: ScrapedProduct,
    pub notes: Vec<String>,
    /// 翻譯快取比對用的識別值（translation-spec D3）
    pub ids: ProductIds,
}

const GALLERY_PATH: &str = "/images/I/";
const APLUS_PATH: &str = "/images/S/aplus-media-library-service-media/";

/// 規格表排除的鍵（含其中任一字串即排除）
const EXCLUDED_KEYS: [&str; 7] = [
    "おすすめ度",
    "カスタマーレビュー",
    "売れ筋ランキング",
    "ASIN",
    "取り扱い開始日",
    "取扱開始日",
    // 上架欄位 T5：Amazon 可能寫錯（電瓶充電器寫「サンシェード」）；類別由 Shopify 商品類別欄位設定
    "商品種別",
];
/// 同義鍵：第一個是顯示用的名稱，同一組只留第一筆
const SYNONYMS: [&[&str]; 8] = [
    // 「品番・型番」照原標籤顯示，不併入「型番」（2026-12-06 使用者裁示）
    &["型番", "メーカー型番"],
    &["ブランド", "ブランド名"],
    &["商品の寸法", "品目寸法（L x W x H）", "品目寸法"],
    &["材質", "素材"],
    &["付属コンポーネント", "含まれるコンポーネント"],
    &["精製方法", "精製法"],
    &["メーカー", "メーカー名"],
    &["特徴", "特殊機能"],
];
const PRIORITY_KEYS: [&str; 11] = [
    "ブランド", "商品の寸法", "サイズ", "商品の重量", "重量", "材質", "容量", "メーカー",
    "付属コンポーネント", "精製方法", "フィルターライフサイクル",
];
const MAX_SPEC_VALUE_CHARS: usize = 200;
const SCRIPT_MARKERS: [&str; 2] = ["function(", "P.when("];

pub(crate) fn parse_page(raw: RawPage) -> Parsed {
    let mut notes = Vec::new();
    let image_urls = pick_images(&raw, &mut notes);
    let specs = clean_specs(&raw.spec_rows, &raw.size_label);
    let weight_kg = parse_weight(&specs, &raw.weight_lines);
    if weight_kg <= 0.0 {
        notes.push("重量未知，請手動輸入".to_owned());
    }
    let description_text = build_description(&raw.bullets, &specs, &raw.description);
    let ids = extract_ids(&raw.spec_rows);
    let digits: String = raw.price_text.chars().filter(|c| c.is_ascii_digit()).collect();
    let product = ScrapedProduct {
        title: raw.title.trim().to_owned(),
        price_jpy: digits.parse().unwrap_or(0.0),
        description_text,
        weight_kg,
        image_urls,
    };
    Parsed { product, notes, ids }
}

/// 從原始規格列取識別值（在排除 ASIN、合併同義鍵之前）：品番・型番優先，舊版面才讀「型番」
pub(crate) fn extract_ids(rows: &[(String, String)]) -> ProductIds {
    let cells: Vec<(String, String)> = rows.iter().map(|(k, v)| (clean_cell(k), clean_cell(v))).collect();
    let first = |key: &str| cells.iter().find(|(k, v)| k == key && !v.is_empty()).map(|(_, v)| v.clone());
    ProductIds {
        asin: first("ASIN"),
        item_model: first("品番・型番").or_else(|| first("型番")),
        maker_model: first("メーカー型番"),
    }
}

/// 快取命中時（沒有原始頁面）從商品資料推得的提示
pub(crate) fn cached_product_notes(product: &ScrapedProduct) -> Vec<String> {
    let mut notes = Vec::new();
    if product.image_urls.is_empty() {
        notes.push("抓不到商品圖".to_owned());
    }
    if product.weight_kg <= 0.0 {
        notes.push("重量未知，請手動輸入".to_owned());
    }
    notes
}

/// 去掉 Amazon 圖片網址的尺寸後綴，取原圖：
/// `…/I/51abc._AC_SX679_.jpg` → `…/I/51abc.jpg`；A+ `…/uuid.__CR0,0,970,300_PT0_SX970_V1___.jpg` → `…/uuid.jpg`
pub(crate) fn original_image_url(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or(url);
    // 實驗路徑 `/images/W/<實驗代號>/images/…`（例如 BW_MEDIAX_AVIF_MEASUREMENT）改回標準路徑，避免拿到 AVIF
    let canonical;
    let url = match url.find("/images/W/") {
        Some(w) => match url[w + "/images/W/".len()..].find("/images/") {
            Some(rest) => {
                canonical = format!("{}{}", &url[..w], &url[w + "/images/W/".len() + rest..]);
                canonical.as_str()
            }
            None => url,
        },
        None => url,
    };
    let (dir, file) = url.rsplit_once('/').unwrap_or(("", url));
    let Some((stem, ext)) = file.rsplit_once('.') else { return url.to_owned() };
    let base = stem.split_once("._").or_else(|| stem.split_once(".__")).map_or(stem, |(b, _)| b);
    format!("{}/{}.{}", dir, base, ext)
}

/// 圖片識別碼（去重用）：檔名去掉尺寸後綴、副檔名
fn image_key(url: &str) -> String {
    let orig = original_image_url(url);
    let file = orig.rsplit('/').next().unwrap_or(&orig);
    file.rsplit_once('.').map_or(file, |(s, _)| s).to_owned()
}

fn collect(urls: &[String], path: &str, seen: &mut HashSet<String>) -> Vec<String> {
    urls.iter()
        .map(|u| u.trim())
        .filter(|u| u.starts_with("http") && u.contains(path))
        .filter(|u| seen.insert(image_key(u)))
        .map(original_image_url)
        .collect()
}

/// 圖庫（colorImages.initial）優先，找不到才用主圖一張；A+ 圖接在後面（使用者裁示 Q1）
fn pick_images(raw: &RawPage, notes: &mut Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut images = collect(&raw.gallery, GALLERY_PATH, &mut seen);
    if images.is_empty() {
        images = collect(&raw.main_image, GALLERY_PATH, &mut seen).into_iter().take(1).collect();
        notes.push(if images.is_empty() {
            "抓不到商品圖".to_owned()
        } else {
            "找不到商品圖庫，只抓到主圖".to_owned()
        });
    }
    images.extend(collect(&raw.aplus, APLUS_PATH, &mut seen));
    images
}

/// 去掉鍵值前後空白、全形／半形冒號與 Amazon 常見的方向控制字元
fn clean_cell(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}'))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches([':', '：'])
        .trim()
        .to_owned()
}

fn canonical_key(key: &str) -> &str {
    SYNONYMS
        .iter()
        .find(|group| group.contains(&key))
        .map_or(key, |group| group[0])
}

fn is_noise(key: &str, val: &str) -> bool {
    EXCLUDED_KEYS.iter().any(|k| key.contains(k))
        || val.chars().count() > MAX_SPEC_VALUE_CHARS
        || SCRIPT_MARKERS.iter().any(|m| val.contains(m))
}

fn priority(key: &str) -> usize {
    PRIORITY_KEYS.iter().position(|p| key.contains(p)).unwrap_or(usize::MAX)
}

/// 規格表：排除雜訊列、同義鍵只留第一筆、依重點鍵排序
pub(crate) fn clean_specs(rows: &[(String, String)], size_label: &str) -> Vec<(String, String)> {
    let mut seen = HashSet::new();
    let mut specs: Vec<(String, String)> = rows
        .iter()
        .map(|(k, v)| (clean_cell(k), clean_cell(v)))
        .filter(|(k, v)| !k.is_empty() && !v.is_empty() && !is_noise(k, v))
        .map(|(k, v)| (canonical_key(&k).to_owned(), v))
        .filter(|(k, _)| seen.insert(k.clone()))
        .collect();
    let size = clean_cell(size_label);
    if !size.is_empty() && !specs.iter().any(|(k, _)| k.contains("サイズ") || k.contains("寸法")) {
        specs.push(("サイズ".to_owned(), size));
    }
    specs.sort_by_key(|(k, _)| priority(k));
    specs
}

/// 說明三段：商品特色 → 商品規格 → 商品說明（使用者裁示 Q2），缺的段落省略
pub(crate) fn build_description(bullets: &[String], specs: &[(String, String)], description: &str) -> String {
    let mut sections: Vec<String> = Vec::new();
    let bullets: Vec<String> = bullets
        .iter()
        .map(|b| b.trim())
        .filter(|b| !b.is_empty() && !b.contains("この商品について"))
        .map(|b| format!("- {}", b))
        .collect();
    if !bullets.is_empty() {
        sections.push(format!("## 商品特色\n{}", bullets.join("\n")));
    }
    if !specs.is_empty() {
        let lines: Vec<String> = specs.iter().map(|(k, v)| format!("- **{}**：{}", k, v)).collect();
        sections.push(format!("## 商品規格\n{}", lines.join("\n")));
    }
    // ■ 小標、・ 項目、句號斷行（desc_format）；Amazon 常把整段說明擠成一行
    let desc = crate::desc_format::structure(description);
    if !desc.is_empty() {
        sections.push(format!("## 商品說明\n{}", desc));
    }
    sections.join("\n\n")
}

/// 「860 g」「1.2 kg」「1,200グラム」→ 公斤；找不到數字或單位回傳 None
fn weight_in_text(text: &str) -> Option<f64> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == ',') {
            i += 1;
        }
        let num: String = chars[start..i].iter().filter(|c| **c != ',').collect();
        let rest: String = chars[i..].iter().collect::<String>();
        let rest = rest.trim_start().to_lowercase();
        let value: Option<f64> = num.parse().ok();
        // 新版面「商品詳細」寫英文單位，例如「2.56 Kilograms」
        let kg = if rest.starts_with("kg") || rest.starts_with("kilogram") || rest.starts_with("キログラム") {
            value
        } else if (rest.starts_with('g') && !rest.starts_with("gb")) || rest.starts_with("グラム") {
            value.map(|g| g / 1000.0)
        } else {
            None
        };
        if let Some(kg) = kg.filter(|v| v.is_finite() && *v > 0.0) {
            return Some(kg);
        }
    }
    None
}

/// 重量：規格表「商品の重量／重量」優先，其次頁面文字；都沒有回傳 0（介面提示手動輸入）
pub(crate) fn parse_weight(specs: &[(String, String)], weight_lines: &[String]) -> f64 {
    let from_specs = specs
        .iter()
        .filter(|(k, _)| k.contains("重量"))
        .find_map(|(_, v)| weight_in_text(v));
    let from_text = || {
        weight_lines.iter().find_map(|line| {
            ["商品の重量", "梱包サイズ", "重量"]
                .iter()
                .find_map(|kw| line.find(kw).map(|pos| &line[pos..]))
                .and_then(weight_in_text)
        })
    };
    from_specs.or_else(from_text).unwrap_or(0.0)
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
