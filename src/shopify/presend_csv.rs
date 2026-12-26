//! 上架欄位 P4：CSV 匯出的送出前檢查（不連線）。看的是最後要寫進檔案的每一格（P3 清理後）；
//! 主列的原值用來找「刪掉網址會變成壞圖」的 Amazon 圖片／連結。圖片網址欄（Image Src、Variant Image）不查。

use std::collections::BTreeMap;

use crate::models::{shopify_csv_table_with_seo, CsvTable, ListedProduct, SeoInputs};
use crate::presend::{check, SentText};

const CATEGORY_HEADER: &str = "Product Category";

fn table_for(product: &ListedProduct, seo: &SeoInputs, overrides: &BTreeMap<usize, String>) -> CsvTable {
    shopify_csv_table_with_seo(
        &product.title,
        &product.description_text,
        product.final_price_twd,
        product.weight_kg,
        &product.image_urls,
        &product.amazon_url,
        overrides,
        seo,
    )
}

/// 每一格要寫進檔案的文字（空白格、圖片網址欄略過）
pub(crate) fn csv_texts(table: &CsvTable) -> Vec<SentText> {
    let mut out = vec![];
    for (r, row) in table.rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if cell.trim().is_empty() || table.url_columns.contains(&c) {
                continue;
            }
            let header = table.headers.get(c).map(String::as_str).unwrap_or("?");
            let field = if r == 0 { format!("CSV {}", header) } else { format!("CSV 第 {} 張圖 {}", r + 1, header) };
            let raw = if r == 0 { table.raw_main.get(c).cloned().unwrap_or_default() } else { cell.clone() };
            out.push(SentText { field, raw, sent: cell.clone() });
        }
    }
    out
}

fn category_chosen(table: &CsvTable) -> bool {
    let col = table.headers.iter().position(|h| h == CATEGORY_HEADER);
    col.and_then(|c| table.rows.first().and_then(|r| r.get(c))).is_some_and(|v| !v.trim().is_empty())
}

/// CSV 送出前檢查；通過回要寫的表格與提醒，擋下回狀態列文字
pub(crate) fn presend_csv_with(
    product: &ListedProduct,
    seo: &SeoInputs,
    overrides: &BTreeMap<usize, String>,
) -> Result<(CsvTable, Vec<String>), String> {
    check_table(product, seo, overrides, table_for(product, seo, overrides))
}

/// T8：覆寫 CSV 的送出前檢查，看的是不帶圖片欄、不帶空白欄、Handle 換成 `handle` 之後要寫的每一格
pub(crate) fn presend_overwrite_csv_with(
    product: &ListedProduct,
    seo: &SeoInputs,
    overrides: &BTreeMap<usize, String>,
    handle: &str,
) -> Result<(CsvTable, Vec<String>), String> {
    let table = super::overwrite_csv::overwrite_table(&table_for(product, seo, overrides), handle);
    check_table(product, seo, overrides, table)
}

/// T8：不連線先查覆寫 CSV（網址代碼用 #01 覆寫值或存下的，都沒有就擋）；擋下時對 Shopify 0 次呼叫
pub(crate) fn presend_overwrite_csv(product: &ListedProduct) -> Result<(CsvTable, Vec<String>), String> {
    let (seo, overrides) = super::csv_inputs(product);
    let handle = super::relist_handle(None, &overrides)?;
    presend_overwrite_csv_with(product, &seo, &overrides, &handle)
}

fn check_table(
    product: &ListedProduct,
    seo: &SeoInputs,
    overrides: &BTreeMap<usize, String>,
    table: CsvTable,
) -> Result<(CsvTable, Vec<String>), String> {
    let asin = crate::models::asin_from_url(&product.amazon_url);
    let vendor = super::vendor_offline_blocks(product, seo, overrides);
    let warnings = check(vendor, category_chosen(&table), &csv_texts(&table), asin.as_deref(), table.barcode_dropped.as_deref())
        .into_result()?;
    Ok((table, warnings))
}

/// 用本機的 SEO 資料與存下的網址代碼做 CSV 送出前檢查（和實際匯出同一份輸入）
pub(crate) fn presend_csv(product: &ListedProduct) -> Result<(CsvTable, Vec<String>), String> {
    let (seo, overrides) = super::csv_inputs(product);
    presend_csv_with(product, &seo, &overrides)
}
