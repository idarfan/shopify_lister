use super::*;

const LAMP: &str = "gid://shopify/TaxonomyCategory/sg-4-2-3";
const PID: &str = "gid://shopify/Product/1";

#[test]
fn categories_parsed_from_real_reply_shape() {
    // evidence/listing-fields-P2/taxonomy-lang-probe.txt 的實際回應
    let body = json!({"data": {"taxonomy": {"categories": {"nodes": [
        {"fullName": "體育用品 > 室外休閒 > 露營和健行 > 露營燈具", "id": LAMP, "isLeaf": true, "name": "露營燈具"},
        {"fullName": "硬體 > 工具 > 手電筒/頭燈 > 手電筒", "id": "gid://shopify/TaxonomyCategory/ha-15-16-1", "isLeaf": false, "name": "手電筒"}
    ]}}}});
    let got = parse_categories(&body).unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!((got[0].id.as_str(), got[0].name.as_str(), got[0].is_leaf), (LAMP, "露營燈具", true));
    assert_eq!(got[1].full_name, "硬體 > 工具 > 手電筒/頭燈 > 手電筒");
    let empty = json!({"data": {"taxonomy": {"categories": {"nodes": []}}}});
    assert!(parse_categories(&empty).unwrap().is_empty());
}

#[test]
fn bad_category_reply_is_error_not_empty() {
    assert!(parse_categories(&json!({"data": {}})).is_err(), "格式不符不可當成 0 筆");
    let bad_id = json!({"data": {"taxonomy": {"categories": {"nodes": [
        {"fullName": "x", "id": "gid://shopify/Product/1", "isLeaf": true, "name": "x"}]}}}});
    assert!(parse_categories(&bad_id).is_err(), "不是類別 GID");
    let missing = json!({"data": {"taxonomy": {"categories": {"nodes": [{"id": LAMP, "name": "x"}]}}}});
    assert!(parse_categories(&missing).is_err());
}

#[test]
fn set_category_reply_checked_for_errors_and_product() {
    let ok = json!({"data": {"productUpdate": {"product": {"id": PID, "category": {"id": LAMP}}, "userErrors": []}}});
    assert_eq!(parse_set_category(&ok, PID).unwrap(), LAMP);
    let user_err = json!({"data": {"productUpdate": {"product": null, "userErrors": [{"field": ["category"], "message": "Category does not exist"}]}}});
    assert!(parse_set_category(&user_err, PID).unwrap_err().to_string().contains("Category does not exist"));
    let other = json!({"data": {"productUpdate": {"product": {"id": "gid://shopify/Product/2", "category": {"id": LAMP}}, "userErrors": []}}});
    assert!(parse_set_category(&other, PID).is_err(), "改到別件不算成功");
    let no_cat = json!({"data": {"productUpdate": {"product": {"id": PID, "category": null}, "userErrors": []}}});
    assert!(parse_set_category(&no_cat, PID).is_err());
}

#[test]
fn read_back_category_some_none_or_error() {
    assert_eq!(parse_product_category(&json!({"data": {"product": {"category": {"id": LAMP}}}})).unwrap().as_deref(), Some(LAMP));
    assert_eq!(parse_product_category(&json!({"data": {"product": {"category": null}}})).unwrap(), None);
    assert!(parse_product_category(&json!({"data": {"product": null}})).is_err(), "商品不存在要報錯");
    assert!(parse_product_category(&json!({"data": {"product": {}}})).is_err());
}

/// 實機（只讀）：`cargo test e2e_search_categories_zh -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn e2e_search_categories_zh() {
    let api = AdminApi::from_env().await.unwrap();
    for term in ["露營燈", "防熊噴霧", "化妝刷"] {
        let got = api.search_categories(term).await.unwrap();
        println!("[{term}] {}", got.iter().map(|c| format!("{}｜{}｜leaf={}", c.id, c.full_name, c.is_leaf)).collect::<Vec<_>>().join(" ;; "));
    }
}

/// 實機（只讀）：P2 測試草稿讀回狀態、類別、handle。`P2_GID=gid://shopify/Product/<id> cargo test e2e_read_p2_draft -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn e2e_read_p2_draft() {
    let gid = std::env::var("P2_GID").expect("要設 P2_GID");
    let api = AdminApi::from_env().await.unwrap();
    let q = "query($id: ID!) { product(id: $id) { id handle status createdAt category { id fullName } } }";
    let body = api.graphql_lang(q, json!({ "id": gid }), Some(CATEGORY_LANG)).await.unwrap();
    println!("{}", body["data"]);
    println!("product_category() = {:?}", api.product_category(&gid).await.unwrap());
}

/// 實機：刪掉 P2 測試草稿（使用者 2026-12-24 同意；只准刪狀態是 DRAFT 的）。`P2_DELETE_GID=… cargo test e2e_delete_p2_draft -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn e2e_delete_p2_draft() {
    let gid = std::env::var("P2_DELETE_GID").expect("要設 P2_DELETE_GID");
    let api = AdminApi::from_env().await.unwrap();
    let body = api.graphql("query($id: ID!) { product(id: $id) { status } }", json!({ "id": gid })).await.unwrap();
    assert_eq!(body.pointer("/data/product/status").and_then(Value::as_str), Some("DRAFT"), "不是草稿不刪");
    let media = api.product_media_ids(&gid).await.unwrap();
    println!("media before delete: {} 張", media.len());
    api.delete_product(&gid).await.unwrap();
    println!("deleted {gid}");
    let after = api.graphql("query($id: ID!) { product(id: $id) { id } }", json!({ "id": gid })).await.unwrap();
    println!("read after delete: {}", after["data"]);
    tokio::time::sleep(std::time::Duration::from_secs(15)).await;
    for id in &media {
        println!("file {id}: {:?}", api.file_use(id).await);
    }
}

#[test]
fn set_draft_reply_checked_for_errors_product_and_status() {
    let ok = json!({"data": {"productUpdate": {"product": {"id": PID, "status": "DRAFT"}, "userErrors": []}}});
    assert!(parse_set_draft(&ok, PID).is_ok());
    let err = json!({"data": {"productUpdate": {"product": null, "userErrors": [{"field": ["status"], "message": "不可"}]}}});
    assert!(parse_set_draft(&err, PID).unwrap_err().to_string().contains("不可"));
    let still_active = json!({"data": {"productUpdate": {"product": {"id": PID, "status": "ACTIVE"}, "userErrors": []}}});
    assert!(parse_set_draft(&still_active, PID).is_err(), "回傳不是 DRAFT 不算成功");
    let other = json!({"data": {"productUpdate": {"product": {"id": "gid://shopify/Product/2", "status": "DRAFT"}, "userErrors": []}}});
    assert!(parse_set_draft(&other, PID).is_err(), "改到別件不算成功");
}
