//! 上架欄位 P3.5：把後台手動改過的商品，以線上為準同步回本機紀錄（只讀 Shopify，不寫入）。
//!
//! - 對應：用 Shopify 商品 ID；本機還沒存 ID 的，用來源編號（ASIN）找本機紀錄後補上。
//! - 安全檢查：本機已存的 ID 與目標不同、本機網址代碼既不是線上代碼也不是「線上代碼-編號」、
//!   同一來源有多筆本機紀錄 → 拒絕，不動那件。
//! - 本機沒有紀錄 → 略過並列出，不新建。
//! - 這裡只算出變更清單；寫入在 `db::listing_sync_store::apply`。

use std::collections::BTreeMap;

use crate::category::Category;

/// 廠商、條碼在本機手動欄位（field_overrides）的欄號
pub const VENDOR_FIELD: usize = 4;
pub const BARCODE_FIELD: usize = 29;

/// 要同步的一件：Shopify 商品 ID 與它的來源編號
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub product_gid: String,
    pub asin: String,
}

/// Admin API 讀回的線上現況
#[derive(Debug, Clone, PartialEq)]
pub struct Online {
    pub product_gid: String,
    pub handle: String,
    pub vendor: String,
    pub category: Option<Category>,
    /// 沒有條碼為空字串
    pub barcode: String,
}

/// 本機一件商品的相關紀錄
#[derive(Debug, Clone, PartialEq)]
pub struct LocalRow {
    pub listed_id: String,
    pub amazon_url: String,
    pub shopify_handle: Option<String>,
    pub shopify_product_id: Option<String>,
    pub overrides: BTreeMap<usize, String>,
    /// 翻譯／SEO／類別表用的鍵（標準化商品網址）
    pub product_key: String,
    pub category: Option<Category>,
    /// product_seo 已有的列才有值
    pub handle_keywords: Option<String>,
}

/// 一筆要寫進本機的值
#[derive(Debug, Clone, PartialEq)]
pub enum Write {
    ProductId(String),
    Handle(String),
    /// 寫進手動欄位；空字串＝拿掉該欄
    Override(usize, String),
    Category(Category),
    HandleKeywords(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub listed_id: String,
    pub product_key: String,
    pub label: &'static str,
    pub old: String,
    pub new: String,
    pub write: Write,
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub changes: Vec<Change>,
    /// 本機沒有紀錄、略過的商品
    pub skipped: Vec<String>,
    /// 對不上、拒絕同步的商品（原因）
    pub refused: Vec<String>,
}

fn shown(v: Option<&str>) -> String {
    match v.map(str::trim) {
        Some(s) if !s.is_empty() => s.to_owned(),
        _ => "（空白）".to_owned(),
    }
}

fn blank(v: Option<&String>) -> bool {
    v.map(|s| s.trim().is_empty()).unwrap_or(true)
}

/// 找出目標對應的本機紀錄；對不上時回拒絕原因
fn match_local<'a>(target: &Target, rows: &'a [LocalRow]) -> Result<Option<&'a LocalRow>, String> {
    let found: Vec<&LocalRow> = rows
        .iter()
        .filter(|r| {
            crate::models::asin_from_url(&r.amazon_url).is_some_and(|a| a.eq_ignore_ascii_case(&target.asin))
        })
        .collect();
    match found.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(one)),
        many => Err(format!("{}：本機有 {} 筆同來源（{}）的紀錄，不知道要同步哪一筆", target.product_gid, many.len(), target.asin)),
    }
}

/// 本機已存的 ID 與網址代碼要對得上線上這件，才同步
fn check_identity(target: &Target, local: &LocalRow, online: &Online) -> Result<(), String> {
    if let Some(id) = local.shopify_product_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if id != target.product_gid {
            return Err(format!("{}：本機紀錄 {} 已存別的商品 ID {}", target.product_gid, local.listed_id, id));
        }
    }
    if let Some(h) = local.shopify_handle.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let with_code = format!("{}-{}", online.handle, target.asin.to_ascii_lowercase());
        if h != online.handle && h != with_code {
            return Err(format!(
                "{}：本機網址代碼 {} 既不是線上的 {}，也不是 {}，可能不是同一件",
                target.product_gid, h, online.handle, with_code
            ));
        }
    }
    Ok(())
}

