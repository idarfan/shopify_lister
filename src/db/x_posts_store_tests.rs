use super::*;

fn mem() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    ensure_x_posts_schema(&conn).unwrap();
    conn
}

#[test]
fn schema_is_idempotent() {
    let conn = mem();
    ensure_x_posts_schema(&conn).unwrap();
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'x_posts'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1);
}

#[test]
fn no_record_means_no_notice() {
    assert_eq!(prior_fills(&mem(), "https://www.amazon.co.jp/dp/A").unwrap(), None);
}

#[test]
fn each_fill_adds_one_row_and_counts_per_product() {
    let conn = mem();
    let imgs = vec!["image_cache/a.png".to_owned(), "image_cache/b.png".to_owned()];
    record_x_post(&conn, "k1", "第一次", &imgs).unwrap();
    record_x_post(&conn, "k1", "第二次", &imgs).unwrap();
    record_x_post(&conn, "k2", "別件", &[]).unwrap();
    assert_eq!(prior_fills(&conn, "k1").unwrap().unwrap().count, 2);
    assert_eq!(prior_fills(&conn, "k2").unwrap().unwrap().count, 1);
    let json: String = conn.query_row("SELECT images_json FROM x_posts WHERE post_text = '第一次'", [], |r| r.get(0)).unwrap();
    assert_eq!(serde_json::from_str::<Vec<String>>(&json).unwrap(), imgs);
}

#[test]
fn notice_mentions_already_filled() {
    let n = duplicate_notice(&PriorFills { count: 1, last_filled_at: "2026-12-08 10:00:00".into() });
    assert!(n.contains("此商品已填入過 X"));
    assert!(n.contains("2026-12-08 10:00:00"));
}
