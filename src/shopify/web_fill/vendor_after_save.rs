//! 上架欄位 P4 決定 3：儲存後（以及重新上架前）讀回商店裡的廠商，用 `vendor::after_save` 核對。只讀。

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use super::admin_api::AdminApi;
use crate::vendor::after_save::{after_save, AfterSave};

pub(crate) fn parse_product_vendor(body: &Value) -> Result<String> {
    body.pointer("/data/product/vendor")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("讀不到廠商（商品不存在或回應格式不符）：{}", body))
}

impl AdminApi {
    /// 商店裡這件商品目前的廠商
    pub async fn product_vendor(&self, product_gid: &str) -> Result<String> {
        let body = self.graphql("query($id: ID!) { product(id: $id) { vendor } }", json!({ "id": product_gid })).await?;
        parse_product_vendor(&body)
    }
}

/// 讀回廠商與店名（店名讀不到用本機存的，決定 3）後核對
pub(crate) async fn store_vendor_verdict(api: &AdminApi, product_gid: &str) -> AfterSave {
    let vendor = api.product_vendor(product_gid).await.map_err(|e| format!("{:#}", e));
    let conn = crate::db::open_db(std::path::Path::new(crate::db::DB_PATH)).ok();
    let (shop, _) = crate::shopify::vendor_gate::shop_name_from(api.shop_name().await, conn.as_ref());
    after_save(vendor.as_deref().map_err(String::as_str), &shop)
}

/// 重新上架前用（只讀）：連線後核對
pub(crate) async fn store_vendor_verdict_from_env(product_gid: &str) -> AfterSave {
    match AdminApi::from_env().await {
        Ok(api) => store_vendor_verdict(&api, product_gid).await,
        Err(e) => after_save(Err(&format!("{:#}", e)), &crate::vendor::check::ShopName::Unknown),
    }
}
