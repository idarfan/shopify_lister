//! 網頁填寫送出前去掉進貨來源（上架欄位 P3 決定 3）：標題、描述、SEO、廠商、類型、標籤、handle、圖片 alt。
//! 本機文字不改；刪了什麼由 `SCRUB_FIELD` 那一行列在填寫結果。

use super::{FieldFillResult, FillPayload};
use crate::models::source_free_handle;
use crate::source_scrub::scrub;

/// 填寫結果裡「刪了哪些來源字樣」那一行的欄位名
pub(super) const SCRUB_FIELD: &str = "來源字樣";

/// 收集刪掉的項目（同一個只列一次）
#[derive(Default)]
struct Removed(Vec<String>);

impl Removed {
    fn text(&mut self, value: &str, asin: Option<&str>) -> String {
        let s = scrub(value, asin);
        for r in s.removed {
            if !self.0.contains(&r) {
                self.0.push(r);
            }
        }
        s.text
    }

    fn opt(&mut self, value: Option<String>, asin: Option<&str>) -> Option<String> {
        value.map(|v| self.text(&v, asin)).filter(|v| !v.trim().is_empty())
    }
}

/// 去掉來源後的 payload 與圖片 alt；有刪東西就多回一行說明（ok＝true，不算失敗）
pub(super) fn scrub_payload(
    payload: FillPayload,
    alts: Vec<String>,
    asin: Option<&str>,
) -> (FillPayload, Vec<String>, Option<FieldFillResult>) {
    let mut removed = Removed::default();
    let handle = payload.handle.map(|h| {
        let clean = source_free_handle(&h, asin);
        if clean != h {
            removed.0.push("網址代碼裡的編號".to_owned());
        }
        clean
    });
    let tags: Vec<String> = payload
        .tags
        .iter()
        .map(|t| removed.text(t, asin))
        .filter(|t| !t.trim().is_empty())
        .collect();
    let clean = FillPayload {
        title: removed.opt(payload.title, asin),
        html: removed.opt(payload.html, asin),
        seo_title: removed.opt(payload.seo_title, asin),
        seo_description: removed.opt(payload.seo_description, asin),
        vendor: removed.opt(payload.vendor, asin),
        product_type: removed.opt(payload.product_type, asin),
        handle,
        tags,
        ..payload
    };
    let alts = alts.iter().map(|a| removed.text(a, asin)).collect();
    let note = (!removed.0.is_empty()).then(|| FieldFillResult {
        field: SCRUB_FIELD.to_owned(),
        ok: true,
        detail: format!("送到 Shopify 前已刪掉：{}（本機資料沒改）", removed.0.join("、")),
    });
    (clean, alts, note)
}

#[cfg(test)]
#[path = "scrub_payload_tests.rs"]
mod tests;
