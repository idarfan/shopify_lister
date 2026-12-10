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

pub fn generate_handle(title: &str) -> String {
    let cleaned: String = title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let parts: Vec<&str> = cleaned.split('-').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        format!("jp-item-{}", Local::now().timestamp())
    } else {
        parts.join("-").chars().take(60).collect()
    }
}

pub fn plain_summary(md: &str, max_chars: usize) -> String {
    let plain: String = md
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches('#')
                .trim_start_matches('-')
                .trim_start_matches('*')
                .trim_start_matches('・')
                .replace("**", "")
                .trim()
                .to_string()
        })
        .filter(|l| !l.is_empty() && l != "---")
        .collect::<Vec<_>>()
        .join(" ");
    plain.chars().take(max_chars).collect()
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
    let handle = generate_handle(title);
    let body_html = markdown_to_shopify_html(description_md);
    let seo_title: String = title.trim().chars().take(70).collect();
    let seo_desc = plain_summary(description_md, 160);
    let first_img = image_urls.first().cloned().unwrap_or_default();
    let grams = (weight_kg * 1000.0).round() as i64;
    let price_str = format!("{:.0}", price_twd);
    let brand = brand_from_description(description_md);

    let raw_items: Vec<(&'static str, &'static str, String, bool)> = vec![
        ("1. 基本識別與內容", "Handle (網址代稱)", handle, true),
        ("1. 基本識別與內容", "Title (商品標題)", title.trim().to_string(), true),
        ("1. 基本識別與內容", "Body (HTML 描述)", if body_html.is_empty() { "（空）".to_string() } else { format!("已轉 HTML（{} 字元）", body_html.len()) }, true),
        ("1. 基本識別與內容", "Vendor (廠商/品牌)", brand.clone(), !brand.is_empty()),
        ("1. 基本識別與內容", "Product Category (標準類別)", "一般商品".to_string(), false),
        // 2026-12-03 使用者裁示：類型、標籤預設留空
        ("1. 基本識別與內容", "Type (自訂商品類型)", String::new(), false),
        ("1. 基本識別與內容", "Tags (商品標籤)", String::new(), false),
        ("1. 基本識別與內容", "Published (是否發布)", "TRUE".to_string(), false),
        ("1. 基本識別與內容", "Status (上架狀態)", "active".to_string(), false),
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
        ("6. 媒體圖片", "Image Alt Text (圖片替代文字)", seo_title.clone(), true),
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
            let (value, is_overridden) = if let Some(ov) = overrides.get(&idx) {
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
    let fields = build_shopify_61_fields(
        title,
        description_md,
        price_twd,
        weight_kg,
        image_urls,
        amazon_url,
        overrides,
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
        markdown_to_shopify_html(description_md)
    };
    let vendor = get_val(4);
    let product_category = get_val(5);
    let product_type = get_val(6);
    let tags = get_val(7);
    let published = get_val(8);
    let status = get_val(9);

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
    let variant_barcode = get_val(29);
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

    let mf_source_url = get_val(59);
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
        "Metafield: custom.source_url [url]",
        "Metafield: custom.material_spec [single_line_text_field]",
        "Metafield: custom.shipping_note [single_line_text_field]",
    ];

    let mut lines: Vec<String> = Vec::new();
    // 加上 UTF-8 BOM，確保 Windows Excel 或 Shopify 匯入皆能正確辨識中文與日文
    lines.push(format!("\u{FEFF}{}", headers.join(",")));

    let first_img = image_urls.first().cloned().unwrap_or_default();
    let first_pos = if first_img.is_empty() {
        String::new()
    } else {
        "1".to_string()
    };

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
        mf_source_url,
        mf_material,
        mf_shipping_note,
    ];

    lines.push(
        main_row
            .iter()
            .map(|c| csv_escape(c))
            .collect::<Vec<_>>()
            .join(","),
    );

    // Shopify 官方規範：第 2 張起的圖片只需填 Handle、Image Src、Image Position、Image Alt Text
    for (idx, img_url) in image_urls.iter().enumerate().skip(1) {
        let mut extra_row = vec![String::new(); headers.len()];
        extra_row[0] = handle.clone(); // Handle
        extra_row[32] = img_url.clone(); // Image Src
        extra_row[33] = format!("{}", idx + 1); // Image Position
        extra_row[34] = image_alt.clone(); // Image Alt Text
        lines.push(
            extra_row
                .iter()
                .map(|c| csv_escape(c))
                .collect::<Vec<_>>()
                .join(","),
        );
    }

    lines.join("\r\n")
}
