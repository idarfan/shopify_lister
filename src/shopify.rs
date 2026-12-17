use crate::models::{build_shopify_61_fields_with_seo, build_shopify_official_csv_with_seo, ListedProduct};
use anyhow::{Context, Result};
use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::target::CreateTargetParams;
use chrono::Local;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;
use tokio::fs;
use tokio::time::timeout;

// 商店代號從設定檔 shopify_config.json 讀（公開原始碼前從程式裡拿掉）
mod store;
pub use store::{store_config, StoreConfig};
pub(crate) use store::store_products_url;

// web-fill：直接開 Shopify 新增商品頁填寫（SPEC-web-fill.md）。對外只提供下列項目（使用者裁示 6）。
mod web_fill;
pub use web_fill::{
    cleanup_pending_on_startup, fill_new_product_page, pending_cleanup_count, FillProgress,
};

/// CSV／重新上架用的 SEO 與覆寫值：存下來的網址代碼放進 #01（使用者 2026-12-17 裁示，避免變成重複商品）
fn csv_inputs(product: &ListedProduct) -> (crate::models::SeoInputs, BTreeMap<usize, String>) {
    use crate::db::listed_handle_store::{listed_handle, overrides_with_stored_handle};
    let conn = crate::db::open_db(std::path::Path::new(crate::db::DB_PATH));
    let seo = conn
        .as_ref()
        .map(|c| crate::db::product_seo_store::seo_inputs(c, &product.amazon_url, &product.image_urls))
        .unwrap_or_default();
    let stored = conn.as_ref().ok().and_then(|c| listed_handle(c, &product.id).ok().flatten());
    (seo, overrides_with_stored_handle(&product.shopify_field_overrides, stored.as_deref()))
}

fn handle_of(product: &ListedProduct, seo: &crate::models::SeoInputs, overrides: &BTreeMap<usize, String>) -> String {
    build_shopify_61_fields_with_seo(
        &product.title,
        &product.description_text,
        product.final_price_twd,
        product.weight_kg,
        &product.image_urls,
        &product.amazon_url,
        overrides,
        seo,
    )
    .into_iter()
    .find(|r| r.index == 1)
    .map(|r| r.value)
    .unwrap_or_else(|| "jp-item".to_owned())
}

/// 重新上架用哪個網址代碼：使用者覆寫 #01 → 存下來的 → 都沒有就擋（不重算，避免變成重複商品）
pub(crate) fn relist_handle(stored: Option<&str>, overrides: &BTreeMap<usize, String>) -> std::result::Result<String, String> {
    let user = overrides.get(&crate::db::listed_handle_store::FIELD_HANDLE).map(|v| v.trim()).filter(|v| !v.is_empty());
    match user.or(stored.map(str::trim).filter(|v| !v.is_empty())) {
        Some(h) => Ok(h.to_owned()),
        None => Err("❌ 這件商品沒有存網址代碼，先不匯出（重算的網址代碼可能和商店不同，匯入會變成重複商品）。\
                     請到 61 欄 #01 填上商店裡這件商品的網址代碼（商品網址 /products/ 後面那段），再按重新上架。"
            .to_owned()),
    }
}

/// 商店裡要找得到這個網址代碼的商品才匯出；回傳狀態列補充說明
pub(crate) fn relist_lookup_verdict(handle: &str, status: Option<&str>) -> std::result::Result<String, String> {
    let label = match status {
        None => {
            return Err(format!(
                "❌ 商店裡找不到網址代碼「{}」的商品，先不匯出（匯入會變成新商品）。\
                 如果這件已從商店刪除，請改用「建立」；如果在 Shopify 改過網址代碼，請在 61 欄 #01 填商店裡現在的網址代碼。",
                handle
            ))
        }
        Some("ACTIVE") => "上架中",
        Some("DRAFT") => "草稿",
        Some("ARCHIVED") => "封存",
        Some(other) => other,
    };
    Ok(format!("（已核對：商店裡有這件商品，網址代碼 {}，目前{}）", handle, label))
}

/// 重新上架前檢查（S2 r1 問題 1、質詢 3）：決定網址代碼並到商店核對；不通過就不匯出
pub async fn check_relist_target(product: &ListedProduct) -> std::result::Result<String, String> {
    let stored = crate::db::open_db(std::path::Path::new(crate::db::DB_PATH))
        .ok()
        .and_then(|c| crate::db::listed_handle_store::listed_handle(&c, &product.id).ok().flatten());
    let handle = relist_handle(stored.as_deref(), &product.shopify_field_overrides)?;
    let status = web_fill::store_product_status(&handle)
        .await
        .map_err(|e| format!("❌ 連不上商店核對網址代碼，先不匯出（避免變成重複商品）：{:#}", e))?;
    relist_lookup_verdict(&handle, status.as_deref())
}

/// 建立（網頁填寫或匯出 CSV）後記下這件商品的網址代碼；已經存過就不換。回傳存下（或原本）的網址代碼
pub fn remember_listed_handle(product: &ListedProduct) -> Result<String> {
    let (seo, overrides) = csv_inputs(product);
    let handle = handle_of(product, &seo, &overrides);
    let conn = crate::db::open_db(std::path::Path::new(crate::db::DB_PATH))?;
    crate::db::listed_handle_store::remember_handle_if_missing(&conn, &product.id, &handle)?;
    Ok(crate::db::listed_handle_store::listed_handle(&conn, &product.id)?.unwrap_or(handle))
}

/// 產生 Shopify 官方標準商品匯入 CSV（內含全部高畫質圖片網址與 61 欄資料），並開啟產品頁面方便直接按「匯入」
pub async fn export_shopify_csv_and_open_import(
    browser_opt: Option<&Browser>,
    product: &ListedProduct,
) -> Result<PathBuf> {
    let title = product.title.as_str();
    let export_dir = PathBuf::from("shopify_csv_exports");
    if !export_dir.exists() {
        fs::create_dir_all(&export_dir)
            .await
            .context("建立 shopify_csv_exports 資料夾失敗")?;
    }

    let (seo, overrides) = csv_inputs(product);
    let handle = handle_of(product, &seo, &overrides);
    let ts = Local::now().format("%Y%m%d_%H%M%S");
    let file_name = format!("{}_{}.csv", handle, ts);
    let file_path = export_dir.join(&file_name);

    let csv_content = build_shopify_official_csv_with_seo(
        title,
        &product.description_text,
        product.final_price_twd,
        product.weight_kg,
        &product.image_urls,
        &product.amazon_url,
        &overrides,
        &seo,
    );

    fs::write(&file_path, csv_content.as_bytes())
        .await
        .context("寫入 Shopify CSV 檔案失敗")?;

    let abs_path = std::fs::canonicalize(&file_path).unwrap_or(file_path);

    // 若 9222 Chrome 已連線，自動開啟 Shopify 後台產品列表頁（右上角即有「匯入」按鈕）
    // 設定檔沒填商店代號就不開（CSV 照樣產生）
    if let (Some(browser), Ok(url)) = (browser_opt, store_products_url()) {
        let _ = timeout(
            Duration::from_secs(8),
            browser.new_page(CreateTargetParams::new(url)),
        )
        .await;
    }

    Ok(abs_path)
}

#[cfg(test)]
#[path = "shopify/relist_tests.rs"]
mod relist_tests;
