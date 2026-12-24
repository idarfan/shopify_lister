//! P1 migration 測試：舊結構（同 P0 盤點的 Windows 安裝版 DB）→ 新增表格與欄位、回填、冪等。

use super::super::{init_schema, save_scrape_cache_in, upsert_product_in};
use super::*;
use crate::models::{ListedProduct, ScrapedProduct};

/// P0 盤點時 Windows 安裝版的結構（沒有 source_url／source_site、沒有翻譯表）
const LEGACY_SCHEMA: &str = "
CREATE TABLE listed_products (id TEXT PRIMARY KEY, amazon_url TEXT NOT NULL, title TEXT NOT NULL,
  description_text TEXT NOT NULL, price_jpy REAL NOT NULL, multiplier REAL NOT NULL, weight_kg REAL NOT NULL,
  forwarding_fee_twd REAL NOT NULL, domestic_shipping_twd REAL NOT NULL, final_price_twd REAL NOT NULL,
  image_urls_json TEXT NOT NULL, updated_at TEXT NOT NULL,
  jpy_to_twd_rate REAL NOT NULL DEFAULT 0.215, field_overrides_json TEXT NOT NULL DEFAULT '{}');
CREATE TABLE scrape_cache (normalized_url TEXT PRIMARY KEY, raw_url TEXT NOT NULL, title TEXT NOT NULL,
  price_jpy REAL NOT NULL, description_text TEXT NOT NULL, weight_kg REAL NOT NULL,
  image_urls_json TEXT NOT NULL, cached_at TEXT NOT NULL, scraper_version INTEGER NOT NULL DEFAULT 0);
CREATE TABLE app_kv_cache (k TEXT PRIMARY KEY, v TEXT NOT NULL, updated_at TEXT NOT NULL);
INSERT INTO listed_products (id, amazon_url, title, description_text, price_jpy, multiplier, weight_kg,
  forwarding_fee_twd, domestic_shipping_twd, final_price_twd, image_urls_json, updated_at) VALUES
  ('1', 'https://www.amazon.co.jp/dp/B0D4C8KZ3Q/ref=x?th=1', 'A', '', 3780, 1.5, 0.86, 0, 0, 0, '[]', '2026-12-03'),
  ('2', 'https://www.example.com/item/9', 'B', '', 100, 1.5, 0, 0, 0, 0, '[]', '2026-12-03');
INSERT INTO scrape_cache VALUES ('https://www.amazon.co.jp/dp/B084DRZ4JQ',
  'https://www.amazon.co.jp/dp/B084DRZ4JQ?th=1', 'C', 0, '', 0, '[]', '2026-12-05', 2);
INSERT INTO app_kv_cache VALUES ('jpy_to_twd_rate', '0.215', '2026-12-03');
";

const ALL_TABLES: [&str; 7] = [
    "listed_products", "scrape_cache", "app_kv_cache",
    "translation_products", "product_images", "translations", "image_text_blocks",
];

fn legacy_conn() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(LEGACY_SCHEMA).unwrap();
    conn
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {}", table), [], |r| r.get(0)).unwrap()
}

fn has_column(conn: &Connection, table: &str, column: &str) -> bool {
    conn.prepare(&format!("SELECT 1 FROM pragma_table_info('{}') WHERE name = ?1", table))
        .unwrap()
        .exists(params![column])
        .unwrap()
}

fn source_of(conn: &Connection, sql: &str) -> (Option<String>, Option<String>) {
    conn.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
}

#[test]
fn migration_twice_keeps_rows_and_adds_structure() {
    let conn = legacy_conn();
    let before: Vec<i64> = ALL_TABLES[..3].iter().map(|t| count(&conn, t)).collect();
    init_schema(&conn).unwrap();
    init_schema(&conn).unwrap(); // 第二次也要成功（冪等）
    let after: Vec<i64> = ALL_TABLES[..3].iter().map(|t| count(&conn, t)).collect();
    assert_eq!(before, after, "既有各表列數不變");
    for table in &ALL_TABLES[3..] {
        assert_eq!(count(&conn, table), 0, "{} 應為新建的空表", table);
    }
    for (table, _) in SOURCE_TABLES {
        assert!(has_column(&conn, table, "source_url"), "{}.source_url", table);
        assert!(has_column(&conn, table, "source_site"), "{}.source_site", table);
    }
}

