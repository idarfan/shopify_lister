//! 上架欄位 P3.5 驗證：同步補上商品 ID 後，用 mock 重送這 4 件 → 防重複一律擋下，不建立、不新增圖片。
//! （使用者 2026-12-25 裁示：「更新原商品」不做，驗證改為「被擋下」）

use std::cell::RefCell;

use serde_json::json;

use super::dup_guard::{decide, Gate, LocalRecord};
use super::listing_snapshot::parse_online;
use crate::db::listing_sync_store::{apply, load_rows};
use crate::listing_sync::plan;
use crate::listing_sync_fixture as fx;

#[tokio::test]
async fn resending_the_four_synced_products_is_blocked_without_creating() {
    let mut conn = fx::fresh_db("resend");
    fx::seed(&conn);
    let changes = plan(&fx::targets(), &fx::online(), &load_rows(&conn).unwrap()).changes;
    apply(&mut conn, &changes).unwrap();

    for item in fx::FOUR {
        // 每次按「建立」都是新的一筆，排除的是這次這筆（id 不存在於舊紀錄）
        let records: Vec<LocalRecord> = crate::db::listed_handle_store::same_source_records(&conn, item.3, "new-click")
            .unwrap()
            .into_iter()
            .map(|(listed_id, product_gid, handle)| LocalRecord { listed_id, product_gid, handle })
            .collect();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].handle.as_deref(), Some(item.6), "本機已是線上網址代碼，不含舊代碼");

        let handle = crate::models::source_free_handle(item.6, Some(item.1));
        assert!(!handle.to_ascii_lowercase().contains(&item.1.to_ascii_lowercase()), "送出的網址代碼不含編號：{handle}");
        assert_ne!(handle, item.4, "不是舊網址代碼");

        let asked = RefCell::new(vec![]);
        let gate = decide(
            &records,
            &handle,
            |gid| {
                asked.borrow_mut().push(format!("id:{gid}"));
                async move { Ok(true) }
            },
            |h| {
                asked.borrow_mut().push(format!("handle:{h}"));
                async move { Ok(None) }
            },
        )
        .await;
        match gate {
            Gate::Block(msg) => assert!(msg.contains("到 Shopify 後台修改"), "{msg}"),
            Gate::Allow { .. } => panic!("{} 不該放行建立", item.0),
        }
        assert_eq!(*asked.borrow(), vec![format!("id:{}", fx::gid(item.0))], "只查商品 ID 是否還在，沒有走到建立");
    }
}

#[test]
fn online_snapshot_parses_handle_vendor_category_and_blank_barcode() {
    let gid = fx::gid(fx::FOUR[0].0);
    let body = json!({ "data": { "product": {
        "id": gid, "handle": "mitsubishi-led-lantern-flashlight-ipx4", "vendor": "三菱電機",
        "category": { "id": "gid://shopify/TaxonomyCategory/ha-15-16-1-3", "name": "燈籠", "fullName": "硬體 > 工具 > 手電筒/頭燈 > 手電筒 > 燈籠", "isLeaf": true },
        "variants": { "nodes": [ { "barcode": null } ] } } } });
    let on = parse_online(&body, &gid).unwrap().unwrap();
    assert_eq!(on.handle, "mitsubishi-led-lantern-flashlight-ipx4");
    assert_eq!(on.vendor, "三菱電機");
    assert_eq!(on.barcode, "");
    assert_eq!(on.category.unwrap().full_name, "硬體 > 工具 > 手電筒/頭燈 > 手電筒 > 燈籠");
}

#[test]
fn online_snapshot_missing_product_or_many_variants_or_other_id() {
    let gid = fx::gid(fx::FOUR[0].0);
    assert_eq!(parse_online(&json!({ "data": { "product": null } }), &gid).unwrap(), None);
    let two = json!({ "data": { "product": { "id": gid, "handle": "h", "vendor": "v", "category": null,
        "variants": { "nodes": [ { "barcode": "1" }, { "barcode": "2" } ] } } } });
    assert!(parse_online(&two, &gid).unwrap_err().to_string().contains("2 個變體"));
    let other = json!({ "data": { "product": { "id": "gid://shopify/Product/1", "handle": "h", "vendor": "v",
        "variants": { "nodes": [ { "barcode": null } ] } } } });
    assert!(parse_online(&other, &gid).is_err());
    assert!(parse_online(&json!({ "errors": [ { "message": "Throttled" } ] }), &gid).is_err());
}
