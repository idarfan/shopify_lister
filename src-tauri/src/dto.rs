//! 前端與 Rust 之間傳的資料形狀（JSON）。核心型別不動，這裡只做轉換。

use serde::{Deserialize, Serialize};
use shopify_lister::models::ListedProduct;
use shopify_lister::ui_logic::scrape_guard::ProductSnapshot;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// 本機相對路徑（相對於工作目錄）→ 絕對路徑字串（前端 convertFileSrc 用）
pub fn abs_path(path: &str) -> String {
    let abs = std::env::current_dir()
        .map(|d| d.join(path))
        .unwrap_or_else(|_| PathBuf::from(path));
    abs.to_string_lossy().into_owned()
}

/// 已上架商品（前端卡片與載入編輯器用；欄位與 ListedProduct 相同）
pub fn listed_json(item: &ListedProduct) -> serde_json::Value {
    serde_json::to_value(item).unwrap_or(serde_json::Value::Null)
}

pub fn listed_list_json(items: &[ListedProduct]) -> serde_json::Value {
    serde_json::Value::Array(items.iter().map(listed_json).collect())
}

/// 未存修改判斷用的商品快照（前端持有，判斷在 Rust 的 ui_logic）
#[derive(Debug, Clone, Deserialize)]
pub struct SnapshotDto {
    pub title: String,
    pub description: String,
    pub price_jpy: f64,
    pub weight_kg: f64,
    pub image_urls: Vec<String>,
    #[serde(default)]
    pub overrides: BTreeMap<usize, String>,
}

impl From<&SnapshotDto> for ProductSnapshot {
    fn from(d: &SnapshotDto) -> Self {
        ProductSnapshot::new(
            &d.title,
            &d.description,
            d.price_jpy,
            d.weight_kg,
            d.image_urls.clone(),
            d.overrides.clone(),
        )
    }
}

/// 翻譯按鍵外觀（ui_logic::translate_state::ButtonLook）
#[derive(Debug, Serialize)]
pub struct ButtonLookDto {
    pub label: String,
    pub rgb: [u8; 3],
}

impl From<shopify_lister::ui_logic::translate_state::ButtonLook> for ButtonLookDto {
    fn from(b: shopify_lister::ui_logic::translate_state::ButtonLook) -> Self {
        Self { label: b.label, rgb: [b.rgb.0, b.rgb.1, b.rgb.2] }
    }
}
