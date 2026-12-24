use super::*;

fn fresh_db(name: &str) -> Connection {
    let dir = std::env::temp_dir().join(format!("vendor_store_{}_{}", name, crate::test_dirs::run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.db");
    let _ = std::fs::remove_file(&path);
    crate::db::open_db(&path).unwrap()
}

#[test]
fn reads_translation_source_then_scrape_cache_and_skips_missing() {
    let conn = fresh_db("src");
    let key = "https://www.amazon.co.jp/dp/B0HFJBNHFL";
    assert!(raw_vendor_sources(&conn, key).is_empty(), "都沒有就空的，不報錯");
    conn.execute(
        "INSERT INTO scrape_cache (normalized_url, raw_url, title, price_jpy, description_text, weight_kg, image_urls_json, cached_at)
         VALUES (?1, ?1, 't', 1, '- **ブランド**：Vireon', 0.5, '[]', 'now')",
        params![key],
    )
    .unwrap();
    assert_eq!(raw_vendor_sources(&conn, key), ["- **ブランド**：Vireon"]);
    conn.execute("INSERT INTO translation_products (product_key, source_url) VALUES (?1, ?1)", params![key]).unwrap();
    conn.execute(
        "INSERT INTO translations (product_key, section, source_hash, source_text, status)
         VALUES (?1, 'specs', 'h', '- **ブランド**：Vireon\n- **メーカー**：Vireon', 'draft')",
        params![key],
    )
    .unwrap();
    let got = raw_vendor_sources(&conn, key);
    assert_eq!(got.len(), 2);
    assert!(got[0].contains("メーカー"), "翻譯原文排第一");
    assert!(raw_vendor_sources(&conn, "https://www.amazon.co.jp/dp/OTHER").is_empty());
}

#[test]
fn alias_saved_and_read_back_overwrites() {
    let conn = fresh_db("alias");
    assert!(vendor_aliases(&conn).is_empty());
    save_vendor_alias(&conn, "かごめ", "KAGOME").unwrap();
    save_vendor_alias(&conn, "ぎんやんま", "Ginyanma").unwrap();
    save_vendor_alias(&conn, "かごめ", " Kagome ").unwrap();
    let all = vendor_aliases(&conn);
    assert_eq!(all.len(), 2);
    assert_eq!(all["かごめ"], "Kagome");
    assert_eq!(cached_shop_name(&conn), None, "對照不會被當成店名");
}

#[test]
fn shop_name_cached_and_replaced() {
    // P1 決定 3 第 1 點：成功讀到就存，下次讀不到時用
    let conn = fresh_db("shop");
    assert_eq!(cached_shop_name(&conn), None);
    save_shop_name(&conn, "我的商店").unwrap();
    save_shop_name(&conn, " 測試小店 ").unwrap();
    assert_eq!(cached_shop_name(&conn).as_deref(), Some("測試小店"));
    assert!(vendor_aliases(&conn).is_empty(), "店名不算對照");
}
