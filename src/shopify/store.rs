//! 商店設定檔（JSON，放在 products.db 同一個資料夾的 `shopify_config.json`，不進版控）。
//! 商店代號＝後台網址 `https://admin.shopify.com/store/<商店代號>/` 的那一段；原本寫死在程式裡，公開原始碼前改成設定檔（使用者裁示）。
//! 沒有檔案時寫出一份空白範本，並回報要填哪個欄位；代號只允許英數與「-」。

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const STORE_CONFIG_FILE: &str = "shopify_config.json";

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct StoreConfig {
    /// 後台網址 admin.shopify.com/store/<這一段>/
    #[serde(default)]
    pub store_handle: String,
}

fn valid_handle(h: &str) -> bool {
    !h.is_empty() && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// 設定檔內容 → 商品列表網址
pub fn products_url_from(json: &str) -> Result<String> {
    let config: StoreConfig = serde_json::from_str(json).context("shopify_config.json 不是有效的 JSON")?;
    let handle = config.store_handle.trim();
    if !valid_handle(handle) {
        return Err(anyhow!(
            "請在 {} 的 store_handle 填入商店代號（Shopify 後台網址 admin.shopify.com/store/<商店代號>/ 的那一段，只能有英數與 -）",
            STORE_CONFIG_FILE
        ));
    }
    Ok(format!("https://admin.shopify.com/store/{}/products", handle))
}

/// 讀 dir 底下的設定檔；沒有就寫出空白範本並回報要填寫
pub fn products_url_in(dir: &Path) -> Result<String> {
    let path = dir.join(STORE_CONFIG_FILE);
    if !path.exists() {
        let template = serde_json::to_string_pretty(&StoreConfig::default()).context("產生設定檔範本失敗")?;
        std::fs::write(&path, template).with_context(|| format!("寫出 {} 失敗", path.display()))?;
    }
    let json = std::fs::read_to_string(&path).with_context(|| format!("讀不到 {}", path.display()))?;
    products_url_from(&json)
}

/// 目前資料夾（products.db 所在處）的商品列表網址
pub fn store_products_url() -> Result<String> {
    products_url_in(Path::new("."))
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
