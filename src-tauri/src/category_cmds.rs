//! P2 類別的審閱畫面指令：搜尋、建議（只給選項，不自動套用）、選定／清除。
//! 查詢失敗回 `ok:false` 與原因，前端顯示錯誤，使用者已填的資料不動。

use serde_json::{json, Value};
use shopify_lister::category::Category;
use shopify_lister::db::{open_db, DB_PATH};
use shopify_lister::shopify::category_lookup::{self, Found};
use std::path::Path;

fn cat_json(c: &Category) -> Value {
    json!({ "id": c.id, "short_id": c.short_id(), "name": c.name, "full_name": c.full_name, "is_leaf": c.is_leaf })
}

fn found_json(r: anyhow::Result<Found>) -> Value {
    match r {
        Ok(f) => json!({
            "ok": true,
            "items": f.items.iter().map(cat_json).collect::<Vec<_>>(),
            "cached": f.cached,
            "note": f.note,
        }),
        Err(e) => json!({ "ok": false, "error": format!("{e:#}") }),
    }
}

/// 「搜尋類別」
#[tauri::command]
pub async fn category_search(term: String) -> Value {
    found_json(category_lookup::search(&term).await)
}

/// 「建議類別」：依中文標題，最多 3 個
#[tauri::command]
pub async fn category_suggest(title: String) -> Value {
    found_json(category_lookup::suggest(&title).await)
}

/// 選定（`category` 有值）或清除（null）
#[tauri::command]
pub fn category_set(amazon_url: String, category: Option<Category>) -> Value {
    let saved = open_db(Path::new(DB_PATH))
        .and_then(|conn| category_lookup::choose_in(&conn, &amazon_url, category.as_ref()));
    match saved {
        Ok(()) => json!({ "ok": true }),
        Err(e) => json!({ "ok": false, "error": format!("類別存檔失敗：{e:#}") }),
    }
}

/// 61 欄畫面上 #05 要顯示的類別（讀取失敗回錯誤，不擋其他欄位）
pub fn category_view(amazon_url: &str) -> Value {
    let chosen = open_db(Path::new(DB_PATH)).and_then(|conn| category_lookup::chosen_in(&conn, amazon_url));
    match chosen {
        Ok(c) => json!({ "chosen": c.as_ref().map(cat_json), "error": null }),
        Err(e) => json!({ "chosen": null, "error": format!("讀取類別失敗：{e:#}") }),
    }
}
