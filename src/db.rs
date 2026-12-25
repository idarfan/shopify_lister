pub mod category_store;
pub mod image_text_store;
pub mod listed_handle_store;
pub mod listing_sync_store;
pub mod opener_store;
pub mod product_seo_store;
pub mod translation_store;
pub mod vendor_store;
pub mod x_posts_store;
mod translation_schema;

use crate::amazon::SCRAPER_VERSION;
use crate::models::{normalize_amazon_url, ListedProduct, ScrapedProduct};
use crate::source_site::source_site;
use anyhow::Result;
use chrono::Local;
use rusqlite::{params, Connection};
use std::collections::BTreeMap;

/// 相對於工作目錄（安裝目錄）
pub const DB_PATH: &str = "products.db";

/// 別的連線（例如背景翻譯）正在寫入時，最多等這麼久再放棄（預設 0＝立刻回「database is locked」）
const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

fn open_connection() -> Result<Connection> {
    open_db(std::path::Path::new(DB_PATH))
}

/// 開啟指定的資料庫並確保 schema（翻譯背景工作與測試用）
pub fn open_db(path: &std::path::Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    init_schema(&conn)?;
    Ok(conn)
}

fn init_schema(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS listed_products (
            id TEXT PRIMARY KEY,
            amazon_url TEXT NOT NULL,
            title TEXT NOT NULL,
            description_text TEXT NOT NULL,
            price_jpy REAL NOT NULL,
            jpy_to_twd_rate REAL NOT NULL DEFAULT 0.215,
            multiplier REAL NOT NULL,
            weight_kg REAL NOT NULL,
            forwarding_fee_twd REAL NOT NULL,
            domestic_shipping_twd REAL NOT NULL,
            final_price_twd REAL NOT NULL,
            image_urls_json TEXT NOT NULL,
            field_overrides_json TEXT NOT NULL DEFAULT '{}',
            updated_at TEXT NOT NULL
        )",
        [],
    )?;
    let _ = conn.execute(
        "ALTER TABLE listed_products ADD COLUMN jpy_to_twd_rate REAL NOT NULL DEFAULT 0.215",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE listed_products ADD COLUMN field_overrides_json TEXT NOT NULL DEFAULT '{}'",
        [],
    );
    listed_handle_store::migrate(conn);

    conn.execute(
        "CREATE TABLE IF NOT EXISTS scrape_cache (
            normalized_url TEXT PRIMARY KEY,
            raw_url TEXT NOT NULL,
            title TEXT NOT NULL,
            price_jpy REAL NOT NULL,
            description_text TEXT NOT NULL,
            weight_kg REAL NOT NULL,
            image_urls_json TEXT NOT NULL,
            cached_at TEXT NOT NULL
        )",
        [],
    )?;

    ensure_scraper_version_column(conn)?;

    conn.execute(
        "CREATE TABLE IF NOT EXISTS app_kv_cache (
            k TEXT PRIMARY KEY,
            v TEXT NOT NULL,
            updated_at TEXT NOT NULL
        )",
        [],
    )?;

    translation_schema::ensure_translation_schema(conn)?;
    x_posts_store::ensure_x_posts_schema(conn)?;
    category_store::ensure_category_schema(conn)?;
    Ok(())
}

