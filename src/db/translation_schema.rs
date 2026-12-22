//! 翻譯＋來源標籤的資料表（shopify-lister-translation-spec.md P1）。
//! 只新增表格與欄位，不改名、不刪除、不改型別；可重複執行（冪等）。

use crate::source_site::source_site;
use anyhow::{Context, Result};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};

const CREATE_TABLES: &str = "
CREATE TABLE IF NOT EXISTS translation_products (
    product_key TEXT PRIMARY KEY,
    source_url TEXT NOT NULL,
    asin TEXT NULL,
    item_model TEXT NULL,
    maker_model TEXT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
);
CREATE TABLE IF NOT EXISTS product_images (
    id INTEGER PRIMARY KEY,
    product_key TEXT NOT NULL,
    idx INTEGER NOT NULL CHECK (idx >= 1),
    url TEXT NOT NULL,
    local_path TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
    UNIQUE (product_key, url)
);
CREATE INDEX IF NOT EXISTS idx_product_images_key ON product_images (product_key, idx);
CREATE TABLE IF NOT EXISTS translations (
    id INTEGER PRIMARY KEY,
    product_key TEXT NOT NULL REFERENCES translation_products (product_key),
    section TEXT NOT NULL CHECK (section IN ('features', 'specs', 'description', 'image_text')),
    source_hash TEXT NOT NULL,
    source_text TEXT,
    raw_translation TEXT,
    edited_translation TEXT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'draft', 'approved', 'failed')),
    warnings_json TEXT,
    error TEXT,
    model TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
    UNIQUE (product_key, section)
);
CREATE TABLE IF NOT EXISTS image_text_blocks (
    id INTEGER PRIMARY KEY,
    product_key TEXT NOT NULL,
    image_id INTEGER REFERENCES product_images (id),
    role TEXT,
    ja TEXT,
    zh TEXT,
    zh_edited TEXT NULL,
    duplicate_of_text INTEGER NOT NULL DEFAULT 0 CHECK (duplicate_of_text IN (0, 1)),
    sort_order INTEGER,
    created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
);
CREATE INDEX IF NOT EXISTS idx_image_text_blocks_key ON image_text_blocks (product_key, sort_order);
CREATE TABLE IF NOT EXISTS product_seo (
    product_key TEXT PRIMARY KEY,
    title_zh TEXT NOT NULL,
    seo_title TEXT NOT NULL,
    seo_description TEXT NOT NULL,
    handle_keywords TEXT NOT NULL,
    tags_json TEXT NOT NULL,
    model TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
);
CREATE TABLE IF NOT EXISTS product_opener (
    product_key TEXT PRIMARY KEY,
    source_hash TEXT NOT NULL,
    raw_text TEXT NOT NULL,
    edited_text TEXT NULL,
    model TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
);
";

/// 加來源欄位的表，以及回填 `source_url` 時用的既有網址欄位
const SOURCE_TABLES: [(&str, &str); 2] = [("listed_products", "amazon_url"), ("scrape_cache", "raw_url")];

