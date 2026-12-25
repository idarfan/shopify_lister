//! 廠商檢查（上架欄位修正規格 P1、P1 決定 1～3）：
//! - `vendor_gate`：開始填網頁／匯出 CSV 前，空白與固定禁止值先擋（不連線），再讀店名完整檢查；
//!   店名讀不到用上次存的，兩者都沒有只提醒；通過時記下使用者確認過（#04 手動選或填）的
//!   假名 → 英文名；店名或對照存不進本機時加一條提醒（不擋送出）。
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

/// 本機資料庫打不開時的原因（提醒用）
const NO_LOCAL_DB: &str = "打不開本機資料庫";

/// 決定 3 的串接（API 結果與本機連線由呼叫端給，測試可注入失敗）：
/// API 讀到 → 存進本機、Fresh；讀不到 → 上次存的（Cached）；都沒有 → Unknown。
/// 第二個值：讀到了但存不進本機時的提醒（不擋送出，這次已用讀到的店名比對）
pub(crate) fn shop_name_from(api: anyhow::Result<String>, conn: Option<&rusqlite::Connection>) -> (ShopName, Option<String>) {
    match api {
        Ok(name) => {
            let saved = match conn {
                Some(c) => vendor_store::save_shop_name(c, &name).map_err(|e| format!("{:#}", e)),
                None => Err(NO_LOCAL_DB.to_owned()),
            };
            let note = saved
                .err()
                .map(|e| format!("店名沒存進本機（{}）：下次讀不到店名時，廠商檢查會變成「尚未核對」", e));
            (ShopName::Fresh(name), note)
        }
        Err(_) => {
            let shop = conn.and_then(vendor_store::cached_shop_name).map(ShopName::Cached).unwrap_or(ShopName::Unknown);
            (shop, None)
        }
    }
}

/// 規則 5：原文品牌只有假名、#04 是使用者自己選或自己填（有手動值）的英文名 → 算使用者確認過，記下來。
/// 沿用自動帶入的值（例如譯文的英文名）不算確認，不存；這類商品下次照樣會從譯文帶出英文名。
pub(crate) fn alias_to_remember(inp: &VendorInputs, vendor: &str, overridden: bool) -> Option<(String, String)> {
    if !overridden {
        return None;
    }
    let kana = kana_brand(inp)?;
    (classify(vendor) == Script::Latin).then(|| (alias_key(&kana), vendor.trim().to_owned()))
}

/// 存假名 → 英文對照；存不進去回提醒（不擋送出）
pub(crate) fn save_alias_note(conn: Option<&rusqlite::Connection>, kana_key: &str, english: &str) -> Option<String> {
    let saved = match conn {
        Some(c) => vendor_store::save_vendor_alias(c, kana_key, english).map_err(|e| format!("{:#}", e)),
        None => Err(NO_LOCAL_DB.to_owned()),
    };
    saved
        .err()
        .map(|e| format!("品牌英文名「{}」沒存進本機（{}）：下次同一個假名品牌不會自動帶出這個英文名", english, e))
}

/// P4 送出前檢查用：不連線那一輪的擋下原因（空白、固定禁止值、型號、未確認的混合名稱），各自標上欄位
pub(crate) fn vendor_offline_blocks(product: &ListedProduct, seo: &SeoInputs, overrides: &BTreeMap<usize, String>) -> Vec<String> {
    let first = review_with(product, seo, overrides, &ShopName::Skip);
    let hint = first.check.suggest.as_ref().map(|s| format!("（建議：{}）", s)).unwrap_or_default();
    first.check.blocks.iter().map(|b| format!("廠商（61 欄 #04）：{}{}", b, hint)).collect()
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
    let conn = open_local();
    let (shop, shop_note) = shop_name_from(web_fill::current_shop_name().await, conn.as_ref());
    let full = review_with(product, seo, overrides, &shop);
    if let Some(msg) = full.check.block_message() {
        return Err(msg);
    }
    let alias_note = alias_to_remember(&full.inputs, &full.vendor, full.overridden)
        .and_then(|(kana, english)| save_alias_note(conn.as_ref(), &kana, &english));
    Ok(full.check.warnings.into_iter().chain(shop_note).chain(alias_note).collect())
}

#[cfg(test)]
#[path = "vendor_gate_tests.rs"]
mod tests;
