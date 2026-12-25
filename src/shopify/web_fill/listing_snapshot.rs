//! 上架欄位 P3.5：只讀線上商品的網址代碼、廠商、類別、條碼（不寫入 Shopify）。

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use super::admin_api::AdminApi;
use super::category_api::CATEGORY_LANG;
use crate::category::Category;
use crate::listing_sync::Online;

const QUERY: &str = "query($id: ID!) { product(id: $id) { id handle vendor category { id name fullName isLeaf } \
                     variants(first: 2) { nodes { barcode } } } }";

/// 解析讀回的商品；商品不存在回 None，變體不只一個（條碼對不準）回錯誤
pub(crate) fn parse_online(body: &Value, product_gid: &str) -> Result<Option<Online>> {
    let Some(p) = body.pointer("/data/product").filter(|p| !p.is_null()) else {
        if body.get("errors").is_some() {
            return Err(anyhow!("讀取 {} 失敗：{}", product_gid, body["errors"]));
        }
        return Ok(None);
    };
    let text = |v: &Value| v.as_str().unwrap_or_default().trim().to_owned();
    if text(&p["id"]) != product_gid {
        return Err(anyhow!("讀回的商品 ID {} 不是要的 {}", p["id"], product_gid));
    }
    let variants = p.pointer("/variants/nodes").and_then(Value::as_array).cloned().unwrap_or_default();
    if variants.len() != 1 {
        return Err(anyhow!("{} 有 {} 個變體，條碼要對哪一個不確定，先不同步", product_gid, variants.len()));
    }
    let category = p.get("category").filter(|c| !c.is_null()).map(|c| Category {
        id: text(&c["id"]),
        name: text(&c["name"]),
        full_name: text(&c["fullName"]),
        is_leaf: c["isLeaf"].as_bool().unwrap_or(true),
    });
    Ok(Some(Online {
        product_gid: product_gid.to_owned(),
        handle: text(&p["handle"]),
        vendor: text(&p["vendor"]),
        category,
        barcode: text(&variants[0]["barcode"]),
    }))
}

/// 逐件讀回；讀不到的商品不放進結果（由 `listing_sync::plan` 列為拒絕）
pub async fn read_online(product_gids: &[String]) -> Result<Vec<Online>> {
    let api = AdminApi::from_env().await?;
    let mut out = vec![];
    for gid in product_gids {
        let body = api.graphql_lang(QUERY, json!({ "id": gid }), Some(CATEGORY_LANG)).await?;
        out.extend(parse_online(&body, gid)?);
    }
    Ok(out)
}
