use crate::models::{build_shopify_61_fields_with_seo, ListedProduct};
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
pub mod category_lookup;
mod store;
pub use store::{store_config, StoreConfig};
pub(crate) use store::store_products_url;

// web-fill：直接開 Shopify 新增商品頁填寫（SPEC-web-fill.md）。對外只提供下列項目（使用者裁示 6）。
mod web_fill;
pub use web_fill::{
    cleanup_pending_on_startup, fill_new_product_page, guard_new_csv, guard_new_listing, pending_cleanup_count, FillProgress, Later, ListingChecked,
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
    // #01 一定在 61 欄裡；和舊版一樣照值回傳（空白也照回）
    field_value(product, seo, overrides, 1)
}

// P1：開始填網頁／匯出 CSV 前的廠商檢查，以及審閱畫面用的同一份結果
mod vendor_gate;
mod presend_csv;
mod overwrite_csv;
pub(crate) use presend_csv::{presend_csv, presend_overwrite_csv};
#[cfg(test)]
pub(crate) use presend_csv::presend_csv_with;
#[cfg(test)]
pub(crate) use web_fill::test_calls;
#[cfg(test)]
#[path = "shopify/presend_entry_tests.rs"]
pub(crate) mod presend_entry_tests;
pub use vendor_gate::{vendor_review, VendorReview};
pub(crate) use vendor_gate::{vendor_gate, vendor_offline_blocks};

/// 61 欄 #04 廠商目前的值（含覆寫值與存下的網址代碼，和 CSV 同一份）
fn vendor_of(product: &ListedProduct, seo: &crate::models::SeoInputs, overrides: &BTreeMap<usize, String>) -> String {
    field_value(product, seo, overrides, 4).trim().to_owned()
}

