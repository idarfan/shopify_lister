//! 上架欄位 P3.5：讀本機紀錄給 `listing_sync::plan`，把變更清單寫回本機（一個交易，全成或全不寫）。

use std::collections::BTreeMap;

use anyhow::{anyhow, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

use crate::listing_sync::{Change, LocalRow, Write};

type RawRow = (String, String, Option<String>, Option<String>, String);

/// 本機全部上架紀錄，附上類別與網址關鍵字
pub fn load_rows(conn: &Connection) -> Result<Vec<LocalRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, amazon_url, shopify_handle, shopify_product_id, field_overrides_json FROM listed_products ORDER BY id",
    )?;
    let raw: Vec<RawRow> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<rusqlite::Result<_>>()?;
    raw.into_iter().map(|row| to_local(conn, row)).collect()
}

fn to_local(conn: &Connection, (listed_id, amazon_url, shopify_handle, shopify_product_id, overrides): RawRow) -> Result<LocalRow> {
    let overrides: BTreeMap<usize, String> =
        serde_json::from_str(&overrides).with_context(|| format!("本機紀錄 {} 的手動欄位格式不對", listed_id))?;
    let product_key = crate::models::normalize_amazon_url(&amazon_url);
    let category = super::category_store::load_category(conn, &product_key)?;
    let handle_keywords = conn
        .query_row("SELECT handle_keywords FROM product_seo WHERE product_key = ?1", params![product_key], |r| {
            r.get::<_, Option<String>>(0)
        })
        .optional()?
        .flatten();
    Ok(LocalRow { listed_id, amazon_url, shopify_handle, shopify_product_id, overrides, product_key, category, handle_keywords })
}

fn one_row(n: usize, what: &str, change: &Change) -> Result<()> {
    if n == 1 {
        Ok(())
    } else {
        Err(anyhow!("{}：{} 應更新 1 列，實際 {} 列", change.listed_id, what, n))
    }
}

fn write_override(conn: &Connection, change: &Change, field: usize, value: &str) -> Result<()> {
    let json: String =
        conn.query_row("SELECT field_overrides_json FROM listed_products WHERE id = ?1", params![change.listed_id], |r| r.get(0))?;
    let mut map: BTreeMap<usize, String> = serde_json::from_str(&json)?;
    if value.is_empty() {
        map.remove(&field);
    } else {
        map.insert(field, value.to_owned());
    }
    let n = conn.execute(
        "UPDATE listed_products SET field_overrides_json = ?2 WHERE id = ?1",
        params![change.listed_id, serde_json::to_string(&map)?],
    )?;
    one_row(n, "手動欄位", change)
}

fn write_one(conn: &Connection, change: &Change) -> Result<()> {
    match &change.write {
        Write::ProductId(gid) => {
            let n = conn.execute("UPDATE listed_products SET shopify_product_id = ?2 WHERE id = ?1", params![change.listed_id, gid])?;
            one_row(n, "商品 ID", change)
        }
        Write::Handle(h) => {
            let n = conn.execute("UPDATE listed_products SET shopify_handle = ?2 WHERE id = ?1", params![change.listed_id, h])?;
            one_row(n, "網址代碼", change)
        }
        Write::Override(field, value) => write_override(conn, change, *field, value),
        Write::Category(cat) => super::category_store::save_category(conn, &change.product_key, cat),
        Write::HandleKeywords(h) => {
            let n = conn.execute(
                "UPDATE product_seo SET handle_keywords = ?2, updated_at = datetime('now', 'localtime') WHERE product_key = ?1",
                params![change.product_key, h],
            )?;
            one_row(n, "網址關鍵字", change)
        }
    }
}

/// 全部變更在同一個交易裡寫入；任何一筆失敗就整批不寫
pub fn apply(conn: &mut Connection, changes: &[Change]) -> Result<()> {
    let tx = conn.transaction()?;
    for c in changes {
        write_one(&tx, c).with_context(|| format!("寫入「{}」失敗（{} → {}）", c.label, c.old, c.new))?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
#[path = "listing_sync_store_tests.rs"]
mod tests;
