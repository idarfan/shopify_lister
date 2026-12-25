//! 已上架商品在 Shopify 的網址代碼（Handle）。
//! 使用者 2026-12-17 裁示：建立時存下來，之後「重新上架」一律用存的那個，避免規則或關鍵字變了變成重複商品。
//! 只在還沒有值時寫入；一般存檔（upsert_product）不碰這一欄。

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;

/// 61 欄 #01 Handle
pub const FIELD_HANDLE: usize = 1;

/// 舊資料庫補欄位（已存在就略過）
pub(crate) fn migrate(conn: &Connection) {
    let _ = conn.execute("ALTER TABLE listed_products ADD COLUMN shopify_handle TEXT NULL", []);
}

/// 這件商品存下來的網址代碼；沒有就 None
pub fn listed_handle(conn: &Connection, id: &str) -> Result<Option<String>> {
    let handle: Option<Option<String>> = conn
        .query_row("SELECT shopify_handle FROM listed_products WHERE id = ?1", params![id], |r| r.get(0))
        .optional()?;
    Ok(handle.flatten().filter(|h| !h.trim().is_empty()))
}

/// 用正規化後的 Amazon 網址（`normalize_amazon_url`）找這件商品存的網址代碼；沒有就 None。
/// Threads 串文附商品連結用（x-post 規格裁示 70）。
pub fn handle_for_product_key(conn: &Connection, product_key: &str) -> Result<Option<String>> {
    let mut stmt = conn.prepare("SELECT amazon_url, shopify_handle FROM listed_products WHERE shopify_handle IS NOT NULL")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (url, handle) = row?;
        if crate::models::normalize_amazon_url(&url) == product_key && !handle.trim().is_empty() {
            return Ok(Some(handle.trim().to_owned()));
        }
    }
    Ok(None)
}

/// 還沒有存網址代碼才寫入；回傳是否有寫入（已有值或沒有這件商品都回 false）
pub fn remember_handle_if_missing(conn: &Connection, id: &str, handle: &str) -> Result<bool> {
    let handle = handle.trim();
    if handle.is_empty() {
        return Ok(false);
    }
    let changed = conn.execute(
        "UPDATE listed_products SET shopify_handle = ?2
         WHERE id = ?1 AND (shopify_handle IS NULL OR trim(shopify_handle) = '')",
        params![id, handle],
    )?;
    Ok(changed > 0)
}

/// 重新上架後把本機記的名稱改成商店現在的名稱（使用者有時會在後台改名稱）
pub fn set_listed_title(conn: &Connection, id: &str, title: &str) -> Result<()> {
    conn.execute(
        "UPDATE listed_products SET title = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, title, crate::models::ListedProduct::now_timestamp()],
    )?;
    Ok(())
}

/// 把存下來的網址代碼放進 #01；使用者自己覆寫的 #01 優先。回傳新的 map，不改原本的。
pub fn overrides_with_stored_handle(overrides: &BTreeMap<usize, String>, stored: Option<&str>) -> BTreeMap<usize, String> {
    let mut out = overrides.clone();
    let user_set = out.get(&FIELD_HANDLE).is_some_and(|v| !v.trim().is_empty());
    if let (false, Some(h)) = (user_set, stored) {
        out.insert(FIELD_HANDLE, h.to_owned());
    }
    out
}

/// 同一個來源的上架紀錄：(listed_products.id, Shopify 商品 ID, 網址代碼)
pub type SourceRecord = (String, Option<String>, Option<String>);

