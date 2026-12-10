//! 填入 X 發文的紀錄（x-post-button-reply.md 一、6～7；spec P4）。
//! 每次填入成功新增一筆；程式不知道使用者最後有沒有按發佈，所以只記「已填入」。
//! 不寫進 translations.status（那個欄位有 CHECK 限制，意義也不同）。
//! `product_id` 存的是全程式共用的商品識別 `product_key`（normalize_amazon_url）。

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

const CREATE_X_POSTS: &str = "
CREATE TABLE IF NOT EXISTS x_posts (
    id INTEGER PRIMARY KEY,
    product_id TEXT NOT NULL,
    post_text TEXT NOT NULL,
    images_json TEXT NOT NULL,
    filled_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
);
CREATE INDEX IF NOT EXISTS idx_x_posts_product ON x_posts (product_id, filled_at);
";

/// 建表（冪等；只新增，不動既有表）
pub fn ensure_x_posts_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(CREATE_X_POSTS).context("建立 x_posts 資料表失敗")
}

/// 這件商品的填入紀錄摘要（預覽時的重複提醒用）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriorFills {
    pub count: usize,
    pub last_filled_at: String,
}

/// 新增一筆填入紀錄；`images` 是使用者勾選的原始路徑（不是壓縮後的暫存檔）
pub fn record_x_post(conn: &Connection, product_id: &str, post_text: &str, images: &[String]) -> Result<i64> {
    let images_json = serde_json::to_string(images).context("附圖清單轉 JSON 失敗")?;
    conn.execute(
        "INSERT INTO x_posts (product_id, post_text, images_json) VALUES (?1, ?2, ?3)",
        params![product_id, post_text, images_json],
    )
    .context("寫入 x_posts 失敗")?;
    Ok(conn.last_insert_rowid())
}

/// 讀這件商品填入過幾次、最後一次是什麼時候；沒有紀錄回 None
pub fn prior_fills(conn: &Connection, product_id: &str) -> Result<Option<PriorFills>> {
    let row: Option<(i64, Option<String>)> = conn
        .query_row(
            "SELECT COUNT(*), MAX(filled_at) FROM x_posts WHERE product_id = ?1",
            params![product_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .context("讀取 x_posts 失敗")?;
    Ok(match row {
        Some((n, Some(last))) if n > 0 => Some(PriorFills { count: usize::try_from(n).unwrap_or(0), last_filled_at: last }),
        _ => None,
    })
}

/// 預覽時顯示的重複提醒（X 會拒絕跟既有貼文完全相同的內容）
pub fn duplicate_notice(prior: &PriorFills) -> String {
    format!(
        "此商品已填入過 X（{} 次，最後一次 {}）。X 會拒絕跟既有貼文完全相同的內容，請自行判斷要不要修改文字",
        prior.count, prior.last_filled_at
    )
}

#[cfg(test)]
#[path = "x_posts_store_tests.rs"]
mod tests;