/// 舊資料庫（含安裝時搬來的 12/1 版）沒有 scraper_version 欄位：補上，既有列為 0（＝舊版快取，讀取時視為沒有快取）
fn ensure_scraper_version_column(conn: &Connection) -> Result<()> {
    let has_column = conn
        .prepare("SELECT 1 FROM pragma_table_info('scrape_cache') WHERE name = 'scraper_version'")?
        .exists([])?;
    if !has_column {
        conn.execute(
            "ALTER TABLE scrape_cache ADD COLUMN scraper_version INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    Ok(())
}

/// 讀快取；爬蟲版本不同的舊快取視為沒有快取（SPEC-amazon-scraper 規格 4）
pub fn get_cached_scrape(url: &str) -> Result<Option<(ScrapedProduct, String)>> {
    get_cached_scrape_in(&open_connection()?, url, SCRAPER_VERSION)
}

fn get_cached_scrape_in(
    conn: &Connection,
    url: &str,
    version: i64,
) -> Result<Option<(ScrapedProduct, String)>> {
    let norm = normalize_amazon_url(url);
    let mut stmt = conn.prepare(
        "SELECT title, price_jpy, description_text, weight_kg, image_urls_json, cached_at
         FROM scrape_cache
         WHERE normalized_url = ?1 AND scraper_version = ?2",
    )?;
    let mut rows = stmt.query(params![norm, version])?;
    if let Some(row) = rows.next()? {
        let urls_json: String = row.get(4)?;
        let image_urls: Vec<String> = serde_json::from_str(&urls_json).unwrap_or_default();
        let cached_at: String = row.get(5)?;
        Ok(Some((
            ScrapedProduct {
                title: row.get(0)?,
                price_jpy: row.get(1)?,
                description_text: row.get(2)?,
                weight_kg: row.get(3)?,
                image_urls,
            },
            cached_at,
        )))
    } else {
        Ok(None)
    }
}

pub fn save_scrape_cache(url: &str, p: &ScrapedProduct) -> Result<()> {
    save_scrape_cache_in(&open_connection()?, url, p, SCRAPER_VERSION)
}

fn save_scrape_cache_in(conn: &Connection, url: &str, p: &ScrapedProduct, version: i64) -> Result<()> {
    let norm = normalize_amazon_url(url);
    let urls_json = serde_json::to_string(&p.image_urls)?;
    let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    conn.execute(
        "INSERT INTO scrape_cache (
            normalized_url, raw_url, title, price_jpy, description_text,
            weight_kg, image_urls_json, cached_at, scraper_version, source_url, source_site
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?2, ?10)
        ON CONFLICT(normalized_url) DO UPDATE SET
            scraper_version = excluded.scraper_version,
            raw_url = excluded.raw_url,
            source_url = excluded.source_url,
            source_site = excluded.source_site,
            title = excluded.title,
            price_jpy = excluded.price_jpy,
            description_text = excluded.description_text,
            weight_kg = excluded.weight_kg,
            image_urls_json = excluded.image_urls_json,
            cached_at = excluded.cached_at",
        params![
            norm,
            url.trim(),
            p.title,
            p.price_jpy,
            p.description_text,
            p.weight_kg,
            urls_json,
            now,
            version,
            source_site(url)
        ],
    )?;
    Ok(())
}

/// 來源標籤（translation-spec P6）：抓取快取裡這個網址的 `source_site`；沒有或 NULL 時 None
pub fn scrape_source_site(url: &str) -> Option<String> {
    scrape_source_site_in(&open_connection().ok()?, url)
}

fn scrape_source_site_in(conn: &Connection, url: &str) -> Option<String> {
    conn.query_row(
        "SELECT source_site FROM scrape_cache WHERE normalized_url = ?1",
        params![normalize_amazon_url(url)],
        |row| row.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
}

/// 來源標籤（P6）：已上架商品 id → `source_site`（NULL 的不列）
pub fn listed_source_sites() -> std::collections::HashMap<String, String> {
    open_connection().and_then(|c| listed_source_sites_in(&c)).unwrap_or_default()
}

fn listed_source_sites_in(conn: &Connection) -> Result<std::collections::HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT id, source_site FROM listed_products WHERE source_site IS NOT NULL")?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn clear_all_scrape_cache() -> Result<usize> {
    let conn = open_connection()?;
    let count = conn.execute("DELETE FROM scrape_cache", [])?;
    Ok(count)
}

pub fn get_scrape_cache_count() -> usize {
    open_connection()
        .and_then(|conn| {
            let count = conn.query_row("SELECT COUNT(*) FROM scrape_cache", [], |row| {
                row.get::<_, i64>(0)
            })?;
            Ok(count)
        })
        .unwrap_or(0) as usize
}

pub fn get_cached_rate() -> Option<(f64, String)> {
    let conn = open_connection().ok()?;
    conn.query_row(
        "SELECT v, updated_at FROM app_kv_cache WHERE k = 'jpy_to_twd_rate'",
        [],
        |row| {
            let v_str: String = row.get(0)?;
            let ts: String = row.get(1)?;
            Ok((v_str.parse::<f64>().unwrap_or(0.215), ts))
        },
    )
    .ok()
}

pub fn save_cached_rate(rate: f64) {
    if let Ok(conn) = open_connection() {
        let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let _ = conn.execute(
            "INSERT INTO app_kv_cache (k, v, updated_at) VALUES ('jpy_to_twd_rate', ?1, ?2)
             ON CONFLICT(k) DO UPDATE SET v = excluded.v, updated_at = excluded.updated_at",
            params![format!("{:.6}", rate), now],
        );
    }
}

pub fn get_all_products() -> Result<Vec<ListedProduct>> {
    get_all_products_in(&open_connection()?)
}

pub(crate) fn get_all_products_in(conn: &Connection) -> Result<Vec<ListedProduct>> {
    let mut stmt = conn.prepare(
        "SELECT id, amazon_url, title, description_text, price_jpy, jpy_to_twd_rate,
                multiplier, weight_kg, forwarding_fee_twd, domestic_shipping_twd,
                final_price_twd, image_urls_json, field_overrides_json, updated_at
         FROM listed_products
         ORDER BY updated_at DESC",
    )?;

    let rows = stmt.query_map([], |row| {
        let urls_json: String = row.get(11)?;
        let image_urls: Vec<String> = serde_json::from_str(&urls_json).unwrap_or_default();
        let overrides_json: String = row.get(12).unwrap_or_else(|_| "{}".to_string());
        let shopify_field_overrides: BTreeMap<usize, String> =
            serde_json::from_str(&overrides_json).unwrap_or_default();

        Ok(ListedProduct {
            id: row.get(0)?,
            amazon_url: row.get(1)?,
            title: row.get(2)?,
            description_text: row.get(3)?,
            price_jpy: row.get(4)?,
            jpy_to_twd_rate: row.get(5)?,
            multiplier: row.get(6)?,
            weight_kg: row.get(7)?,
            forwarding_fee_twd: row.get(8)?,
            domestic_shipping_twd: row.get(9)?,
            final_price_twd: row.get(10)?,
            image_urls,
            shopify_field_overrides,
            updated_at: row.get(13)?,
        })
    })?;

    let mut products = Vec::new();
    for item in rows {
        products.push(item?);
    }
    Ok(products)
}

pub fn upsert_product(item: &ListedProduct) -> Result<()> {
    upsert_product_in(&open_connection()?, item)
}

pub(crate) fn upsert_product_in(conn: &Connection, item: &ListedProduct) -> Result<()> {
    let urls_json = serde_json::to_string(&item.image_urls)?;
    let overrides_json = serde_json::to_string(&item.shopify_field_overrides)?;

    conn.execute(
        "INSERT INTO listed_products (
            id, amazon_url, title, description_text, price_jpy, jpy_to_twd_rate,
            multiplier, weight_kg, forwarding_fee_twd, domestic_shipping_twd,
            final_price_twd, image_urls_json, field_overrides_json, updated_at,
            source_url, source_site
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?2, ?15)
        ON CONFLICT(id) DO UPDATE SET
            amazon_url = excluded.amazon_url,
            source_url = excluded.source_url,
            source_site = excluded.source_site,
            title = excluded.title,
            description_text = excluded.description_text,
            price_jpy = excluded.price_jpy,
            jpy_to_twd_rate = excluded.jpy_to_twd_rate,
            multiplier = excluded.multiplier,
            weight_kg = excluded.weight_kg,
            forwarding_fee_twd = excluded.forwarding_fee_twd,
            domestic_shipping_twd = excluded.domestic_shipping_twd,
            final_price_twd = excluded.final_price_twd,
            image_urls_json = excluded.image_urls_json,
            field_overrides_json = excluded.field_overrides_json,
            updated_at = excluded.updated_at",
        params![
            item.id,
            item.amazon_url,
            item.title,
            item.description_text,
            item.price_jpy,
            item.jpy_to_twd_rate,
            item.multiplier,
            item.weight_kg,
            item.forwarding_fee_twd,
            item.domestic_shipping_twd,
            item.final_price_twd,
            urls_json,
            overrides_json,
            item.updated_at,
            source_site(&item.amazon_url),
        ],
    )?;
    Ok(())
}

