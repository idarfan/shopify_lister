use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScrapedProduct {
    pub title: String,
    pub price_jpy: f64,
    pub description_text: String,
    pub weight_kg: f64,
    pub image_urls: Vec<String>,
}

/// 商品識別值（translation-spec D3）：ASIN、品番・型番（舊版面讀「型番」）、メーカー型番；頁面上沒有的為 None
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProductIds {
    pub asin: Option<String>,
    pub item_model: Option<String>,
    pub maker_model: Option<String>,
}

/// 網址中的 ASIN（`/dp/XXXX` 或 `/gp/product/XXXX`）；不是商品頁網址時為 None
pub fn asin_from_url(raw_url: &str) -> Option<String> {
    normalize_amazon_url(raw_url)
        .strip_prefix("https://www.amazon.co.jp/dp/")
        .map(str::to_owned)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListedProduct {
    pub id: String,
    pub amazon_url: String,
    pub title: String,
    pub description_text: String,
    pub price_jpy: f64,
    pub jpy_to_twd_rate: f64,
    pub multiplier: f64,
    pub weight_kg: f64,
    pub forwarding_fee_twd: f64,
    pub domestic_shipping_twd: f64,
    pub final_price_twd: f64,
    pub image_urls: Vec<String>,
    #[serde(default)]
    pub shopify_field_overrides: BTreeMap<usize, String>,
    pub updated_at: String,
}

impl ListedProduct {
    pub fn now_timestamp() -> String {
        Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
    }
}

/// 標準化 Amazon 商品網址（保留 /dp/ASIN 或 /gp/product/ASIN 避免查詢參數導致重複抓）
pub fn normalize_amazon_url(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    if let Some(dp_pos) = trimmed.find("/dp/") {
        let after = &trimmed[dp_pos + 4..];
        let asin: String = after.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        if asin.len() >= 10 {
            return format!("https://www.amazon.co.jp/dp/{}", asin);
        }
    }
    if let Some(gp_pos) = trimmed.find("/gp/product/") {
        let after = &trimmed[gp_pos + 12..];
        let asin: String = after.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        if asin.len() >= 10 {
            return format!("https://www.amazon.co.jp/dp/{}", asin);
        }
    }
    trimmed.split('?').next().unwrap_or(trimmed).to_string()
}

pub fn calc_total_twd(
    price_jpy: f64,
    jpy_to_twd_rate: f64,
    multiplier: f64,
    weight_kg: f64,
    forwarding_fee_twd: f64,
    domestic_shipping_twd: f64,
) -> f64 {
    let base_twd = price_jpy * jpy_to_twd_rate * multiplier;
    let sea = weight_kg * 170.0;
    (base_twd + sea + forwarding_fee_twd + domestic_shipping_twd).ceil()
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn format_inline_markdown_html(line: &str) -> String {
    let escaped = escape_html(line);
    let mut out = String::new();
    let mut rest = escaped.as_str();
    while let Some(start) = rest.find("**") {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 2..];
        if let Some(end) = after_start.find("**") {
            out.push_str("<strong>");
            out.push_str(&after_start[..end]);
            out.push_str("</strong>");
            rest = &after_start[end + 2..];
        } else {
            out.push_str("**");
            rest = after_start;
            break;
        }
    }
    out.push_str(rest);
    out
}

/// 將 Markdown 轉換為排版整齊、不亂版的乾淨 Shopify Body HTML
pub fn markdown_to_shopify_html(md: &str) -> String {
    let mut html_blocks: Vec<String> = Vec::new();
    let mut in_ul = false;

    for raw_line in md.lines() {
        let trimmed = raw_line.trim();
        // 清單項目的後續句子（desc_format 以兩格縮排接續）：同一項內換行
        if in_ul && !trimmed.is_empty() && raw_line.starts_with(crate::desc_format::CONTINUATION) {
            if let Some(last) = html_blocks.last_mut().and_then(|l| l.strip_suffix("</li>").map(str::to_owned)) {
                *html_blocks.last_mut().expect("上一行是清單項目") = format!("{}<br>{}</li>", last, format_inline_markdown_html(trimmed));
                continue;
            }
        }
        if trimmed.is_empty() {
            if in_ul {
                html_blocks.push("</ul>".to_string());
                in_ul = false;
            }
            continue;
        }

        if trimmed == "---" || trimmed == "***" {
            if in_ul {
                html_blocks.push("</ul>".to_string());
                in_ul = false;
            }
            html_blocks.push("<hr>".to_string());
            continue;
        }

        if let Some(h3_txt) = trimmed.strip_prefix("### ") {
            if in_ul {
                html_blocks.push("</ul>".to_string());
                in_ul = false;
            }
            html_blocks.push(format!("<h4>{}</h4>", format_inline_markdown_html(h3_txt.trim())));
            continue;
        }
        if let Some(h2_txt) = trimmed.strip_prefix("## ") {
            if in_ul {
                html_blocks.push("</ul>".to_string());
                in_ul = false;
            }
            html_blocks.push(format!("<h3>{}</h3>", format_inline_markdown_html(h2_txt.trim())));
            continue;
        }
        if let Some(h1_txt) = trimmed.strip_prefix("# ") {
            if in_ul {
                html_blocks.push("</ul>".to_string());
                in_ul = false;
            }
            html_blocks.push(format!("<h2>{}</h2>", format_inline_markdown_html(h1_txt.trim())));
            continue;
        }

        let bullet_content = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("・"));

        if let Some(item_txt) = bullet_content {
            if !in_ul {
                html_blocks.push("<ul>".to_string());
                in_ul = true;
            }
            html_blocks.push(format!(
                "  <li>{}</li>",
                format_inline_markdown_html(item_txt.trim())
            ));
        } else {
            if in_ul {
                html_blocks.push("</ul>".to_string());
                in_ul = false;
            }
            html_blocks.push(format!("<p>{}</p>", format_inline_markdown_html(trimmed)));
        }
    }

    if in_ul {
        html_blocks.push("</ul>".to_string());
    }

    html_blocks.join("\n")
}