#[test]
fn backfill_source_url_and_site() {
    let conn = legacy_conn();
    init_schema(&conn).unwrap();
    assert_eq!(
        source_of(&conn, "SELECT source_url, source_site FROM listed_products WHERE id = '1'"),
        (Some("https://www.amazon.co.jp/dp/B0D4C8KZ3Q/ref=x?th=1".into()), Some("amazon.co.jp".into()))
    );
    assert_eq!(
        source_of(&conn, "SELECT source_url, source_site FROM listed_products WHERE id = '2'"),
        (Some("https://www.example.com/item/9".into()), None),
        "不認得的網站：網址照填、標籤留 NULL"
    );
    assert_eq!(
        source_of(&conn, "SELECT source_url, source_site FROM scrape_cache"),
        (Some("https://www.amazon.co.jp/dp/B084DRZ4JQ?th=1".into()), Some("amazon.co.jp".into()))
    );
    let filled: i64 = conn
        .query_row("SELECT COUNT(*) FROM listed_products WHERE source_url IS NOT NULL", [], |r| r.get(0))
        .unwrap();
    let original: i64 = conn
        .query_row("SELECT COUNT(*) FROM listed_products WHERE amazon_url IS NOT NULL", [], |r| r.get(0))
        .unwrap();
    assert_eq!(filled, original);
}

#[test]
fn check_constraints_reject_unknown_values() {
    let conn = legacy_conn();
    init_schema(&conn).unwrap();
    // rusqlite bundled 預設 SQLITE_DEFAULT_FOREIGN_KEYS=1：外鍵會檢查
    assert!(conn
        .execute("INSERT INTO translations (product_key, section, source_hash, status) VALUES ('none', 'features', 'h', 'draft')", [])
        .is_err(), "沒有 translation_products 的商品不能寫翻譯");
    conn.execute("INSERT INTO translation_products (product_key, source_url) VALUES ('k', 'https://www.amazon.co.jp/dp/K')", [])
        .unwrap();
    let insert = |section: &str, status: &str| {
        conn.execute(
            "INSERT INTO translations (product_key, section, source_hash, status) VALUES ('k', ?1, 'h', ?2)",
            params![section, status],
        )
    };
    assert!(insert("features", "published").is_err(), "D4：published 已移除");
    assert!(insert("title", "draft").is_err(), "section 只允許四種");
    assert!(insert("features", "draft").is_ok());
    assert!(insert("features", "approved").is_err(), "同商品同段落只有一筆");
    assert!(conn
        .execute("INSERT INTO product_images (product_key, idx, url, local_path) VALUES ('k', 0, 'u', 'p')", [])
        .is_err(), "idx 從 1 起");
}

#[test]
fn new_writes_fill_source_columns() {
    let conn = Connection::open_in_memory().unwrap();
    init_schema(&conn).unwrap();
    let scraped = ScrapedProduct {
        title: "t".into(),
        price_jpy: 1.0,
        description_text: String::new(),
        weight_kg: 0.0,
        image_urls: vec![],
    };
    save_scrape_cache_in(&conn, "https://www.amazon.co.jp/dp/B084DRZ4JQ?th=1", &scraped, 3).unwrap();
    assert_eq!(
        source_of(&conn, "SELECT source_url, source_site FROM scrape_cache"),
        (Some("https://www.amazon.co.jp/dp/B084DRZ4JQ?th=1".into()), Some("amazon.co.jp".into()))
    );
    let item = ListedProduct {
        id: "9".into(),
        amazon_url: "https://amazon.co.jp/dp/B0D4C8KZ3Q".into(),
        title: "t".into(),
        description_text: String::new(),
        price_jpy: 1.0,
        jpy_to_twd_rate: 0.215,
        multiplier: 1.0,
        weight_kg: 0.0,
        forwarding_fee_twd: 0.0,
        domestic_shipping_twd: 0.0,
        final_price_twd: 0.0,
        image_urls: vec![],
        shopify_field_overrides: Default::default(),
        updated_at: "2026-12-06".into(),
    };
    upsert_product_in(&conn, &item).unwrap();
    upsert_product_in(&conn, &ListedProduct { amazon_url: "https://www.example.com/x".into(), ..item }).unwrap();
    assert_eq!(
        source_of(&conn, "SELECT source_url, source_site FROM listed_products WHERE id = '9'"),
        (Some("https://www.example.com/x".into()), None),
        "改網址時兩欄跟著更新"
    );
}

