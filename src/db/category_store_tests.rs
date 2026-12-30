use super::*;
use crate::category::GID_PREFIX;

fn fresh_db(name: &str) -> Connection {
    let dir = std::env::temp_dir().join(format!("category_store_{}_{}", name, crate::test_dirs::run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    crate::db::open_db(&dir.join("t.db")).unwrap()
}

fn cat(short: &str, full: &str, leaf: bool) -> Category {
    let name = full.rsplit(" > ").next().unwrap().to_owned();
    Category { id: format!("{GID_PREFIX}{short}"), name, full_name: full.to_owned(), is_leaf: leaf }
}

fn seed_listed(conn: &Connection, id: &str) {
    conn.execute(
        "INSERT INTO listed_products (id, amazon_url, title, description_text, price_jpy, multiplier, weight_kg,
            forwarding_fee_twd, domestic_shipping_twd, final_price_twd, image_urls_json, updated_at)
         VALUES (?1, 'https://www.amazon.co.jp/dp/B0TEST0001', 't', 'd', 1, 1, 1, 1, 1, 1, '[]', 'now')",
        params![id],
    )
    .unwrap();
}

#[test]
fn category_saved_replaced_reloaded_and_cleared() {
    let conn = fresh_db("save");
    let key = "https://www.amazon.co.jp/dp/B0TEST0001";
    assert_eq!(load_category(&conn, key).unwrap(), None);
    let lamp = cat("sg-4-2-3", "體育用品 > 室外休閒 > 露營和健行 > 露營燈具", true);
    save_category(&conn, key, &lamp).unwrap();
    assert_eq!(load_category(&conn, key).unwrap(), Some(lamp));
    let lantern = cat("ha-15-16-1-3", "硬體 > 工具 > 手電筒/頭燈 > 手電筒 > 提燈", true);
    save_category(&conn, key, &lantern).unwrap();
    assert_eq!(load_category(&conn, key).unwrap(), Some(lantern), "再選一次就換掉");
    clear_category(&conn, key).unwrap();
    assert_eq!(load_category(&conn, key).unwrap(), None);
}

#[test]
fn non_leaf_or_bad_id_is_not_saved() {
    let conn = fresh_db("reject");
    let key = "k";
    let parent = cat("ha-15-16-1", "硬體 > 工具 > 手電筒/頭燈 > 手電筒", false);
    assert!(save_category(&conn, key, &parent).is_err());
    let mut bad = cat("sg-4-2-3", "體育用品 > 露營燈具", true);
    bad.id = "sg-4-2-3".to_owned();
    assert!(save_category(&conn, key, &bad).is_err());
    assert_eq!(load_category(&conn, key).unwrap(), None, "不合格的不留下任何紀錄");
}

#[test]
fn search_cache_roundtrip_including_empty_and_trimmed_term() {
    let conn = fresh_db("cache");
    assert_eq!(cached_search(&conn, "露營燈"), None);
    let list = vec![cat("sg-4-2-3", "體育用品 > 室外休閒 > 露營和健行 > 露營燈具", true)];
    save_search(&conn, " 露營燈 ", &list).unwrap();
    assert_eq!(cached_search(&conn, "露營燈"), Some(list));
    save_search(&conn, "象牙白", &[]).unwrap();
    assert_eq!(cached_search(&conn, "象牙白"), Some(vec![]), "查到 0 筆也記住");
}

#[test]
fn broken_cache_entry_is_treated_as_missing() {
    let conn = fresh_db("broken");
    conn.execute("INSERT INTO app_kv_cache (k, v, updated_at) VALUES ('category_search:zh-TW:壞掉', 'not json', 'now')", []).unwrap();
    assert_eq!(cached_search(&conn, "壞掉"), None);
}

#[test]
fn product_id_saved_on_listed_row_only() {
    let conn = fresh_db("pid");
    seed_listed(&conn, "p1");
    assert_eq!(product_id(&conn, "p1").unwrap(), None);
    assert!(save_product_id(&conn, "p1", "gid://shopify/Product/15667598721272").unwrap());
    assert_eq!(product_id(&conn, "p1").unwrap().as_deref(), Some("gid://shopify/Product/15667598721272"));
    assert!(!save_product_id(&conn, "nope", "gid://shopify/Product/1").unwrap(), "沒有這件商品回 false");
}

#[test]
fn schema_is_idempotent_and_only_adds() {
    let conn = fresh_db("idem");
    ensure_category_schema(&conn).unwrap();
    ensure_category_schema(&conn).unwrap();
    let cols: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('listed_products')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(cols.iter().filter(|c| *c == "shopify_product_id").count(), 1);
    assert!(cols.contains(&"shopify_handle".to_owned()), "既有欄位都還在");
}

#[test]
fn unsaved_listed_is_deleted_but_one_with_product_id_is_kept() {
    let conn = fresh_db("unsaved");
    seed_listed(&conn, "fill-only");
    seed_listed(&conn, "saved");
    seed_listed(&conn, "blank-id");
    save_product_id(&conn, "saved", "gid://shopify/Product/1").unwrap();
    conn.execute("UPDATE listed_products SET shopify_product_id = '  ' WHERE id = 'blank-id'", []).unwrap();
    // P7l：只填不存（按捨棄）的那筆沒有商品 ID → 刪；已儲存（有 ID）的不刪
    assert!(delete_unsaved_listed(&conn, "fill-only").unwrap());
    assert!(!delete_unsaved_listed(&conn, "saved").unwrap());
    assert!(delete_unsaved_listed(&conn, "blank-id").unwrap(), "空白 ID 也算沒有");
    assert!(!delete_unsaved_listed(&conn, "no-such").unwrap());
    let left: Vec<String> = conn
        .prepare("SELECT id FROM listed_products ORDER BY id").unwrap()
        .query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(left, vec!["saved".to_owned()]);
}
