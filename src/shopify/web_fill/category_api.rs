//! P2 類別的 Admin API（GraphQL `2026-10`）：搜尋標準分類、寫入商品類別、讀回確認。
//! 搜尋帶 `Accept-Language: zh-TW`（實測回傳繁中名稱與路徑，可用中文搜尋）；寫入只送 `category`，其他欄位都不動。

use super::admin_api::AdminApi;
use crate::category::{is_valid_gid, Category};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};

/// 類別名稱的語言（使用者 2026-12-24 決定）
pub const CATEGORY_LANG: &str = "zh-TW";
/// 一個詞最多拿幾筆
pub const SEARCH_LIMIT: u32 = 10;

impl AdminApi {
    /// 搜尋標準分類（只讀，不需額外權限）
    pub async fn search_categories(&self, term: &str) -> Result<Vec<Category>> {
        let q = "query($s: String!, $n: Int!) { taxonomy { categories(first: $n, search: $s) { nodes { id name fullName isLeaf } } } }";
        let body = self.graphql_lang(q, json!({ "s": term, "n": SEARCH_LIMIT }), Some(CATEGORY_LANG)).await?;
        parse_categories(&body)
    }

    /// 寫入商品類別（productUpdate 只帶 id 與 category，write_products）；回傳 Shopify 回的類別 ID
    pub async fn set_product_category(&self, product_gid: &str, category_gid: &str) -> Result<String> {
        if !is_valid_gid(category_gid) {
            return Err(anyhow!("類別 ID 格式不對，不寫入：{}", category_gid));
        }
        let q = "mutation($p: ProductUpdateInput!) { productUpdate(product: $p) { product { id category { id } } userErrors { field message } } }";
        let body = self.graphql(q, json!({ "p": { "id": product_gid, "category": category_gid } })).await?;
        parse_set_category(&body, product_gid)
    }

    /// 讀回商品目前的類別 ID；沒有類別回 None
    pub async fn product_category(&self, product_gid: &str) -> Result<Option<String>> {
        let q = "query($id: ID!) { product(id: $id) { category { id } } }";
        let body = self.graphql(q, json!({ "id": product_gid })).await?;
        parse_product_category(&body)
    }

    /// 讀回商品狀態（ACTIVE／DRAFT／ARCHIVED／UNLISTED）
    pub async fn product_status(&self, product_gid: &str) -> Result<String> {
        let body = self.graphql("query($id: ID!) { product(id: $id) { status } }", json!({ "id": product_gid })).await?;
        body.pointer("/data/product/status")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("讀不到商品狀態（商品不存在或回應格式不符）：{}", body))
    }

    /// P2 審查 r1 質詢 2：頁面狀態沒改成草稿時，存好後改回草稿（只帶 id 與 status）
    pub async fn set_product_draft(&self, product_gid: &str) -> Result<()> {
        let q = "mutation($p: ProductUpdateInput!) { productUpdate(product: $p) { product { id status } userErrors { field message } } }";
        let body = self.graphql(q, json!({ "p": { "id": product_gid, "status": "DRAFT" } })).await?;
        parse_set_draft(&body, product_gid)
    }
}

/// 改回草稿的回應：有 userErrors、改到別件、或回傳狀態不是 DRAFT 都算失敗
pub(crate) fn parse_set_draft(body: &Value, product_gid: &str) -> Result<()> {
    let errors: Vec<&str> = body
        .pointer("/data/productUpdate/userErrors")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|e| e["message"].as_str()).collect())
        .unwrap_or_default();
    if !errors.is_empty() {
        return Err(anyhow!("Shopify 拒絕改成草稿：{}", errors.join("；")));
    }
    let p = body.pointer("/data/productUpdate/product");
    match p.map(|p| (p["id"].as_str(), p["status"].as_str())) {
        Some((Some(id), Some("DRAFT"))) if id == product_gid => Ok(()),
        _ => Err(anyhow!("改成草稿沒有成功（回應：{}）", body)),
    }
}

/// 搜尋結果；格式不符報錯（不可當成查到 0 筆）
pub(crate) fn parse_categories(body: &Value) -> Result<Vec<Category>> {
    let nodes = body
        .pointer("/data/taxonomy/categories/nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("類別查詢回應格式不符：{}", body))?;
    nodes
        .iter()
        .map(|n| {
            let text = |k: &str| n[k].as_str().map(str::to_owned);
            match (text("id"), text("name"), text("fullName"), n["isLeaf"].as_bool()) {
                (Some(id), Some(name), Some(full_name), Some(is_leaf)) if is_valid_gid(&id) => {
                    Ok(Category { id, name, full_name, is_leaf })
                }
                _ => Err(anyhow!("類別資料缺欄位或 ID 不對：{}", n)),
            }
        })
        .collect()
}

/// 寫入類別的回應：有 userErrors、改到別件、沒回類別都算失敗
pub(crate) fn parse_set_category(body: &Value, product_gid: &str) -> Result<String> {
    let errors: Vec<&str> = body
        .pointer("/data/productUpdate/userErrors")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|e| e["message"].as_str()).collect())
        .unwrap_or_default();
    if !errors.is_empty() {
        return Err(anyhow!("Shopify 拒絕寫入類別：{}", errors.join("；")));
    }
    let p = body.pointer("/data/productUpdate/product").filter(|p| !p.is_null());
    match p.map(|p| (p["id"].as_str(), p.pointer("/category/id").and_then(Value::as_str))) {
        Some((Some(id), Some(cat))) if id == product_gid => Ok(cat.to_owned()),
        _ => Err(anyhow!("寫入類別沒有成功（回應：{}）", body)),
    }
}

/// 讀回類別：商品不存在或格式不符報錯；類別是 null 回 None
pub(crate) fn parse_product_category(body: &Value) -> Result<Option<String>> {
    let p = body
        .pointer("/data/product")
        .filter(|p| !p.is_null())
        .ok_or_else(|| anyhow!("讀不到商品（商品不存在或回應格式不符）：{}", body))?;
    match p.get("category") {
        Some(Value::Null) => Ok(None),
        Some(c) => c["id"].as_str().map(|s| Some(s.to_owned())).ok_or_else(|| anyhow!("類別回應格式不符：{}", body)),
        None => Err(anyhow!("類別回應格式不符：{}", body)),
    }
}

#[cfg(test)]
#[path = "category_api_tests.rs"]
mod tests;