pub fn delete_product(id: &str) -> Result<()> {
    let conn = open_connection()?;
    conn.execute("DELETE FROM listed_products WHERE id = ?1", params![id])?;
    Ok(())
}

#[cfg(test)]
mod scrape_cache_tests {
    use super::*;

    const URL: &str = "https://www.amazon.co.jp/dp/B0D4C8KZ3Q";

    fn product() -> ScrapedProduct {
        ScrapedProduct {
            title: "商品".to_owned(),
            price_jpy: 3780.0,
            description_text: "## 商品特色\n- a".to_owned(),
            weight_kg: 0.86,
            image_urls: vec!["https://m.media-amazon.com/images/I/A.jpg".to_owned()],
        }
    }

    #[test]
    fn cache_hit_requires_same_scraper_version() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        save_scrape_cache_in(&conn, URL, &product(), 1).unwrap();
        assert!(get_cached_scrape_in(&conn, URL, 2).unwrap().is_none(), "舊版快取不可命中");
        save_scrape_cache_in(&conn, URL, &product(), 2).unwrap();
        let (p, _) = get_cached_scrape_in(&conn, URL, 2).unwrap().expect("同版本應命中");
        assert_eq!(p.image_urls, product().image_urls);
    }

    #[test]
    fn legacy_table_gets_version_column_and_old_rows_miss() {
        // 12/1 舊版資料庫：scrape_cache 沒有 scraper_version 欄位
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE scrape_cache (normalized_url TEXT PRIMARY KEY, raw_url TEXT NOT NULL,
               title TEXT NOT NULL, price_jpy REAL NOT NULL, description_text TEXT NOT NULL,
               weight_kg REAL NOT NULL, image_urls_json TEXT NOT NULL, cached_at TEXT NOT NULL);
             INSERT INTO scrape_cache VALUES ('https://www.amazon.co.jp/dp/B0D4C8KZ3Q', 'x', '舊',
               3780, '- 舊說明', 0.86, '[]', '2026-12-01 18:53:43');",
        )
        .unwrap();
        init_schema(&conn).unwrap();
        init_schema(&conn).unwrap(); // 重複開啟不出錯
        assert!(get_cached_scrape_in(&conn, URL, SCRAPER_VERSION).unwrap().is_none());
    }
}