/// P1 驗收：在 Windows 安裝版 DB 的**副本**上跑 migration 兩次。
/// 執行：`P1_DB_COPY=<副本路徑> cargo test p1_migrate_db_copy -- --ignored --nocapture`
#[test]
#[ignore = "需要 DB 副本路徑（P1_DB_COPY）"]
fn p1_migrate_db_copy() {
    let path = std::env::var("P1_DB_COPY").expect("請設定 P1_DB_COPY");
    assert!(!path.contains("AppData"), "只能在副本上執行，不可指向安裝目錄");
    let conn = Connection::open(&path).unwrap();
    let existing = |c: &Connection| -> Vec<(String, i64)> {
        ALL_TABLES[..3].iter().map(|t| (t.to_string(), count(c, t))).collect()
    };
    let before = existing(&conn);
    println!("before: {:?}", before);
    for round in 1..=2 {
        init_schema(&conn).unwrap();
        println!("migration round {} ok", round);
    }
    let after = existing(&conn);
    println!("after:  {:?}", after);
    assert_eq!(before, after);
    for (table, url_column) in SOURCE_TABLES {
        let q = |sql: String| -> i64 { conn.query_row(&sql, [], |r| r.get(0)).unwrap() };
        let filled = q(format!("SELECT COUNT(*) FROM {} WHERE source_url IS NOT NULL", table));
        let original = q(format!("SELECT COUNT(*) FROM {} WHERE {} IS NOT NULL", table, url_column));
        let amazon = q(format!("SELECT COUNT(*) FROM {} WHERE source_site = 'amazon.co.jp'", table));
        println!("{}: source_url 非 NULL {} / {} 非 NULL {} / source_site=amazon.co.jp {}", table, filled, url_column, original, amazon);
        assert_eq!(filled, original);
    }
}

#[test]
fn p6_columns_added_once_with_types() {
    let conn = legacy_conn();
    init_schema(&conn).unwrap();
    init_schema(&conn).unwrap();
    let col_type = |table: &str, column: &str| -> String {
        conn.query_row(
            &format!("SELECT type FROM pragma_table_info('{}') WHERE name = ?1", table),
            params![column],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(col_type("product_images", "replacement_path"), "TEXT");
    assert_eq!(col_type("image_text_blocks", "include_in_description"), "INTEGER");
    assert_eq!(col_type("product_images", "use_original"), "INTEGER");
}

#[test]
fn p6_source_label_queries() {
    let conn = legacy_conn();
    init_schema(&conn).unwrap();
    // 舊資料回填：id 1 是 amazon.co.jp、id 2 是 example.com（NULL，不列）
    let sites = super::super::listed_source_sites_in(&conn).unwrap();
    assert_eq!(sites.get("1").map(String::as_str), Some("amazon.co.jp"));
    assert!(!sites.contains_key("2"), "NULL 不列，介面不顯示標籤");
    let cached = super::super::scrape_source_site_in(&conn, "https://www.amazon.co.jp/dp/B084DRZ4JQ?th=1");
    assert_eq!(cached.as_deref(), Some("amazon.co.jp"));
    assert_eq!(super::super::scrape_source_site_in(&conn, "https://www.amazon.co.jp/dp/NOPE"), None);
}

/// 別的連線正在寫入（例如背景翻譯）時，開 DB 要等它寫完，不能立刻回「database is locked」（0.5.2 實測錯誤）
#[test]
fn open_db_waits_for_other_writer() {
    let dir = std::env::temp_dir().join(format!("busy_{}", crate::test_dirs::run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("products.db");
    let _ = std::fs::remove_file(&path);
    drop(crate::db::open_db(&path).unwrap());
    let writer = Connection::open(&path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE; UPDATE listed_products SET title = title;").unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        writer.execute_batch("COMMIT").unwrap();
    });
    let opened = crate::db::open_db(&path);
    release.join().unwrap();
    assert!(opened.is_ok(), "{:?}", opened.err());
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
}
