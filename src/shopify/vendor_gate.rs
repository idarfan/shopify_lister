//! 廠商檢查（上架欄位修正規格 P1、P1 決定 1～3）：
//! - `vendor_gate`：開始填網頁／匯出 CSV 前，空白與固定禁止值先擋（不連線），再讀店名完整檢查；
//!   店名讀不到用上次存的，兩者都沒有只提醒；通過時記下使用者確認過的假名 → 英文名。
//! - `vendor_review`：審閱畫面（61 欄 #04）用同一份規則，店名用本機存的（不連線）。

use super::{vendor_of, web_fill};
use crate::db::vendor_store;
use crate::models::{ListedProduct, SeoInputs};
use crate::vendor::check::{check, ShopName, VendorCheck};
use crate::vendor::script::{classify, Script};
use crate::vendor::{alias_key, decide, inputs, kana_brand, Decision, VendorInputs};
use std::collections::BTreeMap;

/// 61 欄 #04「Vendor (廠商/品牌)」
const FIELD_VENDOR: usize = 4;

/// #04 廠商的取值依據與檢查結果
#[derive(Debug, Clone)]
pub struct VendorReview {
    pub vendor: String,
    pub overridden: bool,
    pub decision: Decision,
    pub inputs: VendorInputs,
    pub check: VendorCheck,
}

fn review_parts(vendor: &str, overridden: bool, description: &str, seo: &SeoInputs, shop: &ShopName) -> VendorReview {
    let inputs = inputs(&seo.vendor_sources, description);
    let decision = decide(&inputs, &seo.vendor_aliases);
    let check = check(vendor, overridden, &decision, &inputs, shop);
    VendorReview { vendor: vendor.trim().to_owned(), overridden, decision, inputs, check }
}

fn review_with(product: &ListedProduct, seo: &SeoInputs, overrides: &BTreeMap<usize, String>, shop: &ShopName) -> VendorReview {
    let vendor = vendor_of(product, seo, overrides);
    review_parts(&vendor, overrides.contains_key(&FIELD_VENDOR), &product.description_text, seo, shop)
}

fn open_local() -> Option<rusqlite::Connection> {
    crate::db::open_db(std::path::Path::new(crate::db::DB_PATH)).ok()
}

/// 審閱畫面用（61 欄 #04 的值已算好）：店名用本機存的，不連線（沒有就是「尚未核對」）
pub fn vendor_review(vendor: &str, overridden: bool, description: &str, seo: &SeoInputs) -> VendorReview {
    let shop = open_local()
        .and_then(|c| vendor_store::cached_shop_name(&c))
        .map(ShopName::Cached)
        .unwrap_or(ShopName::Unknown);
    review_parts(vendor, overridden, description, seo, &shop)
}

/// 決定 3：API 讀到就存；讀不到用上次存的；都沒有是 Unknown
async fn resolve_shop_name() -> ShopName {
    match web_fill::current_shop_name().await {
        Ok(name) => {
            if let Some(conn) = open_local() {
                let _ = vendor_store::save_shop_name(&conn, &name);
            }
            ShopName::Fresh(name)
        }
        Err(_) => open_local()
            .and_then(|c| vendor_store::cached_shop_name(&c))
            .map(ShopName::Cached)
            .unwrap_or(ShopName::Unknown),
    }
}

/// 規則 5：原文品牌只有假名、送出的廠商是英文 → 這組對應算使用者確認過，記下來
pub(crate) fn alias_to_remember(inp: &VendorInputs, vendor: &str) -> Option<(String, String)> {
    let kana = kana_brand(inp)?;
    (classify(vendor) == Script::Latin).then(|| (alias_key(&kana), vendor.trim().to_owned()))
}

/// 開始填網頁／匯出 CSV 前的廠商檢查。不通過回狀態列文字；通過回提醒（可能是空的）。
pub(crate) async fn vendor_gate(
    product: &ListedProduct,
    seo: &SeoInputs,
    overrides: &BTreeMap<usize, String>,
) -> Result<Vec<String>, String> {
    // 第一輪不連線：空白、固定禁止值、型號、未確認的混合名稱
    let first = review_with(product, seo, overrides, &ShopName::Skip);
    if let Some(msg) = first.check.block_message() {
        return Err(msg);
    }
    let full = review_with(product, seo, overrides, &resolve_shop_name().await);
    if let Some(msg) = full.check.block_message() {
        return Err(msg);
    }
    if let (Some((kana, english)), Some(conn)) = (alias_to_remember(&full.inputs, &full.vendor), open_local()) {
        let _ = vendor_store::save_vendor_alias(&conn, &kana, &english);
    }
    Ok(full.check.warnings)
}

#[cfg(test)]
#[path = "vendor_gate_tests.rs"]
mod tests;