/// 同一個 Amazon 網址（比對 `normalize_amazon_url`）的其他上架紀錄：(id, Shopify 商品 ID, 網址代碼)。
/// 上架欄位 P3 防重複建立用；`exclude_id` 是這次按「建立」的那筆
pub fn same_source_records(conn: &Connection, amazon_url: &str, exclude_id: &str) -> Result<Vec<SourceRecord>> {
    let key = crate::models::normalize_amazon_url(amazon_url);
    let mut stmt = conn.prepare("SELECT id, amazon_url, shopify_product_id, shopify_handle FROM listed_products WHERE id <> ?1")?;
    let rows = stmt.query_map(params![exclude_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, url, gid, handle) = row?;
        if crate::models::normalize_amazon_url(&url) == key {
            let blank_none = |v: Option<String>| v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
            out.push((id, blank_none(gid), blank_none(handle)));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_db;
    use std::path::Path;

    fn seed(conn: &Connection, id: &str) {
        conn.execute(
            "INSERT INTO listed_products (id, amazon_url, title, description_text, price_jpy, multiplier, weight_kg,
                forwarding_fee_twd, domestic_shipping_twd, final_price_twd, image_urls_json, updated_at)
             VALUES (?1, 'https://www.amazon.co.jp/dp/B0TEST0001', 't', 'd', 1, 1, 1, 1, 1, 1, '[]', 'now')",
            params![id],
        )
        .unwrap();
    }

    #[test]
    fn handle_saved_once_and_never_replaced() {
        let conn = open_db(Path::new(":memory:")).unwrap();
        seed(&conn, "p1");
        assert_eq!(listed_handle(&conn, "p1").unwrap(), None);
        assert!(remember_handle_if_missing(&conn, "p1", "bear-spray-b0test0001").unwrap());
        // 之後關鍵字變了、規則變了：存的不換
        assert!(!remember_handle_if_missing(&conn, "p1", "other-keywords-b0test0001").unwrap());
        assert_eq!(listed_handle(&conn, "p1").unwrap().as_deref(), Some("bear-spray-b0test0001"));
        // 空值不寫；沒有這件商品不報錯
        assert!(!remember_handle_if_missing(&conn, "p1", "  ").unwrap());
        assert!(!remember_handle_if_missing(&conn, "nope", "x").unwrap());
        assert_eq!(listed_handle(&conn, "nope").unwrap(), None);
    }

    #[test]
    fn upsert_product_keeps_stored_handle() {
        let conn = open_db(Path::new(":memory:")).unwrap();
        seed(&conn, "p1");
        remember_handle_if_missing(&conn, "p1", "kept-handle").unwrap();
        let mut item = crate::db::get_all_products_in(&conn).unwrap().remove(0);
        item.title = "改了標題".into();
        crate::db::upsert_product_in(&conn, &item).unwrap();
        assert_eq!(listed_handle(&conn, "p1").unwrap().as_deref(), Some("kept-handle"), "一般存檔不可洗掉");
    }

    #[test]
    fn handle_found_by_normalized_amazon_url() {
        let conn = open_db(Path::new(":memory:")).unwrap();
        seed(&conn, "p1");
        let key = crate::models::normalize_amazon_url("https://www.amazon.co.jp/gp/product/B0TEST0001/ref=x?th=1");
        assert_eq!(handle_for_product_key(&conn, &key).unwrap(), None, "還沒存代碼");
        remember_handle_if_missing(&conn, "p1", "bear-spray-b0test0001").unwrap();
        assert_eq!(handle_for_product_key(&conn, &key).unwrap().as_deref(), Some("bear-spray-b0test0001"));
        assert_eq!(handle_for_product_key(&conn, "https://www.amazon.co.jp/dp/B0OTHER001").unwrap(), None);
    }

    #[test]
    fn set_listed_title_keeps_handle() {
        let conn = open_db(Path::new(":memory:")).unwrap();
        seed(&conn, "p1");
        remember_handle_if_missing(&conn, "p1", "h1").unwrap();
        set_listed_title(&conn, "p1", "後台改過的名稱").unwrap();
        let item = crate::db::get_all_products_in(&conn).unwrap().remove(0);
        assert_eq!(item.title, "後台改過的名稱");
        assert_eq!(listed_handle(&conn, "p1").unwrap().as_deref(), Some("h1"));
    }

    #[test]
    fn stored_handle_fills_field_one_unless_user_overrode() {
        let none = BTreeMap::new();
        assert_eq!(overrides_with_stored_handle(&none, Some("h")).get(&1).map(String::as_str), Some("h"));
        assert!(overrides_with_stored_handle(&none, None).is_empty());
        let mut user = BTreeMap::new();
        user.insert(1, "my-own".to_owned());
        user.insert(44, "t".to_owned());
        let out = overrides_with_stored_handle(&user, Some("h"));
        assert_eq!(out.get(&1).map(String::as_str), Some("my-own"));
        assert_eq!(out.get(&44).map(String::as_str), Some("t"));
        assert_eq!(user.len(), 2, "原本的 map 不變");
    }

    #[test]
    fn same_source_records_match_normalized_url_and_skip_this_one() {
        let conn = open_db(Path::new(":memory:")).unwrap();
        seed(&conn, "old");
        seed(&conn, "now");
        seed(&conn, "other");
        conn.execute("UPDATE listed_products SET amazon_url = 'https://www.amazon.co.jp/dp/B0OTHER001' WHERE id = 'other'", []).unwrap();
        conn.execute("UPDATE listed_products SET shopify_product_id = 'gid://shopify/Product/1', shopify_handle = 'cup' WHERE id = 'old'", []).unwrap();
        // 查詢參數不同也算同一件（normalize_amazon_url）；這次這筆（now）不算
        let got = same_source_records(&conn, "https://www.amazon.co.jp/dp/B0TEST0001?th=1&psc=1", "now").unwrap();
        assert_eq!(got, vec![("old".to_owned(), Some("gid://shopify/Product/1".to_owned()), Some("cup".to_owned()))]);
        conn.execute("UPDATE listed_products SET shopify_product_id = '  ' WHERE id = 'old'", []).unwrap();
        let blank = same_source_records(&conn, "https://www.amazon.co.jp/dp/B0TEST0001", "now").unwrap();
        assert_eq!(blank[0].1, None, "空白當成沒有");
    }
}
