use crate::models::{build_shopify_61_fields_with_seo, build_shopify_official_csv_with_seo, ListedProduct};
use anyhow::{Context, Result};
use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::target::CreateTargetParams;
use chrono::Local;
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

    let seo = crate::db::open_db(std::path::Path::new(crate::db::DB_PATH))
        .map(|conn| crate::db::product_seo_store::seo_inputs(&conn, &product.amazon_url, &product.image_urls))
        .unwrap_or_default();
    let handle = build_shopify_61_fields_with_seo(
        title,
        &product.description_text,
        product.final_price_twd,
        product.weight_kg,
        &product.image_urls,
        &product.amazon_url,
        &product.shopify_field_overrides,
        &seo,
    )
    .into_iter()
    .find(|r| r.index == 1)
    .map(|r| r.value)
    .unwrap_or_else(|| "jp-item".to_owned());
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
        &product.shopify_field_overrides,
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
