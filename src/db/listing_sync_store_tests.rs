use super::*;
use crate::listing_sync::{plan, BARCODE_FIELD, VENDOR_FIELD};
use crate::listing_sync_fixture as fx;

fn sync(conn: &mut Connection) -> usize {
    let p = plan(&fx::targets(), &fx::online(), &load_rows(conn).unwrap());
    apply(conn, &p.changes).unwrap();
    p.changes.len()
}

#[test]
fn four_products_sync_to_online_values_and_second_run_changes_nothing() {
    // 規格 P3.5 驗證：本機與線上逐欄比對差異 0；執行兩次，第二次變更 0 列
    let mut conn = fx::fresh_db("four");
    fx::seed(&conn);
    let first = sync(&mut conn);
    // 4 件 × (ID、網址代碼、廠商、類別) ＋ 化妝刷網址關鍵字
    assert_eq!(first, 17);
    let rows = load_rows(&conn).unwrap();
    for (i, item) in fx::FOUR.iter().enumerate() {
        let r = rows.iter().find(|r| r.listed_id == item.2).unwrap();
        assert_eq!(r.shopify_product_id.as_deref(), Some(fx::gid(item.0).as_str()), "#{i}");
        assert_eq!(r.shopify_handle.as_deref(), Some(item.6));
        assert_eq!(r.overrides.get(&VENDOR_FIELD).map(String::as_str), Some(item.7));
        assert_eq!(r.overrides.get(&BARCODE_FIELD), None);
        assert_eq!(r.category.as_ref().map(|c| c.id.clone()), Some(fx::category(item.8).id));
    }
    let brush = rows.iter().find(|r| r.listed_id == "1796985083").unwrap();
    assert_eq!(brush.handle_keywords.as_deref(), Some("kumano-makeup-brush-set-koyudo"));
    assert_eq!(brush.overrides.get(&3).map(String::as_str), Some("<p>x</p>"), "其他手動欄位不動");
    let p = plan(&fx::targets(), &fx::online(), &rows);
    assert!(p.changes.is_empty(), "{:?}", p.changes);
    assert_eq!(p.skipped.len(), 1, "鈦杯本機沒有紀錄，略過");
    let n: i64 = conn.query_row("SELECT count(*) FROM listed_products", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 4, "不新建紀錄");
}

#[test]
fn failed_write_rolls_back_the_whole_batch() {
    let mut conn = fx::fresh_db("rollback");
    fx::seed(&conn);
    let mut changes = plan(&fx::targets(), &fx::online(), &load_rows(&conn).unwrap()).changes;
    let bad = Change { listed_id: "no-such-row".into(), write: Write::Handle("x".into()), ..changes[0].clone() };
    changes.push(bad);
    assert!(apply(&mut conn, &changes).is_err());
    let ids: i64 = conn.query_row("SELECT count(*) FROM listed_products WHERE shopify_product_id IS NOT NULL", [], |r| r.get(0)).unwrap();
    assert_eq!(ids, 0, "任何一筆失敗就整批不寫");
}