/// SEO 預設值輸入（SEO-2 翻譯產出；沒有產出時走 SEO-1 備援組句）
#[derive(Debug, Clone, Default)]
pub struct SeoInputs {
    pub title_zh: Option<String>,
    pub seo_title: Option<String>,
    pub seo_description: Option<String>,
    /// 翻譯產出的英文 Handle 關鍵字（Handle 第一順位；P3 起不接 ASIN）
    pub handle_keywords: Option<String>,
    pub tags: Vec<String>,
    /// 每張圖的「標題」role 譯文（沒有就 None），alt 組字用
    pub image_titles: Vec<Option<String>>,
    /// 商品頁開場白（裁示 73）：`product_opener` 的開場白拿掉結尾問句後的結果；沒有就 None
    pub opener: Option<String>,
    /// 廠商取值用的翻譯前原始資料（P1：`db::vendor_store::raw_vendor_sources`）；沒有就空的
    pub vendor_sources: Vec<String>,
    /// 使用者確認過的假名品牌 → 英文名（P1 決定 1 規則 5：`db::vendor_store::vendor_aliases`）
    pub vendor_aliases: std::collections::BTreeMap<String, String>,
    /// P2：使用者確認的 Shopify 標準類別（`db::category_store::load_category`）；沒選就 None
    pub category: Option<crate::category::Category>,
}

fn slug_parts(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// 零件以 `-` 連接，總長 ≤60 且不在字中間切斷（超長的單一零件才硬截）
fn join_handle_parts(parts: &[String]) -> String {
    let mut out = String::new();
    for part in parts {
        if out.is_empty() {
            out = part.chars().take(60).collect();
        } else if out.len() + 1 + part.len() <= 60 {
            out.push('-');
            out.push_str(part);
        } else {
            break;
        }
    }
    out.trim_matches('-').to_owned()
}

fn stable_hash(text: &str) -> String {
    // FNV-1a：同一輸入永遠同一輸出，不用時間戳、不用隨機
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{:012x}", h & 0xffff_ffff_ffff)
}

/// P3：handle 零件去掉來源（這件的 ASIN、B0 開頭 10 碼、amazon／amzn）
fn source_free_parts(parts: Vec<String>, asin: Option<&str>) -> Vec<String> {
    let own = asin.map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty());
    parts
        .into_iter()
        .filter(|p| Some(p) != own.as_ref())
        .filter(|p| !(p.len() == 10 && p.starts_with("b0")))
        .filter(|p| p != "amazon" && p != "amzn")
        .collect()
}

/// Handle 穩定產生（SEO 規格第 3 節；上架欄位 P3：不含 Amazon 編號）：
/// handle_keywords → 品牌+型號 → 標題英數字 → 來源網址雜湊（雜湊看不出編號）。
/// `asin` 只用來把混進關鍵字、品牌、型號、標題的編號去掉；撞名加 -2、-3 在建立前另外查（`dup_guard`）
pub fn generate_handle_with(
    title: &str,
    asin: Option<&str>,
    brand: &str,
    model: Option<&str>,
    handle_keywords: Option<&str>,
    source_url: &str,
) -> String {
    let clean = |text: &str| source_free_parts(slug_parts(text), asin);
    let keyword_parts = handle_keywords.map(clean).unwrap_or_default();
    if !keyword_parts.is_empty() {
        return join_handle_parts(&keyword_parts);
    }
    let mut parts = clean(brand);
    if let Some(m) = model {
        parts.extend(clean(m));
    }
    if parts.len() >= 2 || (parts.len() == 1 && parts[0].len() >= 3) {
        return join_handle_parts(&parts);
    }
    let title_parts = clean(title);
    if !title_parts.is_empty() {
        return join_handle_parts(&title_parts);
    }
    let seed = if source_url.trim().is_empty() { title } else { source_url.trim() };
    format!("jp-item-{}", stable_hash(seed))
}


/// P3：已經產生（或使用者覆寫）的 handle 去掉編號與 amazon 零件；沒有要去的就原樣回傳
pub fn source_free_handle(handle: &str, asin: Option<&str>) -> String {
    let parts = slug_parts(handle);
    let kept = source_free_parts(parts.clone(), asin);
    if kept.len() == parts.len() {
        return handle.to_owned();
    }
    join_handle_parts(&kept)
}

/// 相容舊呼叫端：只有標題時仍穩定（純中文標題用標題雜湊，不再用時間戳）
pub fn generate_handle(title: &str) -> String {
    generate_handle_with(title, None, "", None, None, "")
}

/// SEO 標題備援：標題截 60 字，在標點或空白處斷，不切半句
pub fn seo_title_fallback(title: &str) -> String {
    let t = title.trim();
    if t.chars().count() <= 60 {
        return t.to_owned();
    }
    let head: String = t.chars().take(60).collect();
    let cut = head
        .char_indices()
        .rev()
        .find(|(_, c)| matches!(c, ' ' | '　' | '|' | '｜' | '、' | '，' | ',' | '・' | '-' | '／' | '/'))
        .map(|(i, _)| i)
        .filter(|i| *i >= 30);
    match cut {
        Some(i) => head[..i].trim().trim_end_matches(['|', '｜', '-', '・']).trim().to_owned(),
        None => head.trim().to_owned(),
    }
}

fn strip_md(line: &str) -> String {
    line.trim()
        .trim_start_matches('#')
        .trim()
        .trim_start_matches("- ")
        .trim_start_matches("* ")
        .trim_start_matches('・')
        .replace("**", "")
        .trim()
        .to_owned()
}

/// 取描述某段（## 標題）的內容行（已去 Markdown 記號、去空行）
fn section_lines(md: &str, heading: &str) -> Vec<String> {
    let mut in_section = false;
    let mut out = Vec::new();
    for line in md.lines() {
        let t = line.trim();
        if let Some(h) = t.strip_prefix("## ") {
            in_section = h.trim() == heading;
            continue;
        }
        if in_section {
            let s = strip_md(line);
            if !s.is_empty() && s != "---" {
                out.push(s);
            }
        }
    }
    out
}

fn truncate_sentence(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let head: String = text.chars().take(max_chars).collect();
    // 在最後一個句號處收尾；太前面（不到一半）就不硬斷
    if let Some(pos) = head.rfind('。') {
        if head[..pos].chars().count() >= max_chars / 2 {
            return head[..pos + '。'.len_utf8()].to_owned();
        }
    }
    head.trim().to_owned()
}

/// SEO 描述備援（規格第 2 節）：商品特色前兩點組句 → 商品說明第一句 → plain_summary（跳規格段）
pub fn seo_description_fallback(description_md: &str) -> String {
    let features = section_lines(description_md, "商品特色");
    if !features.is_empty() {
        let joined = features.iter().take(2).cloned().collect::<Vec<_>>().join("。");
        let joined = if joined.ends_with('。') { joined } else { format!("{}。", joined) };
        return truncate_sentence(&joined, 160);
    }
    let desc = section_lines(description_md, "商品說明");
    if let Some(first) = desc.first() {
        let first = match first.find('。') {
            Some(pos) => &first[..pos + '。'.len_utf8()],
            None => first.as_str(),
        };
        return truncate_sentence(first, 160);
    }
    plain_summary(description_md, 160)
}