fn text_changes(target: &Target, local: &LocalRow, online: &Online) -> Vec<Change> {
    let mk = |label, old: Option<&str>, new: &str, write| Change {
        listed_id: local.listed_id.clone(),
        product_key: local.product_key.clone(),
        label,
        old: shown(old),
        new: shown(Some(new)),
        write,
    };
    let mut out = vec![];
    if local.shopify_product_id.as_deref().map(str::trim) != Some(target.product_gid.as_str()) {
        out.push(mk("商品 ID", local.shopify_product_id.as_deref(), &target.product_gid, Write::ProductId(target.product_gid.clone())));
    }
    if local.shopify_handle.as_deref().map(str::trim) != Some(online.handle.as_str()) {
        out.push(mk("網址代碼", local.shopify_handle.as_deref(), &online.handle, Write::Handle(online.handle.clone())));
    }
    for (label, field, value) in [("廠商 #04", VENDOR_FIELD, &online.vendor), ("條碼 #29", BARCODE_FIELD, &online.barcode)] {
        let old = local.overrides.get(&field);
        let same = if value.trim().is_empty() { blank(old) } else { old.map(|s| s.trim()) == Some(value.trim()) };
        if !same {
            out.push(mk(label, old.map(String::as_str), value, Write::Override(field, value.trim().to_owned())));
        }
    }
    if let Some(kw) = local.handle_keywords.as_deref() {
        if kw.trim() != online.handle {
            out.push(mk("網址關鍵字", Some(kw), &online.handle, Write::HandleKeywords(online.handle.clone())));
        }
    }
    out
}

fn category_change(local: &LocalRow, online: &Online) -> Option<Change> {
    let cat = online.category.as_ref()?;
    if local.category.as_ref().map(|c| c.id.as_str()) == Some(cat.id.as_str()) {
        return None;
    }
    Some(Change {
        listed_id: local.listed_id.clone(),
        product_key: local.product_key.clone(),
        label: "類別",
        old: shown(local.category.as_ref().map(|c| c.full_name.as_str())),
        new: cat.full_name.clone(),
        write: Write::Category(cat.clone()),
    })
}

/// 算出要寫進本機的變更；`online` 缺某件（線上讀不到）時拒絕那件
pub fn plan(targets: &[Target], online: &[Online], rows: &[LocalRow]) -> Plan {
    let mut out = Plan::default();
    for t in targets {
        let Some(on) = online.iter().find(|o| o.product_gid == t.product_gid) else {
            out.refused.push(format!("{}：線上讀不到這件商品", t.product_gid));
            continue;
        };
        let local = match match_local(t, rows) {
            Ok(Some(l)) => l,
            Ok(None) => {
                out.skipped.push(format!("{}（{}，{}）：本機沒有紀錄，略過", t.product_gid, t.asin, on.handle));
                continue;
            }
            Err(why) => {
                out.refused.push(why);
                continue;
            }
        };
        if let Err(why) = check_identity(t, local, on) {
            out.refused.push(why);
            continue;
        }
        out.changes.extend(text_changes(t, local, on));
        out.changes.extend(category_change(local, on));
    }
    out
}

/// 解析命令列的 `商品ID=ASIN`（商品 ID 可給數字或完整 GID）
pub fn parse_target(arg: &str) -> Result<Target, String> {
    let (id, asin) = arg.split_once('=').ok_or_else(|| format!("格式要是 商品ID=ASIN：{}", arg))?;
    let id = id.trim();
    let num = id.strip_prefix("gid://shopify/Product/").unwrap_or(id);
    if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("商品 ID 要是數字：{}", id));
    }
    let asin = asin.trim().to_ascii_uppercase();
    if asin.len() != 10 || !asin.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(format!("來源編號要是 10 碼英數字：{}", asin));
    }
    Ok(Target { product_gid: format!("gid://shopify/Product/{}", num), asin })
}

#[cfg(test)]
#[path = "listing_sync_tests.rs"]
mod tests;