/// 建表、補欄、回填；整段在一個交易內，失敗時不留下半套結構
pub(super) fn ensure_translation_schema(conn: &Connection) -> Result<()> {
    // IMMEDIATE：一開始就取得寫入鎖（別的連線在寫時依 busy_timeout 等待）。DEFERRED 先讀後寫，
    // 讀到一半別人在寫時 SQLite 為避免死結會直接回「database is locked」，不會等（0.5.2 實測錯誤）
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).context("開始翻譯資料表 migration 失敗")?;
    tx.execute_batch(CREATE_TABLES).context("建立翻譯資料表失敗")?;
    for (table, url_column) in SOURCE_TABLES {
        add_column_if_missing(&tx, table, "source_url")?;
        add_column_if_missing(&tx, table, "source_site")?;
        backfill_source(&tx, table, url_column)?;
    }
    // P5：這張圖的文字已翻譯的時間（沒有文字的圖也記，避免每次重新呼叫）；重翻時忽略
    add_column_if_missing(&tx, "product_images", "text_translated_at")?;
    // P6（使用者裁示）：使用者上傳的翻譯圖（上架時取代原圖）；「併入說明」勾選（NULL＝依 duplicate_of_text 預設）
    add_column_if_missing(&tx, "product_images", "replacement_path")?;
    add_typed_column_if_missing(&tx, "image_text_blocks", "include_in_description", "INTEGER NULL")?;
    // P6 實測後使用者裁示：Claude 對圖片的判斷（以圖為主／圖文說明：理由）
    add_column_if_missing(&tx, "product_images", "text_judgement")?;
    // P6b（使用者裁示）：圖片換字。合成圖（上架時取代原圖，使用者上傳的優先）、背景圖層（改譯文時重畫用）、
    // 區塊在圖上的位置與樣式（JSON；NULL＝OCR 沒抓到、沒換到圖上）
    add_column_if_missing(&tx, "product_images", "retext_path")?;
    add_column_if_missing(&tx, "product_images", "retext_bg_path")?;
    add_column_if_missing(&tx, "image_text_blocks", "retext_json")?;
    // 審閱時使用者對處理不好的那段按「取消（用原圖）」：那段保留原本的日文（使用者裁示）
    add_typed_column_if_missing(&tx, "image_text_blocks", "keep_original", "INTEGER NOT NULL DEFAULT 0")?;
    // 使用者按「確認」接受的譯文（與目前譯文相同才算確認；驗證 error 不擋送出）（使用者裁示）
    add_column_if_missing(&tx, "image_text_blocks", "accepted_zh")?;
    // 整張改用原圖（使用者把原圖拖到左邊）：上架用原圖，換字圖與上傳圖保留，可改回（裁示 43）
    add_typed_column_if_missing(&tx, "product_images", "use_original", "INTEGER NOT NULL DEFAULT 0")?;
    // P18（裁示 55）：字框的位置來源。翻譯時的 OCR 結果（JSON）與 Claude 回的區塊（數值補回後，JSON）；
    // 重畫時用現行程式重算字框。NULL＝舊翻譯沒存，重畫沿用舊框
    add_column_if_missing(&tx, "product_images", "ocr_json")?;
    add_column_if_missing(&tx, "image_text_blocks", "source_json")?;
    tx.commit().context("提交翻譯資料表 migration 失敗")?;
    Ok(())
}

fn add_column_if_missing(conn: &Connection, table: &str, column: &str) -> Result<()> {
    add_typed_column_if_missing(conn, table, column, "TEXT NULL")
}

fn add_typed_column_if_missing(conn: &Connection, table: &str, column: &str, decl: &str) -> Result<()> {
    let exists = conn
        .prepare(&format!("SELECT 1 FROM pragma_table_info('{}') WHERE name = ?1", table))?
        .exists(params![column])?;
    if !exists {
        conn.execute(&format!("ALTER TABLE {} ADD COLUMN {} {}", table, column, decl), [])
            .with_context(|| format!("{} 新增欄位 {} 失敗", table, column))?;
    }
    Ok(())
}

/// `source_url` 為 NULL 的列從既有網址欄位補；`source_site` 為 NULL 的列依 `source_url` 算出（判斷不出來的維持 NULL）
fn backfill_source(conn: &Connection, table: &str, url_column: &str) -> Result<()> {
    conn.execute(
        &format!("UPDATE {t} SET source_url = {c} WHERE source_url IS NULL AND {c} IS NOT NULL", t = table, c = url_column),
        [],
    )
    .with_context(|| format!("{} 回填 source_url 失敗", table))?;
    let pending: Vec<(i64, String)> = conn
        .prepare(&format!(
            "SELECT rowid, source_url FROM {} WHERE source_site IS NULL AND source_url IS NOT NULL",
            table
        ))?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut update = conn.prepare(&format!("UPDATE {} SET source_site = ?1 WHERE rowid = ?2", table))?;
    for (rowid, url) in pending {
        if let Some(label) = source_site(&url) {
            update.execute(params![label, rowid])?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "translation_schema_tests.rs"]
mod tests;
