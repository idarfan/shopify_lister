//! 廠商取值用的本機資料（上架欄位修正規格 P1）：
//! - 翻譯前原始資料：`translations` 規格段原文（`source_text`），以及 `scrape_cache` 抓取描述；
//! - 假名品牌 → 英文名對照（P1 決定 1 規則 5：使用者確認過的才存）；
//! - 上次讀到的店名（P1 決定 3：讀不到時用來比對）。
//!
//! 對照與店名存在既有的 `app_kv_cache`（鍵 `vendor_alias:<假名>`、`shop_name`），不改 schema。
//! 讀不到的來源略過，不擋取值。

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;

const ALIAS_PREFIX: &str = "vendor_alias:";
const SHOP_NAME_KEY: &str = "shop_name";

fn optional_text(conn: &Connection, sql: &str, key: &str) -> Option<String> {
    conn.query_row(sql, params![key], |r| r.get::<_, Option<String>>(0))
        .optional()
        .ok()
        .flatten()
        .flatten()
        .filter(|t| !t.trim().is_empty())
}

/// 這件商品（`product_key`＝正規化 Amazon 網址）翻譯前的原始文字，依優先順序排列
pub fn raw_vendor_sources(conn: &Connection, product_key: &str) -> Vec<String> {
    [
        "SELECT source_text FROM translations WHERE product_key = ?1 AND section = 'specs'",
        "SELECT description_text FROM scrape_cache WHERE normalized_url = ?1",
    ]
    .into_iter()
    .filter_map(|sql| optional_text(conn, sql, product_key))
    .collect()
}

/// 全部假名 → 英文對照（鍵是 `vendor::alias_key` 正規化後的假名）；讀不到就空的
pub fn vendor_aliases(conn: &Connection) -> BTreeMap<String, String> {
    let read = || -> Result<BTreeMap<String, String>> {
        let mut stmt = conn.prepare("SELECT k, v FROM app_kv_cache WHERE k LIKE ?1")?;
        let rows = stmt.query_map(params![format!("{}%", ALIAS_PREFIX)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (k, v) = row?;
            if let Some(kana) = k.strip_prefix(ALIAS_PREFIX) {
                out.insert(kana.to_owned(), v);
            }
        }
        Ok(out)
    };
    read().unwrap_or_default()
}

fn put(conn: &Connection, k: &str, v: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO app_kv_cache (k, v, updated_at) VALUES (?1, ?2, datetime('now', 'localtime'))
         ON CONFLICT(k) DO UPDATE SET v = excluded.v, updated_at = excluded.updated_at",
        params![k, v],
    )
    .with_context(|| format!("寫入 app_kv_cache 失敗（{}）", k))?;
    Ok(())
}

/// 記下使用者確認過的假名 → 英文名（下次直接套用）
pub fn save_vendor_alias(conn: &Connection, kana_key: &str, english: &str) -> Result<()> {
    put(conn, &format!("{}{}", ALIAS_PREFIX, kana_key), english.trim())
}

/// 上次讀到的店名
pub fn cached_shop_name(conn: &Connection) -> Option<String> {
    optional_text(conn, "SELECT v FROM app_kv_cache WHERE k = ?1", SHOP_NAME_KEY)
}

/// 每次成功讀到店名就存起來
pub fn save_shop_name(conn: &Connection, name: &str) -> Result<()> {
    put(conn, SHOP_NAME_KEY, name.trim())
}

#[cfg(test)]
#[path = "vendor_store_tests.rs"]
mod tests;
