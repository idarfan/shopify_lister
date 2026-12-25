//! 上架欄位 P4：網頁填寫的送出前檢查（不連線）。看的是實際會填進頁面的值（P3 清理後），
//! 原文用來找「刪掉網址會變成壞圖」的 Amazon 圖片／連結。

use super::{alt_for, build_fill_payload, scrub_payload, seo_inputs, FillPayload};
use crate::models::ListedProduct;
use crate::presend::{check, has_category, SentText};

fn pair(out: &mut Vec<SentText>, field: &str, raw: &Option<String>, sent: &Option<String>) {
    if let Some(r) = raw {
        out.push(SentText { field: field.to_owned(), raw: r.clone(), sent: sent.clone().unwrap_or_default() });
    }
}

/// 送到頁面的每個文字欄位（清理前 → 清理後）
pub(super) fn web_texts(raw: &FillPayload, sent: &FillPayload, raw_alts: &[String], alts: &[String]) -> Vec<SentText> {
    let mut out = vec![];
    pair(&mut out, "標題", &raw.title, &sent.title);
    pair(&mut out, "描述", &raw.html, &sent.html);
    pair(&mut out, "SEO 標題", &raw.seo_title, &sent.seo_title);
    pair(&mut out, "SEO 描述", &raw.seo_description, &sent.seo_description);
    pair(&mut out, "網址代碼", &raw.handle, &sent.handle);
    pair(&mut out, "廠商", &raw.vendor, &sent.vendor);
    pair(&mut out, "類型", &raw.product_type, &sent.product_type);
    if !raw.tags.is_empty() {
        out.push(SentText { field: "標籤".to_owned(), raw: raw.tags.join("、"), sent: sent.tags.join("、") });
    }
    for (i, (r, s)) in raw_alts.iter().zip(alts).enumerate() {
        out.push(SentText { field: format!("第 {} 張圖的替代文字", i + 1), raw: r.clone(), sent: s.clone() });
    }
    out
}

/// 網頁填寫送出前檢查；擋下回狀態列文字（全部問題一次列出）
pub(super) fn presend_web(product: &ListedProduct) -> Result<Vec<String>, String> {
    let seo_in = seo_inputs(product);
    let (raw, _) = build_fill_payload(product);
    let raw_alts: Vec<String> = (1..=product.image_urls.len()).map(|i| alt_for(product, &seo_in, i)).collect();
    let asin = crate::models::asin_from_url(&product.amazon_url);
    let (sent, alts, _) = scrub_payload::scrub_payload(raw.clone(), raw_alts.clone(), asin.as_deref());
    let texts = web_texts(&raw, &sent, &raw_alts, &alts);
    let vendor = crate::shopify::vendor_offline_blocks(product, &seo_in, &product.shopify_field_overrides);
    check(vendor, has_category(seo_in.category.as_ref()), &texts, asin.as_deref(), None).into_result()
}
