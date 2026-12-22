//! 開場白的預覽指令（x-post-spec 裁示 72，P51）：X 與 Threads 預覽共用同一筆 `product_opener`。

use crate::AppState;
use serde_json::{json, Value};
use shopify_lister::bridge::WorkerCmd;
use shopify_lister::db::opener_store::{load_opener, save_opener_edit};
use shopify_lister::db::{open_db, DB_PATH};
use shopify_lister::translate::opener::load_input;
use std::path::Path;
use tauri::State;

/// 打開預覽時：預填的開場白，加上按鈕要用的狀態
/// （`edited`＝使用者改過且不是清空，重寫前要確認；`stale`＝特色或規格在開場白寫好後改過）
pub fn opener_for(product_key: &str) -> (String, Value) {
    let found = open_db(Path::new(DB_PATH)).and_then(|conn| {
        let row = load_opener(&conn, product_key)?;
        let hash = load_input(&conn, product_key)?.hash();
        Ok((row, hash))
    });
    match found {
        Ok((Some(row), hash)) => (
            row.effective().to_owned(),
            json!({ "edited": row.edited_nonempty(), "stale": row.is_stale(&hash), "error": null }),
        ),
        Ok((None, _)) => (String::new(), json!({ "edited": false, "stale": false, "error": null })),
        Err(e) => (String::new(), json!({ "edited": false, "stale": false, "error": format!("讀取開場白失敗：{e:#}") })),
    }
}

/// 預覽裡改開場白（輸入停 1 秒後存；空字串＝這篇不要開場白，之後也不自動蓋回）
#[tauri::command]
pub fn opener_save(product_key: String, text: String) -> Value {
    match open_db(Path::new(DB_PATH)).and_then(|conn| save_opener_edit(&conn, &product_key, &text)) {
        Ok(()) => json!({ "ok": true }),
        Err(e) => json!({ "ok": false, "error": format!("開場白存檔失敗：{e:#}") }),
    }
}

/// 「✍️ 產生開場白」「🔄 重寫開場白」：交給背景 worker，寫完送 `opener_generated`
#[tauri::command]
pub fn opener_generate(state: State<'_, AppState>, product_key: String) -> Value {
    match state.cmd_tx.send(WorkerCmd::GenerateOpener { product_key }) {
        Ok(()) => json!({ "ok": true }),
        Err(_) => json!({ "ok": false, "error": "背景工作已停止，請重新開啟程式" }),
    }
}