fn field_value(product: &ListedProduct, seo: &crate::models::SeoInputs, overrides: &BTreeMap<usize, String>, idx: usize) -> String {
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
    .find(|r| r.index == idx)
    .map(|r| r.value)
    .unwrap_or_default()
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

/// 覆寫 CSV 匯出前檢查（S2 r1 問題 1、質詢 3；T8 接回）：決定網址代碼並到商店核對；不通過就不匯出。
/// 回傳核對過的網址代碼與狀態列補充說明
pub async fn check_relist_target(product: &ListedProduct) -> std::result::Result<(String, String), String> {
    let stored = crate::db::open_db(std::path::Path::new(crate::db::DB_PATH))
        .ok()
        .and_then(|c| crate::db::listed_handle_store::listed_handle(&c, &product.id).ok().flatten());
    let handle = relist_handle(stored.as_deref(), &product.shopify_field_overrides)?;
    let found = web_fill::store_product(&handle)
        .await
        .map_err(|e| format!("❌ 連不上商店核對網址代碼，先不匯出（避免變成重複商品）：{:#}", e))?;
    let note = relist_lookup_verdict(&handle, found.as_ref().map(|p| p.status.as_str()))?;
    Ok((handle, note))
}

pub use web_fill::StoreProduct;
pub use web_fill::read_listing_online;

/// 重新上架（使用者 2026-12-17 裁示）：下架＝商店裡改成草稿；重新上架＝用網址代碼找到同一件草稿、改回上架中。
/// 名稱可能在後台改過，所以不比對名稱；只有草稿才改。
pub(crate) fn draft_to_activate(handle: &str, found: Option<StoreProduct>) -> std::result::Result<StoreProduct, String> {
    let p = found.ok_or_else(|| {
        format!("❌ 商店裡找不到網址代碼「{}」的商品；如果這件已從商店刪除，請改用「建立」（或按「匯出 CSV（備用）」）。", handle)
    })?;
    match p.status.as_str() {
        "DRAFT" => Ok(p),
        "ACTIVE" => Err(format!("ℹ️ 「{}」在商店裡已經是上架中，不用重新上架。", p.title)),
        "ARCHIVED" => Err(format!("❌ 「{}」在商店裡是封存，不動；要上架請先到 Shopify 後台取消封存。", p.title)),
        other => Err(format!("❌ 「{}」在商店裡的狀態是 {}，不動。", p.title, other)),
    }
}

/// 按確定前再查一次：要還是同一件、而且還是草稿
pub(crate) fn same_draft_still(now: &StoreProduct, expected_gid: &str) -> std::result::Result<(), String> {
    if now.gid != expected_gid {
        return Err("❌ 商店裡這個網址代碼對到的已經不是剛才那件商品，不改；請重新按「重新上架」。".to_owned());
    }
    if now.status != "DRAFT" {
        return Err(format!("❌ 「{}」已經不是草稿（現在是 {}），不改。", now.title, now.status));
    }
    Ok(())
}

/// 第一步（只讀）：找出要改回上架中的草稿，給確認框顯示
pub async fn relist_lookup(product: &ListedProduct) -> std::result::Result<StoreProduct, String> {
    let stored = crate::db::open_db(std::path::Path::new(crate::db::DB_PATH))
        .ok()
        .and_then(|c| crate::db::listed_handle_store::listed_handle(&c, &product.id).ok().flatten());
    let handle = relist_handle(stored.as_deref(), &product.shopify_field_overrides)?;
    let found = web_fill::store_product(&handle)
        .await
        .map_err(|e| format!("❌ 連不上商店，先不動：{:#}", e))?;
    draft_to_activate(&handle, found)
}

/// 重新上架前的廠商核對結果 → 能不能改成上架中
pub(crate) fn relist_vendor_gate(verdict: &crate::vendor::after_save::AfterSave) -> std::result::Result<(), String> {
    if verdict.may_go_live() {
        Ok(())
    } else {
        Err(format!("{}（沒有改成上架中）", verdict.message()))
    }
}

/// 第二步（使用者按確定後）：再核對一次 → 廠商核對 → 改成上架中 → 讀回確認 → 本機名稱改成商店的名稱
pub async fn relist_activate(product_id: &str, handle: &str, expected_gid: &str) -> std::result::Result<String, String> {
    let now = web_fill::store_product(handle)
        .await
        .map_err(|e| format!("❌ 連不上商店，先不動：{:#}", e))?
        .ok_or_else(|| format!("❌ 商店裡已經找不到網址代碼「{}」的商品，不改。", handle))?;
    same_draft_still(&now, expected_gid)?;
    // P4 決定 3：上架前讀回商店裡的廠商核對；沒通過或沒核對到就不改成上架中
    relist_vendor_gate(&web_fill::store_vendor_verdict_from_env(&now.gid).await)?;
    web_fill::activate_store_product(&now.gid)
        .await
        .map_err(|e| format!("❌ 改成上架中失敗：{:#}", e))?;
    let after = web_fill::store_product(handle).await.ok().flatten();
    if after.as_ref().map(|p| p.status.as_str()) != Some("ACTIVE") {
        return Err("⚠️ 已送出改成上架中，但讀回時狀態不是上架中；請到 Shopify 後台確認。".to_owned());
    }
    let local = crate::db::open_db(std::path::Path::new(crate::db::DB_PATH))
        .map_err(|e| format!("{:#}", e))
        .and_then(|c| crate::db::listed_handle_store::set_listed_title(&c, product_id, &now.title).map_err(|e| format!("{:#}", e)));
    let note = match local {
        Ok(()) => String::new(),
        Err(e) => format!("（程式裡的名稱沒更新成功：{}）", e),
    };
    Ok(format!("✅ 已重新上架：「{}」在商店裡改回上架中（內容、圖片、價格、庫存都沒動）{}", now.title, note))
}

/// 建立（網頁填寫或匯出 CSV）後記下這件商品的網址代碼；已經存過就不換。回傳存下（或原本）的網址代碼
pub fn remember_listed_handle(product: &ListedProduct) -> Result<String> {
    let (seo, overrides) = csv_inputs(product);
    let handle = handle_of(product, &seo, &overrides);
    let conn = crate::db::open_db(std::path::Path::new(crate::db::DB_PATH))?;
    crate::db::listed_handle_store::remember_handle_if_missing(&conn, &product.id, &handle)?;
    Ok(crate::db::listed_handle_store::listed_handle(&conn, &product.id)?.unwrap_or(handle))
}

/// 產生 Shopify 官方標準商品匯入 CSV（內含全部高畫質圖片網址與 61 欄資料），並開啟產品頁面方便直接按「匯入」。
/// P1：廠商空白或是禁止值就不匯出；回傳 CSV 路徑與（讀不到店名時的）提醒。
/// T8：`overwrite_handle` 有值時產生覆寫 CSV（用這個已到商店核對過的網址代碼，不帶圖片欄與空白欄）
pub async fn export_shopify_csv_and_open_import(
    browser_opt: Option<&Browser>,
    product: &ListedProduct,
    overwrite_handle: Option<&str>,
) -> Result<(PathBuf, Option<String>)> {
    let (seo, overrides) = csv_inputs(product);
    // P4：不連線的送出前檢查先跑（看最後要寫進檔案的每一格），擋下時不連 Shopify、不產生檔案
    let checked = match overwrite_handle {
        Some(h) => presend_csv::presend_overwrite_csv_with(product, &seo, &overrides, h),
        None => presend_csv::presend_csv_with(product, &seo, &overrides),
    };
    let (table, presend_warnings) = checked.map_err(|why| anyhow::anyhow!(why))?;
    let warnings = vendor_gate(product, &seo, &overrides).await.map_err(|why| anyhow::anyhow!(why))?;
    let mut notes: Vec<String> = presend_warnings;
    if !warnings.is_empty() {
        notes.push(format!("廠商提醒：{}", warnings.join("；")));
    }
    let vendor_note = (!notes.is_empty()).then(|| notes.join("　"));
    let export_dir = PathBuf::from("shopify_csv_exports");
    if !export_dir.exists() {
        fs::create_dir_all(&export_dir)
            .await
            .context("建立 shopify_csv_exports 資料夾失敗")?;
    }

    let handle = overwrite_handle.map(str::to_owned).unwrap_or_else(|| handle_of(product, &seo, &overrides));
    let ts = Local::now().format("%Y%m%d_%H%M%S");
    let kind = if overwrite_handle.is_some() { "_overwrite" } else { "" };
    let file_name = format!("{}{}_{}.csv", handle, kind, ts);
    let file_path = export_dir.join(&file_name);

    let csv_content = crate::models::render_csv(&table);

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

    Ok((abs_path, vendor_note))
}

#[cfg(test)]
#[path = "shopify/relist_tests.rs"]
mod relist_tests;