/// 描述開頭摘要（SEO-3，規格設計第 7 節）：翻譯產出的 SEO 描述優先，
/// 沒有就用「商品特色」首句，再沒有用「商品說明」首句；都沒有回 None 不加。
/// 摘要只加在組 HTML 時，描述原文（審閱段落切分）不動。
pub fn description_summary(description_md: &str, seo: &SeoInputs) -> Option<String> {
    if let Some(d) = seo.seo_description.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        return Some(d.to_owned());
    }
    let first_sentence = |line: &str| -> String {
        let s = match line.find('。') {
            Some(pos) => &line[..pos + '。'.len_utf8()],
            None => line,
        };
        let s = s.trim();
        if s.ends_with('。') { s.to_owned() } else { format!("{}。", s) }
    };
    if let Some(f) = section_lines(description_md, "商品特色").first() {
        return Some(first_sentence(f));
    }
    section_lines(description_md, "商品說明").first().map(|d| first_sentence(d))
}

/// 描述 HTML（SEO-3＋裁示 73）：開頭依序加開場白、摘要，61 欄／CSV／網頁填寫共用。
/// 兩段各自判斷：原描述開頭（第一個小標前）已含同一段文字就不重複加
/// （使用者手寫摘要、或重跑組裝時不疊兩段）。
pub fn description_html_with_summary(description_md: &str, seo: &SeoInputs) -> String {
    let opening = norm_ws(
        &description_md
            .lines()
            .take_while(|l| !l.trim().starts_with("## "))
            .map(strip_md)
            .collect::<Vec<_>>()
            .join(""),
    );
    let not_in_opening = |s: &String| !opening.contains(&norm_ws(s));
    let opener = seo.opener.clone().filter(not_in_opening);
    let summary = description_summary(description_md, seo).filter(not_in_opening);
    let mut out = String::new();
    for line in opener.iter().flat_map(|o| o.lines()).map(str::trim).filter(|l| !l.is_empty()) {
        out.push_str(&format!("<p>{}</p>\n", escape_html(line)));
    }
    if let Some(s) = summary {
        out.push_str(&format!("<p>{}</p>\n", escape_html(&s)));
    }
    out + &markdown_to_shopify_html(description_md)
}

fn norm_ws(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// 純文字摘要：跳過「商品規格」段與小標本身（規格表開頭不是給人點的句子）
pub fn plain_summary(md: &str, max_chars: usize) -> String {
    let mut in_specs = false;
    let mut parts = Vec::new();
    for line in md.lines() {
        let t = line.trim();
        if let Some(h) = t.strip_prefix("## ") {
            in_specs = h.trim() == "商品規格";
            continue;
        }
        if in_specs || t.starts_with('#') {
            continue;
        }
        let s = strip_md(line);
        if !s.is_empty() && s != "---" {
            parts.push(s);
        }
    }
    truncate_sentence(&parts.join(" "), max_chars)
}

/// 圖片 alt 組字（規格第 5 節）：有圖標題譯文用「標題－圖標題」，否則「標題（第 n 張）」，截 125 字
pub fn image_alt_text(title: &str, image_title: Option<&str>, index_1based: usize) -> String {
    let title = title.trim();
    let alt = match image_title.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => format!("{}－{}", title, t),
        None => format!("{}（第 {} 張）", title, index_1based),
    };
    alt.chars().take(125).collect()
}

/// 從描述規格段取型號（品番・型番／型番／メーカー型番，含翻譯後可能的中文標籤）
pub fn model_from_description(description_md: &str) -> Option<String> {
    const KEYS: [&str; 5] = ["品番・型番", "型番", "メーカー型番", "型號", "製造商型號"];
    description_md.lines().find_map(|l| {
        let t = l.trim().strip_prefix("- ")?;
        KEYS.iter().find_map(|k| {
            t.strip_prefix(&format!("**{}**：", k))
                .or_else(|| t.strip_prefix(&format!("**{}**:", k)))
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        })
    })
}

pub struct ShopifyFieldRow {
    pub index: usize,
    pub group: &'static str,
    pub field_name: &'static str,
    pub default_value: String,
    pub value: String,
    pub is_custom: bool,
    pub is_overridden: bool,
}

/// 生成完整 61 欄 Shopify 商品資料結構對照表（支援自訂覆寫值）
/// 廠商預設值：抓取說明「## 商品規格」裡的「- **ブランド**：…」（2026-12-03 使用者裁示；抓不到留空）
pub fn brand_from_description(description_md: &str) -> String {
    description_md
        .lines()
        .find_map(|l| l.trim().strip_prefix("- **ブランド**："))
        .map(|b| b.trim().to_owned())
        .unwrap_or_default()
}

pub fn build_shopify_61_fields(
    title: &str,
    description_md: &str,
    price_twd: f64,
    weight_kg: f64,
    image_urls: &[String],
    amazon_url: &str,
    overrides: &BTreeMap<usize, String>,
) -> Vec<ShopifyFieldRow> {
    build_shopify_61_fields_with_seo(
        title, description_md, price_twd, weight_kg, image_urls, amazon_url, overrides,
        &SeoInputs::default(),
    )
}

