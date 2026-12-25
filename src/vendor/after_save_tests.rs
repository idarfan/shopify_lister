use super::*;

const SHOP: &str = "測試小舖";

fn fresh() -> ShopName {
    ShopName::Fresh(SHOP.into())
}

#[test]
fn blank_forbidden_or_shop_name_online_is_blocked() {
    for v in ["", "  ", "我的商店", "my store", SHOP] {
        let r = after_save(Ok(v), &fresh());
        assert!(matches!(r, AfterSave::Block(_)), "{v:?} → {r:?}");
        assert!(r.message().contains("維持草稿") && !r.may_go_live());
    }
}

#[test]
fn brand_with_verified_shop_name_may_go_live() {
    for shop in [fresh(), ShopName::Cached(SHOP.into())] {
        let r = after_save(Ok("三菱電機"), &shop);
        assert!(r.may_go_live(), "{r:?}");
        assert!(r.message().contains("通過") && !r.message().contains("可上架"), "可上架要等全部步驟完成才說");
    }
}

#[test]
fn unverified_shop_name_never_says_may_go_live() {
    // P1 決定 3 第 3 點：讀不到店名又沒有本機紀錄 → 不顯示「可上架」，維持草稿
    let r = after_save(Ok("三菱電機"), &ShopName::Unknown);
    assert!(matches!(r, AfterSave::Unverified(_)));
    assert!(r.message().contains("尚未核對店名，請自行確認廠商欄"));
    assert!(!r.message().contains("可上架") && !r.may_go_live());
}

#[test]
fn vendor_read_failure_keeps_draft() {
    let r = after_save(Err("HTTP 503"), &fresh());
    assert!(matches!(r, AfterSave::Unverified(_)) && r.message().contains("HTTP 503") && !r.may_go_live());
}
