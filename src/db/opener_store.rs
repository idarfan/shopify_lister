//! 開場白存放（x-post-spec 裁示 72，P50）：表 `product_opener`，一件商品一筆。
//! `raw_text` 是 Claude 寫的，`edited_text` 是使用者在預覽改的（NULL＝沒改過；空字串＝使用者清空、這篇不要開場白）。

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

#[derive(Debug, Clone, PartialEq)]
pub struct OpenerRow {
    /// 寫開場白時輸入（title_zh＋特色＋規格）的雜湊；使用者先手打、還沒產生過時為空字串
    pub source_hash: String,
    pub raw_text: String,
    pub edited_text: Option<String>,
}

impl OpenerRow {
    /// 預覽與貼文用的開場白：使用者改過（含清空）的優先
    pub fn effective(&self) -> &str {
        self.edited_text.as_deref().unwrap_or(&self.raw_text)
    }

    /// 使用者改過而且不是清空：重寫前要先跳確認框（裁示 72）
    pub fn edited_nonempty(&self) -> bool {
        self.edited_text.as_deref().is_some_and(|t| !t.is_empty())
    }

    /// 特色或規格在開場白寫好後改過：產生過（hash 非空）且和目前輸入的 hash 不同
    pub fn is_stale(&self, current_hash: &str) -> bool {
        !self.source_hash.is_empty() && self.source_hash != current_hash
    }
}

/// 翻譯成功後的自動產生要不要寫（裁示 72）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoDecision {
    /// 沒有紀錄，或輸入變了且使用者沒改過：寫
    Generate,
    /// 輸入沒變：不寫
    Unchanged,
    /// 輸入變了但使用者改過或清空過：保留不蓋，狀態列提醒
    KeepEdited,
}

pub fn auto_decision(stored: Option<&OpenerRow>, new_hash: &str) -> AutoDecision {
    match stored {
        None => AutoDecision::Generate,
        Some(row) if row.source_hash == new_hash => AutoDecision::Unchanged,
        Some(row) if row.edited_text.is_some() => AutoDecision::KeepEdited,
        Some(_) => AutoDecision::Generate,
    }
}

pub fn load_opener(conn: &Connection, product_key: &str) -> Result<Option<OpenerRow>> {
    conn.query_row(
        "SELECT source_hash, raw_text, edited_text FROM product_opener WHERE product_key = ?1",
        params![product_key],
        |row| Ok(OpenerRow { source_hash: row.get(0)?, raw_text: row.get(1)?, edited_text: row.get(2)? }),
    )
    .optional()
    .context("讀取開場白失敗")
}

/// Claude 寫好的開場白：蓋掉 raw_text，清掉使用者的修改（呼叫端已依裁示 72 判斷可以蓋）
pub fn save_generated(conn: &Connection, product_key: &str, source_hash: &str, text: &str, model: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO product_opener (product_key, source_hash, raw_text, edited_text, model)
         VALUES (?1, ?2, ?3, NULL, ?4)
         ON CONFLICT (product_key) DO UPDATE SET
             source_hash = excluded.source_hash,
             raw_text = excluded.raw_text,
             edited_text = NULL,
             model = excluded.model,
             updated_at = datetime('now', 'localtime')",
        params![product_key, source_hash, text.trim(), model],
    )
    .context("開場白存檔失敗")?;
    Ok(())
}

/// 使用者在預覽改開場白（空字串＝清空）；還沒有紀錄時建一筆 raw_text 空白的
pub fn save_opener_edit(conn: &Connection, product_key: &str, text: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO product_opener (product_key, source_hash, raw_text, edited_text)
         VALUES (?1, '', '', ?2)
         ON CONFLICT (product_key) DO UPDATE SET
             edited_text = excluded.edited_text,
             updated_at = datetime('now', 'localtime')",
        params![product_key, text.trim()],
    )
    .context("開場白修改存檔失敗")?;
    Ok(())
}

#[cfg(test)]
#[path = "opener_store_tests.rs"]
mod tests;
