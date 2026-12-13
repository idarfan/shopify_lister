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
    /// GA4 資源 ID（純數字，GA4 管理 → 資源設定看得到；選填）。
    /// 填了「訪客分析」分頁的 GA4 連結會直達該資源，沒填只開 GA4 首頁。
    /// 這不是金鑰；日後若接 GA4 Data API，OAuth 憑證也只存本機設定檔、不內建。
    #[serde(default)]
    pub ga4_property_id: String,
    /// Search Console 資源（例 `https://<商店代號>.myshopify.com/`；選填，
    /// 空白時由 store_handle 推導）。
    #[serde(default)]
    pub search_console_site: String,
}

fn valid_handle(h: &str) -> bool {
    !h.is_empty() && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// 設定檔內容 → 設定（商店代號不合法就回報要填哪個欄位）
pub fn config_from(json: &str) -> Result<StoreConfig> {
    let mut config: StoreConfig =
        serde_json::from_str(json).context("shopify_config.json 不是有效的 JSON")?;
    config.store_handle = config.store_handle.trim().to_owned();
    config.ga4_property_id = config.ga4_property_id.trim().to_owned();
    config.search_console_site = config.search_console_site.trim().to_owned();
    if !valid_handle(&config.store_handle) {
        return Err(anyhow!(
            "請在 {} 的 store_handle 填入商店代號（Shopify 後台網址 admin.shopify.com/store/<商店代號>/ 的那一段，只能有英數與 -）",
            STORE_CONFIG_FILE
        ));
    }
    Ok(config)
}

/// 設定檔內容 → 商品列表網址（測試用；正式路徑走 config_in）
#[cfg(test)]
pub fn products_url_from(json: &str) -> Result<String> {
    let config = config_from(json)?;
    Ok(format!("https://admin.shopify.com/store/{}/products", config.store_handle))
}

/// 讀 dir 底下的設定檔；沒有就寫出空白範本並回報要填寫
pub fn config_in(dir: &Path) -> Result<StoreConfig> {
    let path = dir.join(STORE_CONFIG_FILE);
    if !path.exists() {
        let template = serde_json::to_string_pretty(&StoreConfig::default()).context("產生設定檔範本失敗")?;
        std::fs::write(&path, template).with_context(|| format!("寫出 {} 失敗", path.display()))?;
    }
    let json = std::fs::read_to_string(&path).with_context(|| format!("讀不到 {}", path.display()))?;
    config_from(&json)
}

/// 讀 dir 底下的設定檔 → 商品列表網址
pub fn products_url_in(dir: &Path) -> Result<String> {
    let config = config_in(dir)?;
    Ok(format!("https://admin.shopify.com/store/{}/products", config.store_handle))
}

/// 目前資料夾（products.db 所在處）的商店設定
pub fn store_config() -> Result<StoreConfig> {
    config_in(Path::new("."))
}

/// 目前資料夾（products.db 所在處）的商品列表網址
pub fn store_products_url() -> Result<String> {
    products_url_in(Path::new("."))
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
