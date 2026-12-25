//! 上架欄位 P4 驗證：每個會建立或更新商品的入口都經過送出前檢查；被擋下時對 Shopify 0 次呼叫。
//! 入口：① 網頁填寫建立（prepare_new_listing）② 新匯出 CSV（bridge::export_csv，見 bridge_presend_tests）
//! ③ 重新上架的覆寫 CSV（停用，見 bridge_presend_tests）④ 重新上架改狀態（relist_vendor_gate）
//! ⑤ 儲存後補標籤／類別／草稿（tag_patch：第二次檢查，見 tag_patch_tests）

use std::collections::BTreeMap;

use crate::models::ListedProduct;
use crate::vendor::after_save::AfterSave;

/// 廠商空白、沒選類別、描述手貼了 Amazon 圖床的圖：三個問題（ASIN 不在本機資料裡）
pub(crate) fn blocked_product() -> ListedProduct {
    let mut overrides = BTreeMap::new();
    overrides.insert(3, r#"<p>說明</p><img src="https://m.media-amazon.com/images/I/x.jpg">"#.to_owned());
    ListedProduct {
        id: "p4-blocked".into(),
        amazon_url: "https://www.amazon.co.jp/dp/B0P4TEST01".into(),
        title: "LED露營燈".into(),
        description_text: "150 流明".into(),
        price_jpy: 2000.0,
        jpy_to_twd_rate: 0.21,
        multiplier: 1.5,
        weight_kg: 0.3,
        forwarding_fee_twd: 100.0,
        domestic_shipping_twd: 60.0,
        final_price_twd: 900.0,
        image_urls: vec!["https://m.media-amazon.com/images/I/a.jpg".into()],
        shopify_field_overrides: overrides,
        updated_at: "2026-12-25 20:00:00".into(),
    }
}

pub(crate) fn assert_three_problems(msg: &str) {
    assert!(msg.contains("沒有連到 Shopify") && msg.contains("共 3 項"), "{msg}");
    assert!(msg.contains("#04") && msg.contains("#05") && msg.contains("Amazon 網址的圖片"), "{msg}");
}

#[tokio::test]
async fn web_fill_entry_is_checked_before_any_shopify_call() {
    let before = super::test_calls::count();
    let progress = |_: crate::shopify::FillProgress| {};
    let err = match super::web_fill::prepare_new_listing(&blocked_product(), &progress).await {
        Ok(_) => panic!("不該通過"),
        Err(e) => format!("{:#}", e),
    };
    assert_three_problems(&err);
    assert_eq!(super::test_calls::count(), before, "擋下時對 Shopify 0 次呼叫");
}

#[test]
fn relist_status_change_needs_vendor_check_pass() {
    assert!(super::relist_vendor_gate(&AfterSave::Ok("✅".into())).is_ok());
    for v in [AfterSave::Block("⛔ x".into()), AfterSave::Unverified("⚠️ 尚未核對店名".into())] {
        let err = super::relist_vendor_gate(&v).unwrap_err();
        assert!(err.contains("沒有改成上架中"), "{err}");
    }
}
