//! P2 類別與商品 ID 的本機資料（上架欄位修正規格 P2）。只新增表格與欄位：
//! - `product_category`：一件商品（`product_key`＝正規化 Amazon 網址）選定的類別 ID 與顯示名稱；
//! - `listed_products.shopify_product_id`：按儲存後從後台網址取得的商品 ID（`gid://shopify/Product/<數字>`）；
//! - 類別搜尋快取：`app_kv_cache` 鍵 `category_search:zh-TW:<搜尋詞>`，值是查回來的類別 JSON（同一詞不再呼叫 API）。

use crate::category::{selectable, Category};
use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

const SEARCH_PREFIX: &str = "category_search:zh-TW:";

const CREATE_TABLE: &str = "
CREATE TABLE IF NOT EXISTS product_category (
    product_key TEXT PRIMARY KEY,
    category_id TEXT NOT NULL,
    name TEXT NOT NULL,
    full_name TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
);
";

/// 建表、補欄（可重複執行）
pub(crate) fn ensure_category_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(CREATE_TABLE).context("建立 product_category 失敗")?;
    let exists = conn
        .prepare("SELECT 1 FROM pragma_table_info('listed_products') WHERE name = 'shopify_product_id'")?
        .exists([])?;
    if !exists {
        conn.execute("ALTER TABLE listed_products ADD COLUMN shopify_product_id TEXT NULL", [])
            .context("listed_products 新增欄位 shopify_product_id 失敗")?;
    }
    Ok(())
}

/// 這件商品選定的類別；沒選回 None
pub fn load_category(conn: &Connection, product_key: &str) -> Result<Option<Category>> {
    conn.query_row(
        "SELECT category_id, name, full_name FROM product_category WHERE product_key = ?1",
        params![product_key],
        |r| Ok(Category { id: r.get(0)?, name: r.get(1)?, full_name: r.get(2)?, is_leaf: true }),
    )
    .optional()
    .context("讀取商品類別失敗")
}

/// 存使用者確認的類別；不是最末端或 ID 不合法就不存（回錯誤原因）
pub fn save_category(conn: &Connection, product_key: &str, cat: &Category) -> Result<()> {
    selectable(cat).map_err(|why| anyhow::anyhow!(why))?;
    conn.execute(
        "INSERT INTO product_category (product_key, category_id, name, full_name) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(product_key) DO UPDATE SET category_id = excluded.category_id, name = excluded.name,
             full_name = excluded.full_name, updated_at = datetime('now', 'localtime')",
        params![product_key, cat.id, cat.name, cat.full_name],
    )
    .context("儲存商品類別失敗")?;
    Ok(())
}

/// 使用者清掉類別
pub fn clear_category(conn: &Connection, product_key: &str) -> Result<()> {
    conn.execute("DELETE FROM product_category WHERE product_key = ?1", params![product_key])
        .context("清除商品類別失敗")?;
    Ok(())
}

/// 搜尋詞的快取（前後空白不算）；沒有或讀不懂回 None（讀不懂就重查）
pub fn cached_search(conn: &Connection, term: &str) -> Option<Vec<Category>> {
    let v: Option<String> = conn
        .query_row("SELECT v FROM app_kv_cache WHERE k = ?1", params![format!("{}{}", SEARCH_PREFIX, term.trim())], |r| r.get(0))
        .optional()
        .ok()
        .flatten();
    v.and_then(|json| serde_json::from_str(&json).ok())
}

/// 存搜尋結果（查到 0 筆也存，避免同一詞反覆呼叫）
pub fn save_search(conn: &Connection, term: &str, cats: &[Category]) -> Result<()> {
    let json = serde_json::to_string(cats).context("類別搜尋結果轉 JSON 失敗")?;
    conn.execute(
        "INSERT INTO app_kv_cache (k, v, updated_at) VALUES (?1, ?2, datetime('now', 'localtime'))
         ON CONFLICT(k) DO UPDATE SET v = excluded.v, updated_at = excluded.updated_at",
        params![format!("{}{}", SEARCH_PREFIX, term.trim()), json],
    )
    .context("寫入類別搜尋快取失敗")?;
    Ok(())
}

/// 記下 Shopify 商品 ID（每次儲存確認後都寫，以最新一次為準）；回傳是否有這件商品
pub fn save_product_id(conn: &Connection, listed_id: &str, product_gid: &str) -> Result<bool> {
    let changed = conn
        .execute("UPDATE listed_products SET shopify_product_id = ?2 WHERE id = ?1", params![listed_id, product_gid])
        .context("儲存 Shopify 商品 ID 失敗")?;
    Ok(changed > 0)
}

/// P7l：「建立」只填不存、使用者按了捨棄時，刪掉這次寫的本機已上架紀錄。
/// 只刪沒有商品 ID 的（有 ID 表示已儲存到商店，不刪）；回傳有沒有刪
pub fn delete_unsaved_listed(conn: &Connection, listed_id: &str) -> Result<bool> {
    let n = conn
        .execute(
            "DELETE FROM listed_products WHERE id = ?1 AND (shopify_product_id IS NULL OR trim(shopify_product_id) = '')",
            params![listed_id],
        )
        .context("刪除沒儲存的本機已上架紀錄失敗")?;
    Ok(n > 0)
}

/// 這件商品存下的 Shopify 商品 ID；沒有回 None
pub fn product_id(conn: &Connection, listed_id: &str) -> Result<Option<String>> {
    let v: Option<Option<String>> = conn
        .query_row("SELECT shopify_product_id FROM listed_products WHERE id = ?1", params![listed_id], |r| r.get(0))
        .optional()
        .context("讀取 Shopify 商品 ID 失敗")?;
    Ok(v.flatten().filter(|s| !s.trim().is_empty()))
}

#[cfg(test)]
#[path = "category_store_tests.rs"]
mod tests;
