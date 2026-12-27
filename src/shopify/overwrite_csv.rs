//! 上架欄位 T8：「重新上架」的覆寫 CSV（使用者 2026-12-26 決定）。
//! Shopify 只保證「CSV 沒有的欄位維持原值」，沒寫圖片欄位會保留、追加還是取代；所以覆寫 CSV
//! 不帶圖片欄位、不出第 2 張起的圖片列，空白欄位也整欄拿掉（避免清掉後台手填的值）；
//! 銷售管道（Published）與庫存數量也不帶，覆寫不改這兩項。
//! T9（使用者 2026-12-27）：改成只帶允許清單上的欄；清單外的欄（含程式固定的預設值、以後新增的欄）一律不帶，
//! 避免蓋掉後台改過的設定（例如「缺貨時繼續販售」、重量、原產地）。

use crate::models::CsvTable;

/// 圖片欄位（T8 決定 1；不在允許清單，覆寫一律不帶）
#[cfg(test)]
pub(crate) const IMAGE_HEADERS: [&str; 4] = ["Image Src", "Image Position", "Image Alt Text", "Variant Image"];
/// T8 決定 6、7：Published=FALSE 會把商品從線上商店管道拿掉；庫存數量會蓋掉後台的庫存（不在允許清單）
#[cfg(test)]
pub(crate) const STORE_STATE_HEADERS: [&str; 2] = ["Published", "Variant Inventory Qty"];
const HANDLE_HEADER: &str = "Handle";
/// T9 決定 1：覆寫 CSV 只帶這些欄。Option1 Name／Value 讓售價對到同一個規格
pub(crate) const ALLOWED_HEADERS: [&str; 12] = [
    HANDLE_HEADER,
    "Title",
    "Body (HTML)",
    "Vendor",
    "Product Category",
    "Tags",
    "Option1 Name",
    "Option1 Value",
    "Variant Price",
    "SEO Title",
    "SEO Description",
    "Status",
];

fn keep_column(header: &str, cell: &str) -> bool {
    header == HANDLE_HEADER || (ALLOWED_HEADERS.contains(&header) && !cell.trim().is_empty())
}

/// 由新商品用的 CSV 表格產生覆寫用的表格（不改原表格）。
/// `handle` 是到商店核對過的網址代碼：直接寫進 Handle，不經來源字樣清理，才對得到同一件商品。
pub(crate) fn overwrite_table(table: &CsvTable, handle: &str) -> CsvTable {
    let main = table.rows.first().cloned().unwrap_or_default();
    let kept: Vec<usize> = table
        .headers
        .iter()
        .enumerate()
        .filter(|(i, h)| keep_column(h, main.get(*i).map(String::as_str).unwrap_or("")))
        .map(|(i, _)| i)
        .collect();
    let pick = |row: &[String]| -> Vec<String> {
        kept.iter()
            .map(|&i| if table.headers[i] == HANDLE_HEADER { handle.to_owned() } else { row.get(i).cloned().unwrap_or_default() })
            .collect()
    };
    CsvTable {
        headers: kept.iter().map(|&i| table.headers[i].clone()).collect(),
        raw_main: pick(&table.raw_main),
        rows: vec![pick(&main)],
        url_columns: vec![],
        barcode_dropped: table.barcode_dropped.clone(),
    }
}

#[cfg(test)]
#[path = "overwrite_csv_tests.rs"]
mod tests;
