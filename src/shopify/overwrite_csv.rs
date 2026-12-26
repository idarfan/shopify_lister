//! 上架欄位 T8：「重新上架」的覆寫 CSV（使用者 2026-12-26 決定）。
//! Shopify 只保證「CSV 沒有的欄位維持原值」，沒寫圖片欄位會保留、追加還是取代；所以覆寫 CSV
//! 不帶圖片欄位、不出第 2 張起的圖片列，空白欄位也整欄拿掉（避免清掉後台手填的值）；
//! 銷售管道（Published）與庫存數量也不帶，覆寫不改這兩項。

use crate::models::CsvTable;

/// 覆寫 CSV 一律拿掉的圖片欄位
pub(crate) const IMAGE_HEADERS: [&str; 4] = ["Image Src", "Image Position", "Image Alt Text", "Variant Image"];
/// T8 決定 6、7（第一次實測後）：Published=FALSE 會把商品從線上商店管道拿掉；庫存數量會蓋掉後台的庫存
pub(crate) const STORE_STATE_HEADERS: [&str; 2] = ["Published", "Variant Inventory Qty"];
const HANDLE_HEADER: &str = "Handle";

fn keep_column(header: &str, cell: &str) -> bool {
    header == HANDLE_HEADER
        || (!IMAGE_HEADERS.contains(&header) && !STORE_STATE_HEADERS.contains(&header) && !cell.trim().is_empty())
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