/// 61 欄預設值（SEO-1）：Handle/SEO 標題/SEO 描述/alt 用規格第 2、3、5 節規則，
/// 與 CSV、網頁填寫共用同一份值；覆寫值永遠優先。
#[allow(clippy::too_many_arguments)]
pub fn build_shopify_61_fields_with_seo(
    title: &str,
    description_md: &str,
    price_twd: f64,
    weight_kg: f64,
    image_urls: &[String],
    amazon_url: &str,
    overrides: &BTreeMap<usize, String>,
    seo: &SeoInputs,
) -> Vec<ShopifyFieldRow> {
    let brand0 = brand_from_description(description_md);
    let handle = generate_handle_with(
        title,
        asin_from_url(amazon_url).as_deref(),
        &brand0,
        model_from_description(description_md).as_deref(),
        seo.handle_keywords.as_deref(),
        amazon_url,
    );
    let body_html = description_html_with_summary(description_md, seo);
    let seo_title = seo.seo_title.clone().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| seo_title_fallback(title));
    let seo_desc = seo.seo_description.clone().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| seo_description_fallback(description_md));
    let tags = seo.tags.join(", ");
    let first_alt = if image_urls.is_empty() {
        String::new()
    } else {
        image_alt_text(title, seo.image_titles.first().and_then(|t| t.as_deref()), 1)
    };
    let first_img = image_urls.first().cloned().unwrap_or_default();
    let grams = (weight_kg * 1000.0).round() as i64;
    let price_str = format!("{:.0}", price_twd);
    // P1：廠商＝品牌 → 製造商 → 空白，先看翻譯前原始資料（譯文標籤只當備援）；
    // Handle 的品牌備援（brand0）照舊，不動既有網址代碼
    let brand = crate::vendor::default_vendor(&seo.vendor_sources, description_md, &seo.vendor_aliases);
    let category_id = seo.category.as_ref().map(|c| c.short_id().to_owned()).unwrap_or_default();

    let raw_items: Vec<(&'static str, &'static str, String, bool)> = vec![
        ("1. 基本識別與內容", "Handle (網址代稱)", handle, true),
        ("1. 基本識別與內容", "Title (商品標題)", title.trim().to_string(), true),
        ("1. 基本識別與內容", "Body (HTML 描述)", if body_html.is_empty() { "（空）".to_string() } else { format!("已轉 HTML（{} 字元）", body_html.len()) }, true),
        ("1. 基本識別與內容", "Vendor (廠商/品牌)", brand.clone(), !brand.is_empty()),
        // P2：只填使用者確認的類別短 ID（CSV 可填類別 ID：help.shopify.com/en/manual/products/details/product-category；
        // 實際匯入測試排在 P4）；沒選留空，不再填「一般商品」
        ("1. 基本識別與內容", "Product Category (標準類別)", category_id.clone(), !category_id.is_empty()),
        // 類型預設留空（2026-12-03 裁示）；標籤用翻譯產出（SEO-2），無產出留空不自動產
        ("1. 基本識別與內容", "Type (自訂商品類型)", String::new(), false),
        ("1. 基本識別與內容", "Tags (商品標籤)", tags.clone(), !tags.is_empty()),
        // P4 審查 r1 裁示 2：建立一律草稿（網頁填寫與 CSV 相同），使用者確認後自己到後台改成上架中
        ("1. 基本識別與內容", "Published (是否發布)", CSV_PUBLISHED.to_string(), false),
        ("1. 基本識別與內容", "Status (上架狀態)", CSV_STATUS.to_string(), false),
        ("2. 多規格屬性", "Option1 Name", "Title".to_string(), false),
        ("2. 多規格屬性", "Option1 Value", "Default Title".to_string(), false),
        ("2. 多規格屬性", "Option1 Linked To", "".to_string(), false),
        ("2. 多規格屬性", "Option2 Name", "".to_string(), false),
        ("2. 多規格屬性", "Option2 Value", "".to_string(), false),
        ("2. 多規格屬性", "Option2 Linked To", "".to_string(), false),
        ("2. 多規格屬性", "Option3 Name", "".to_string(), false),
        ("2. 多規格屬性", "Option3 Value", "".to_string(), false),
        ("2. 多規格屬性", "Option3 Linked To", "".to_string(), false),
        ("3. 價格與成本", "Variant Price (售價 TWD)", price_str, true),
        ("3. 價格與成本", "Variant Compare At Price (原價)", "".to_string(), false),
        ("3. 價格與成本", "Cost per item (單件成本)", "".to_string(), false),
        ("3. 價格與成本", "Variant Taxable (是否課稅)", "TRUE".to_string(), false),
        ("3. 價格與成本", "Variant Tax Code (稅務代碼)", "".to_string(), false),
        ("3. 價格與成本", "Unit Price Total Measure", "".to_string(), false),
        ("3. 價格與成本", "Unit Price Total Measure Unit", "".to_string(), false),
        ("3. 價格與成本", "Unit Price Base Measure", "".to_string(), false),
        ("3. 價格與成本", "Unit Price Base Measure Unit", "".to_string(), false),
        ("4. 庫存與條碼", "Variant SKU (貨號)", "".to_string(), false),
        ("4. 庫存與條碼", "Variant Barcode (條碼/ISBN)", "".to_string(), false),
        ("4. 庫存與條碼", "Variant Inventory Tracker", "shopify".to_string(), false),
        ("4. 庫存與條碼", "Variant Inventory Qty (庫存數)", "5".to_string(), false),
        ("4. 庫存與條碼", "Variant Inventory Policy", "deny".to_string(), false),
        ("4. 庫存與條碼", "Variant Fulfillment Service", "manual".to_string(), false),
        ("5. 運送與跨境海關", "Variant Requires Shipping", "TRUE (實體商品)".to_string(), true),
        ("5. 運送與跨境海關", "Variant Grams (重量-克)", format!("{} g", grams), true),
        ("5. 運送與跨境海關", "Variant Weight Unit (重量單位)", format!("kg ({:.2} kg)", weight_kg), true),
        ("5. 運送與跨境海關", "Country/Region of Origin (原產國)", "JP".to_string(), false),
        ("5. 運送與跨境海關", "Harmonized System Code (HS碼)", "".to_string(), false),
        ("6. 媒體圖片", "Image Src (圖片網址)", if image_urls.is_empty() { "無".to_string() } else { format!("共 {} 張（首張：{}）", image_urls.len(), first_img) }, true),
        ("6. 媒體圖片", "Image Position (圖片排序)", if image_urls.is_empty() { "".to_string() } else { format!("1 ~ {}", image_urls.len()) }, true),
        ("6. 媒體圖片", "Image Alt Text (圖片替代文字)", first_alt, !image_urls.is_empty()),
        ("6. 媒體圖片", "Variant Image (規格對應圖)", first_img, true),
        ("6. 媒體圖片", "Gift Card (禮品卡)", "FALSE".to_string(), false),
        ("7. SEO 搜尋引擎", "SEO Title (SEO標題)", seo_title, true),
        ("7. SEO 搜尋引擎", "SEO Description (SEO描述)", seo_desc, true),
        ("8. Google Shopping", "Google Shopping / Google Product Category", "".to_string(), false),
        ("8. Google Shopping", "Google Shopping / Gender", "".to_string(), false),
        ("8. Google Shopping", "Google Shopping / Age Group", "".to_string(), false),
        ("8. Google Shopping", "Google Shopping / MPN", "".to_string(), false),
        ("8. Google Shopping", "Google Shopping / Condition", "new".to_string(), false),
        ("8. Google Shopping", "Google Shopping / Custom Product", "FALSE".to_string(), false),
        ("8. Google Shopping", "Google Shopping / Custom Label 0", "".to_string(), false),
        ("8. Google Shopping", "Google Shopping / Custom Label 1", "".to_string(), false),
        ("8. Google Shopping", "Google Shopping / Custom Label 2", "".to_string(), false),
        ("8. Google Shopping", "Google Shopping / Custom Label 3", "".to_string(), false),
        ("8. Google Shopping", "Google Shopping / Custom Label 4", "".to_string(), false),
        ("9. 銷售管道與Metafields", "Sales Channel / Online Store", "TRUE".to_string(), false),
        ("9. 銷售管道與Metafields", "Sales Channel / Shop & POS", "TRUE".to_string(), false),
        ("9. 銷售管道與Metafields", "Metafield: source_url (來源網址)", amazon_url.trim().to_string(), true),
        ("9. 銷售管道與Metafields", "Metafield: material_spec (材質規格)", "".to_string(), false),
        ("9. 銷售管道與Metafields", "Metafield: shipping_note (配送備註)", "日本海運集運直送".to_string(), false),
    ];

    raw_items
        .into_iter()
        .enumerate()
        .map(|(i, (group, field_name, default_val, is_custom))| {
            let idx = i + 1;
            // P2：#05 類別只能從類別選擇器選（ID 要和寫入 Shopify 的同一份），手打的覆寫不採用
            let (value, is_overridden) = if let Some(ov) = overrides.get(&idx).filter(|_| idx != FIELD_CATEGORY) {
                (ov.clone(), true)
            } else {
                (default_val.clone(), false)
            };
            ShopifyFieldRow {
                index: idx,
                group,
                field_name,
                default_value: default_val,
                value,
                is_custom,
                is_overridden,
            }
        })
        .collect()
}


fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// CSV 主列的圖片網址欄（Image Src、Variant Image）：不做來源字樣清理
const CSV_URL_COLUMNS: [usize; 2] = [32, 49];

/// CSV 的 Published／Status（P4 審查 r1 裁示 2：匯入成草稿、不發布）
pub const CSV_PUBLISHED: &str = "FALSE";
pub const CSV_STATUS: &str = "draft";

/// 61 欄 #05 Product Category（P2）
pub const FIELD_CATEGORY: usize = 5;

/// 產生完全符合 Shopify 後台「匯入商品 (Import products by CSV)」規格的標準 CSV 內容
pub fn build_shopify_official_csv(
    title: &str,
    description_md: &str,
    price_twd: f64,
    weight_kg: f64,
    image_urls: &[String],
    amazon_url: &str,
    overrides: &BTreeMap<usize, String>,
) -> String {
    build_shopify_official_csv_with_seo(
        title, description_md, price_twd, weight_kg, image_urls, amazon_url, overrides,
        &SeoInputs::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_shopify_official_csv_with_seo(
    title: &str,
    description_md: &str,
    price_twd: f64,
    weight_kg: f64,
    image_urls: &[String],
    amazon_url: &str,
    overrides: &BTreeMap<usize, String>,
    seo: &SeoInputs,
) -> String {
    render_csv(&shopify_csv_table_with_seo(title, description_md, price_twd, weight_kg, image_urls, amazon_url, overrides, seo))
}

/// CSV 內容（P4：送出前檢查要看最後寫進檔案的每一格，所以先組成表格再轉成文字）
#[allow(clippy::too_many_arguments)]
pub fn shopify_csv_table_with_seo(
    title: &str,
    description_md: &str,
    price_twd: f64,
    weight_kg: f64,
    image_urls: &[String],
    amazon_url: &str,
    overrides: &BTreeMap<usize, String>,
    seo: &SeoInputs,
) -> CsvTable {
    let fields = build_shopify_61_fields_with_seo(
        title,
        description_md,
        price_twd,
        weight_kg,
        image_urls,
        amazon_url,
        overrides,
        seo,
    );
    let get_val = |idx: usize| -> String {
        fields
            .iter()
            .find(|r| r.index == idx)
            .map(|r| r.value.clone())
            .unwrap_or_default()
    };

    let handle = get_val(1);
    let effective_title = get_val(2);
    let body_html = if overrides.contains_key(&3) {
        let ov3 = get_val(3);
        if ov3.contains('<') {
            ov3
        } else {
            markdown_to_shopify_html(&ov3)
        }
    } else {
        // 無覆寫才自動加開頭摘要（SEO-3）；#3 有覆寫時描述歸使用者，不加
        description_html_with_summary(description_md, seo)
    };
    let vendor = get_val(4);
    let product_category = get_val(5);
    let product_type = get_val(6);
    let tags = get_val(7);
    // P4 審查 r1 裁示 2：CSV 一律匯入成草稿，不看 #08／#09 的覆寫值（照原樣匯入不可直接上架）
    let published = CSV_PUBLISHED.to_owned();
    let status = CSV_STATUS.to_owned();

    let opt1_name = get_val(10);
    let opt1_val = get_val(11);
    let opt1_linked = get_val(12);
    let opt2_name = get_val(13);
    let opt2_val = get_val(14);
    let opt2_linked = get_val(15);
    let opt3_name = get_val(16);
    let opt3_val = get_val(17);
    let opt3_linked = get_val(18);

    let variant_price = get_val(19);
    let compare_at_price = get_val(20);
    let cost_per_item = get_val(21);
    let variant_taxable = get_val(22);
    let variant_tax_code = get_val(23);
    let unit_total_measure = get_val(24);
    let unit_total_unit = get_val(25);
    let unit_base_measure = get_val(26);
    let unit_base_unit = get_val(27);

    let variant_sku = get_val(28);
    // P3 決定 2：只輸出檢查碼正確的手填條碼，否則留空
    let raw_barcode = get_val(29);
    let variant_barcode = crate::barcode::barcode_or_blank(&raw_barcode);
    let barcode_dropped = (!raw_barcode.trim().is_empty() && variant_barcode.is_empty()).then(|| raw_barcode.trim().to_owned());
    let variant_inv_tracker = get_val(30);
    let variant_inv_qty = get_val(31);
    let variant_inv_policy = get_val(32);
    let variant_fulfillment = get_val(33);

    let req_shipping_raw = get_val(34).to_uppercase();
    let variant_requires_shipping = if req_shipping_raw.contains("FALSE") {
        "FALSE".to_string()
    } else {
        "TRUE".to_string()
    };

    let grams_raw = get_val(35);
    let grams_digits: String = grams_raw.chars().filter(|c| c.is_ascii_digit()).collect();
    let variant_grams = if grams_digits.is_empty() {
        format!("{}", (weight_kg * 1000.0).round() as i64)
    } else {
        grams_digits
    };

    let weight_unit_raw = get_val(36).to_lowercase();
    let variant_weight_unit = if weight_unit_raw.starts_with("lb") {
        "lb".to_string()
    } else if weight_unit_raw.starts_with("oz") {
        "oz".to_string()
    } else if weight_unit_raw.starts_with('g') && !weight_unit_raw.starts_with("g ") {
        "g".to_string()
    } else {
        "kg".to_string()
    };

    let origin_country = get_val(37);
    let hs_code = get_val(38);

    let image_alt = get_val(41);
    let variant_image = get_val(42);
    let gift_card = get_val(43);
    let seo_title = get_val(44);
    let seo_desc = get_val(45);

    let gs_cat = get_val(46);
    let gs_gender = get_val(47);
    let gs_age = get_val(48);
    let gs_mpn = get_val(49);
    let gs_cond = get_val(50);
    let gs_custom_prod = get_val(51);
    let gs_label0 = get_val(52);
    let gs_label1 = get_val(53);
    let gs_label2 = get_val(54);
    let gs_label3 = get_val(55);
    let gs_label4 = get_val(56);

    let mf_material = get_val(60);
    let mf_shipping_note = get_val(61);

    let headers = [
        "Handle",
        "Title",
        "Body (HTML)",
        "Vendor",
        "Product Category",
        "Type",
        "Tags",
        "Published",
        "Option1 Name",
        "Option1 Value",
        "Option1 Linked To",
        "Option2 Name",
        "Option2 Value",
        "Option2 Linked To",
        "Option3 Name",
        "Option3 Value",
        "Option3 Linked To",
        "Variant SKU",
        "Variant Grams",
        "Variant Inventory Tracker",
        "Variant Inventory Qty",
        "Variant Inventory Policy",
        "Variant Fulfillment Service",
        "Variant Price",
        "Variant Compare At Price",
        "Variant Requires Shipping",
        "Variant Taxable",
        "Unit Price Total Measure",
        "Unit Price Total Measure Unit",
        "Unit Price Base Measure",
        "Unit Price Base Measure Unit",
        "Variant Barcode",
        "Image Src",
        "Image Position",
        "Image Alt Text",
        "Gift Card",
        "SEO Title",
        "SEO Description",
        "Google Shopping / Google Product Category",
        "Google Shopping / Gender",
        "Google Shopping / Age Group",
        "Google Shopping / MPN",
        "Google Shopping / Condition",
        "Google Shopping / Custom Product",
        "Google Shopping / Custom Label 0",
        "Google Shopping / Custom Label 1",
        "Google Shopping / Custom Label 2",
        "Google Shopping / Custom Label 3",
        "Google Shopping / Custom Label 4",
        "Variant Image",
        "Variant Weight Unit",
        "Variant Tax Code",
        "Cost per item",
        "Status",
        "Country/Region of Origin",
        "Harmonized System Code",
        "Metafield: custom.material_spec [single_line_text_field]",
        "Metafield: custom.shipping_note [single_line_text_field]",
    ];

    let first_img = image_urls.first().cloned().unwrap_or_default();
    let first_pos = if first_img.is_empty() {
        String::new()
    } else {
        "1".to_string()
    };

    // P3 決定 3：送出的文字去掉編號與 Amazon 字樣（圖片網址欄除外：Shopify 要靠它下載圖片）
    let asin = asin_from_url(amazon_url);
    let clean = |c: &str| crate::source_scrub::scrub(c, asin.as_deref()).text;
    let handle = source_free_handle(&handle, asin.as_deref());
    let main_row: Vec<String> = vec![
        handle.clone(),
        effective_title,
        body_html,
        vendor,
        product_category,
        product_type,
        tags,
        published,
        opt1_name,
        opt1_val,
        opt1_linked,
        opt2_name,
        opt2_val,
        opt2_linked,
        opt3_name,
        opt3_val,
        opt3_linked,
        variant_sku,
        variant_grams,
        variant_inv_tracker,
        variant_inv_qty,
        variant_inv_policy,
        variant_fulfillment,
        variant_price,
        compare_at_price,
        variant_requires_shipping,
        variant_taxable,
        unit_total_measure,
        unit_total_unit,
        unit_base_measure,
        unit_base_unit,
        variant_barcode,
        first_img,
        first_pos,
        image_alt.clone(),
        gift_card,
        seo_title,
        seo_desc,
        gs_cat,
        gs_gender,
        gs_age,
        gs_mpn,
        gs_cond,
        gs_custom_prod,
        gs_label0,
        gs_label1,
        gs_label2,
        gs_label3,
        gs_label4,
        variant_image,
        variant_weight_unit,
        variant_tax_code,
        cost_per_item,
        status,
        origin_country,
        hs_code,
        mf_material,
        mf_shipping_note,
    ];

    let mut rows = vec![main_row
        .iter()
        .enumerate()
        .map(|(i, c)| if CSV_URL_COLUMNS.contains(&i) { c.clone() } else { clean(c) })
        .collect::<Vec<_>>()];

    // Shopify 官方規範：第 2 張起的圖片只需填 Handle、Image Src、Image Position、Image Alt Text
    for (idx, img_url) in image_urls.iter().enumerate().skip(1) {
        let mut extra_row = vec![String::new(); headers.len()];
        extra_row[0] = handle.clone(); // Handle
        extra_row[32] = img_url.clone(); // Image Src
        extra_row[33] = format!("{}", idx + 1); // Image Position
        extra_row[34] = clean(&image_alt_text(title, seo.image_titles.get(idx).and_then(|t| t.as_deref()), idx + 1)); // Image Alt Text（每張不同）
        rows.push(extra_row);
    }

    CsvTable {
        headers: headers.iter().map(|h| h.to_string()).collect(),
        raw_main: main_row,
        rows,
        url_columns: CSV_URL_COLUMNS.to_vec(),
        barcode_dropped,
    }
}

/// CSV 表格（P4）：`rows` 是去掉來源字樣後要寫進檔案的值；`raw_main` 是主列清理前的值（找壞掉的圖片連結用）
#[derive(Debug, Clone, PartialEq)]
pub struct CsvTable {
    pub headers: Vec<String>,
    pub raw_main: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// 不做來源字樣清理的圖片網址欄（Image Src、Variant Image）
    pub url_columns: Vec<usize>,
    /// #29 手填條碼檢查碼不對、輸出時清空的原值
    pub barcode_dropped: Option<String>,
}

/// 轉成 Shopify 匯入用的文字（UTF-8 BOM、CRLF）
pub fn render_csv(table: &CsvTable) -> String {
    // 加上 UTF-8 BOM，確保 Windows Excel 或 Shopify 匯入皆能正確辨識中文與日文
    let mut lines = vec![format!("\u{FEFF}{}", table.headers.join(","))];
    lines.extend(table.rows.iter().map(|r| r.iter().map(|c| csv_escape(c)).collect::<Vec<_>>().join(",")));
    lines.join("\r\n")
}

#[cfg(test)]
mod seo_tests {
    use super::*;

    #[test]
    fn handle_never_contains_asin() {
        // 上架欄位 P3：handle 不含編號；純中文標題、沒有關鍵字時用來源網址雜湊（同網址同結果、看不出編號）
        let url = "https://www.amazon.co.jp/dp/B0ABC12345";
        let h = generate_handle_with("純中文標題", Some("B0ABC12345"), "", None, None, url);
        assert!(h.starts_with("jp-item-") && !h.contains("b0abc12345"), "{}", h);
        assert_eq!(h, generate_handle_with("改了標題", Some("B0ABC12345"), "", None, None, url));
    }

    #[test]
    fn handle_keywords_only_and_source_parts_dropped() {
        let h = generate_handle_with("標題", Some("B0HFJBNHFL"), "", None, Some("bear-spray-repellent-outdoor-hiking"), "");
        assert_eq!(h, "bear-spray-repellent-outdoor-hiking");
        let long = generate_handle_with("", Some("B0G2HHNF2D"), "", None, Some("sensereo-bastion-carbon-monoxide-detector-camping-outdoor"), "");
        assert_eq!(long, "sensereo-bastion-carbon-monoxide-detector-camping-outdoor");
        // 關鍵字、品牌、標題裡混進的編號與 amazon 也去掉
        let kw = generate_handle_with("", Some("B07WPDDKGT"), "", None, Some("mitsubishi led lantern B07WPDDKGT"), "");
        assert_eq!(kw, "mitsubishi-led-lantern");
        assert_eq!(generate_handle_with("Lamp B0CW1S7JL9 Amazon", None, "", None, None, ""), "lamp");
        // 關鍵字沒有英數字 → 往下走品牌＋型號
        assert_eq!(generate_handle_with("", Some("B0HFJBNHFL"), "Vireon", Some("BS-300"), Some("防熊"), ""), "vireon-bs-300");
    }

    #[test]
    fn handle_keywords_then_brand_model_then_title_then_hash() {
        assert_eq!(generate_handle_with("標題", None, "Brand", Some("X-1"), Some("water bottle 500ml"), ""), "water-bottle-500ml");
        assert_eq!(generate_handle_with("標題", None, "PYKES PEAK", Some("PP-300"), None, ""), "pykes-peak-pp-300");
        assert_eq!(generate_handle_with("Titanium Cup 300ml 純中文", None, "", None, None, ""), "titanium-cup-300ml");
        let h1 = generate_handle_with("純中文", None, "", None, None, "https://example.com/a");
        let h2 = generate_handle_with("純中文", None, "", None, None, "https://example.com/a");
        assert_eq!(h1, h2, "同輸入同輸出，不用時間戳");
        assert!(h1.starts_with("jp-item-"));
    }

    #[test]
    fn handle_long_not_cut_mid_word_no_trailing_dash() {
        let title = "alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima";
        let h = generate_handle(title);
        assert!(h.len() <= 60 && !h.ends_with('-'), "{}", h);
        assert!(title.replace(' ', "-").starts_with(&h));
    }

    #[test]
    fn seo_title_breaks_at_punctuation() {
        assert_eq!(seo_title_fallback("短標題"), "短標題");
        let long = format!("{}｜{}", "防".repeat(40), "災".repeat(40));
        assert_eq!(seo_title_fallback(&long), "防".repeat(40));
    }

    #[test]
    fn seo_desc_features_first_two_skips_specs() {
        let md = "## 商品特色\n- **輕量**：只有 100 克\n- **耐用**：鈦合金材質\n- 第三點不取\n\n## 商品規格\n- **ブランド**：X\n\n## 商品說明\n說明文字。";
        let d = seo_description_fallback(md);
        assert_eq!(d, "輕量：只有 100 克。耐用：鈦合金材質。");
        let md2 = "## 商品規格\n- **重量**：100g\n\n## 商品說明\n這是第一句。這是第二句。";
        assert_eq!(seo_description_fallback(md2), "這是第一句。");
        assert!(!plain_summary(md2, 160).contains("重量"));
    }

    #[test]
    fn alt_with_and_without_image_title() {
        assert_eq!(image_alt_text("鈦杯", Some("可直火"), 1), "鈦杯－可直火");
        assert_eq!(image_alt_text("鈦杯", None, 2), "鈦杯（第 2 張）");
        assert_eq!(image_alt_text(&"長".repeat(200), None, 1).chars().count(), 125);
    }

    #[test]
    fn fields61_and_csv_share_seo_and_per_image_alt() {
        let urls = vec!["https://x/1.jpg".to_owned(), "https://x/2.jpg".to_owned()];
        let seo = SeoInputs { image_titles: vec![Some("主圖".to_owned()), None], ..Default::default() };
        let fields = build_shopify_61_fields_with_seo(
            "鈦杯", "## 商品特色\n- 輕量好攜帶", 1000.0, 0.3, &urls,
            "https://www.amazon.co.jp/dp/B0ABC12345", &BTreeMap::new(), &seo,
        );
        let get = |i: usize| fields.iter().find(|r| r.index == i).unwrap().value.clone();
        let handle = get(1);
        assert!(handle.starts_with("jp-item-") && !handle.contains("b0abc12345"), "{}", handle);
        assert_eq!(get(41), "鈦杯－主圖");
        assert_eq!(get(44), "鈦杯");
        assert!(get(45).contains("輕量好攜帶"));
        let csv = build_shopify_official_csv_with_seo(
            "鈦杯", "## 商品特色\n- 輕量好攜帶", 1000.0, 0.3, &urls,
            "https://www.amazon.co.jp/dp/B0ABC12345", &BTreeMap::new(), &seo,
        );
        assert!(csv.contains(&handle));
        assert!(csv.contains("鈦杯－主圖") && csv.contains("鈦杯（第 2 張）"), "CSV 每列 alt 不同");
    }

    #[test]
    fn translated_seo_fills_fields61_and_handle_keywords() {
        // 無 ASIN 時 handle_keywords 接入 Handle；#7/#44/#45 用翻譯產出
        let seo = SeoInputs {
            title_zh: Some("鈦杯 300ml".into()),
            seo_title: Some("鈦杯 300ml 露營推薦".into()),
            seo_description: Some("翻譯產出的 SEO 描述。".into()),
            handle_keywords: Some("titanium-cup-300ml".into()),
            tags: vec!["鈦杯".into(), "露營".into()],
            image_titles: vec![],
            opener: None,
            vendor_sources: vec![],
            vendor_aliases: Default::default(),
            category: None,
        };
        let fields = build_shopify_61_fields_with_seo(
            "鈦杯", "", 1000.0, 0.3, &[], "https://example.com/item/1", &BTreeMap::new(), &seo,
        );
        let get = |i: usize| fields.iter().find(|r| r.index == i).unwrap().value.clone();
        assert_eq!(get(1), "titanium-cup-300ml");
        assert_eq!(get(7), "鈦杯, 露營");
        assert_eq!(get(44), "鈦杯 300ml 露營推薦");
        assert_eq!(get(45), "翻譯產出的 SEO 描述。");
        // 上架欄位 P3：有 ASIN 也只用關鍵字；覆寫仍優先於翻譯產出
        let mut ov = BTreeMap::new();
        ov.insert(44, "覆寫標題".to_owned());
        let fields = build_shopify_61_fields_with_seo(
            "鈦杯", "", 1000.0, 0.3, &[], "https://www.amazon.co.jp/dp/B0ABC12345", &ov, &seo,
        );
        assert_eq!(fields[0].value, "titanium-cup-300ml");
        assert_eq!(fields[43].value, "覆寫標題");
    }

    #[test]
    fn description_summary_prefers_seo_desc_then_feature() {
        let md = "## 商品特色\n- 輕量好攜帶，適合登山。第二句不取。\n- 另一點\n\n## 商品說明\n說明首句。";
        let seo = SeoInputs { seo_description: Some("翻譯產出的摘要句。".into()), ..Default::default() };
        assert_eq!(description_summary(md, &seo).as_deref(), Some("翻譯產出的摘要句。"));
        // 無翻譯產出：特色首句；無特色：說明首句；都沒有：None
        assert_eq!(description_summary(md, &SeoInputs::default()).as_deref(), Some("輕量好攜帶，適合登山。"));
        assert_eq!(
            description_summary("## 商品說明\n說明首句。次句。", &SeoInputs::default()).as_deref(),
            Some("說明首句。")
        );
        assert_eq!(description_summary("## 商品規格\n- **重量**：100g", &SeoInputs::default()), None);
    }

    #[test]
    fn description_html_prepends_summary_once() {
        let md = "## 商品特色\n- 輕量好攜帶。";
        let seo = SeoInputs { seo_description: Some("摘要句。".into()), ..Default::default() };
        let html = description_html_with_summary(md, &seo);
        assert!(html.starts_with("<p>摘要句。</p>\n<h3>商品特色</h3>"), "摘要在最前面：{html}");
        // 開頭已有同一段（手寫摘要）不重複加
        let md2 = "摘要句。\n\n## 商品特色\n- 輕量好攜帶。";
        let html2 = description_html_with_summary(md2, &seo);
        assert_eq!(html2.matches("摘要句。").count(), 1, "不疊兩段：{html2}");
        // CSV 與 61 欄共用：CSV Body 開頭是摘要；#3 覆寫時不加
        let csv = build_shopify_official_csv_with_seo(
            "鈦杯", md, 1000.0, 0.3, &[], "https://www.amazon.co.jp/dp/B0ABC12345", &BTreeMap::new(), &seo,
        );
        assert!(csv.contains("<p>摘要句。</p>"), "CSV 含摘要");
        let mut ov = BTreeMap::new();
        ov.insert(3, "自訂描述".to_owned());
        let csv = build_shopify_official_csv_with_seo(
            "鈦杯", md, 1000.0, 0.3, &[], "https://www.amazon.co.jp/dp/B0ABC12345", &ov, &seo,
        );
        assert!(!csv.contains("<p>摘要句。</p>"), "#3 覆寫時 Body 不加摘要（SEO 描述欄仍有）");
    }

    fn with_opener(opener: &str, summary: Option<&str>) -> SeoInputs {
        SeoInputs { opener: Some(opener.into()), seo_description: summary.map(Into::into), ..Default::default() }
    }

    #[test]
    fn opener_goes_before_summary() {
        let md = "## 商品特色\n- 輕量好攜帶。";
        let html = description_html_with_summary(md, &with_opener("情境句。賣點句。", Some("摘要句。")));
        assert!(html.starts_with("<p>情境句。賣點句。</p>\n<p>摘要句。</p>\n<h3>商品特色</h3>"), "{html}");
    }

    #[test]
    fn opener_is_escaped_and_split_by_line() {
        let html = description_html_with_summary("## 商品特色\n- a", &with_opener("A<b>&C。\n\n第二行。", None));
        assert!(html.starts_with("<p>A&lt;b&gt;&amp;C。</p>\n<p>第二行。</p>\n"), "{html}");
    }

    #[test]
    fn opener_not_repeated_when_description_already_opens_with_it() {
        let md = "情境句。賣點句。\n\n## 商品特色\n- 輕量好攜帶。";
        let html = description_html_with_summary(md, &with_opener("情境句。 賣點句。", Some("摘要句。")));
        assert_eq!(html.matches("情境句。").count(), 1, "{html}");
        assert!(html.starts_with("<p>摘要句。</p>\n"), "摘要照舊加：{html}");
    }

    // P52spec r1 質詢 1：開場白和摘要各自判斷
    #[test]
    fn opener_added_even_when_summary_is_none() {
        let md = "## 商品規格\n- **重量**：100g";
        let html = description_html_with_summary(md, &with_opener("情境句。", None));
        assert!(html.starts_with("<p>情境句。</p>\n<h3>商品規格</h3>"), "{html}");
    }

    #[test]
    fn opener_added_when_description_already_has_summary() {
        let md = "摘要句。\n\n## 商品特色\n- 輕量好攜帶。";
        let html = description_html_with_summary(md, &with_opener("情境句。", Some("摘要句。")));
        assert!(html.starts_with("<p>情境句。</p>\n<p>摘要句。</p>\n<h3>商品特色</h3>"), "{html}");
        assert_eq!(html.matches("摘要句。").count(), 1, "{html}");
    }

    #[test]
    fn override_drops_opener_too() {
        let md = "## 商品特色\n- 輕量好攜帶。";
        let mut ov = BTreeMap::new();
        ov.insert(3, "自訂描述".to_owned());
        let csv = build_shopify_official_csv_with_seo(
            "鈦杯", md, 1000.0, 0.3, &[], "https://www.amazon.co.jp/dp/B0ABC12345", &ov, &with_opener("情境句。", None),
        );
        assert!(!csv.contains("情境句"), "#3 覆寫時不加開場白：{csv}");
        let csv = build_shopify_official_csv_with_seo(
            "鈦杯", md, 1000.0, 0.3, &[], "https://www.amazon.co.jp/dp/B0ABC12345", &BTreeMap::new(), &with_opener("情境句。", None),
        );
        assert!(csv.contains("<p>情境句。</p>"), "沒覆寫時 CSV 有開場白");
    }

    #[test]
    fn override_wins_over_generated() {
        let mut ov = BTreeMap::new();
        ov.insert(1, "my-handle".to_owned());
        ov.insert(44, "自訂 SEO 標題".to_owned());
        let fields = build_shopify_61_fields("鈦杯", "", 1000.0, 0.3, &[], "https://www.amazon.co.jp/dp/B0ABC12345", &ov);
        assert_eq!(fields[0].value, "my-handle");
        assert_eq!(fields[43].value, "自訂 SEO 標題");
    }
}
