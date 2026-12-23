use super::super::{decide, inputs};
use super::*;
use std::collections::BTreeMap;

fn setup(raw: &str, current: &str) -> (Decision, VendorInputs) {
    let inp = inputs(&[raw.to_owned()], current);
    (decide(&inp, &BTreeMap::new()), inp)
}

fn run(vendor: &str, overridden: bool, raw: &str, shop: &ShopName) -> VendorCheck {
    let (d, inp) = setup(raw, "");
    check(vendor, overridden, &d, &inp, shop)
}

const SENSEREO: &str = "- **ブランド**：Sensereo\n- **メーカー**：Sensereo\n- **型番**：Bastion";
const SHOP: &str = "測試小店";

// ── 禁止值與空白 ──

#[test]
fn blank_blocked_with_fill_hint() {
    let c = run("  ", false, "", &ShopName::Skip);
    assert_eq!(c.blocks.len(), 1);
    assert!(c.blocks[0].contains("請填漢字或英文品牌名"), "{:?}", c.blocks);
}

#[test]
fn fixed_forbidden_blocked_without_shop_name() {
    // 決定 3 第 2 點：固定禁止值不需要店名，任何時候都擋
    for shop in [ShopName::Skip, ShopName::Unknown, ShopName::Fresh(SHOP.into())] {
        assert!(!run("我的商店", true, SENSEREO, &shop).blocks.is_empty());
        assert!(!run("my store", true, SENSEREO, &shop).blocks.is_empty(), "不分大小寫");
    }
}

#[test]
fn shop_name_blocked_fresh_or_cached() {
    // 決定 3 第 1 點：讀不到時用上次存的店名比對
    assert!(!run(SHOP, true, SENSEREO, &ShopName::Fresh(SHOP.into())).blocks.is_empty());
    assert!(!run(SHOP, true, SENSEREO, &ShopName::Cached(SHOP.into())).blocks.is_empty());
    assert!(run("Sensereo", false, SENSEREO, &ShopName::Cached(SHOP.into())).blocks.is_empty());
}

#[test]
fn unknown_shop_name_only_warns() {
    let c = run("Sensereo", false, SENSEREO, &ShopName::Unknown);
    assert!(c.blocks.is_empty());
    assert_eq!(c.warnings, [MSG_SHOP_UNVERIFIED]);
    assert!(MSG_SHOP_UNVERIFIED.contains("尚未核對店名"));
}

#[test]
fn ready_to_list_needs_verified_shop_name() {
    // 決定 3 第 3 點（P4 會用）：讀不到店名又沒有本機紀錄 → 不得顯示「可上架」
    assert!(!ShopName::Unknown.verified());
    assert!(ShopName::Fresh(SHOP.into()).verified());
    assert!(ShopName::Cached(SHOP.into()).verified());
}

// ── 決定 2：廠商等於型號 ──

#[test]
fn vendor_equal_to_model_blocked_and_brand_suggested() {
    let c = run("Bastion", true, SENSEREO, &ShopName::Skip);
    assert_eq!(c.blocks.len(), 1, "{:?}", c.blocks);
    assert!(c.blocks[0].contains("型號"));
    assert_eq!(c.suggest.as_deref(), Some("Sensereo"));
    assert!(c.block_message().unwrap().contains("建議：Sensereo"));
}

#[test]
fn model_compare_normalizes_width_and_case() {
    assert!(!run("ＢＡＳＴＩＯＮ", true, SENSEREO, &ShopName::Skip).blocks.is_empty());
    assert!(!run(" bastion ", true, SENSEREO, &ShopName::Skip).blocks.is_empty());
}

#[test]
fn brand_same_as_model_only_warns() {
    let raw = "- **ブランド**：ZEBRA\n- **型番**：zebra";
    let c = run("ZEBRA", false, raw, &ShopName::Skip);
    assert!(c.blocks.is_empty(), "{:?}", c.blocks);
    assert_eq!(c.warnings.len(), 1);
}

#[test]
fn no_model_skips_model_check() {
    let c = run("Bastion", true, "- **ブランド**：Sensereo", &ShopName::Skip);
    assert!(c.blocks.is_empty());
}

// ── 混合名稱與手動值 ──

#[test]
fn mixed_name_blocked_until_user_confirms() {
    let raw = "- **ブランド**：山田のキッチン";
    assert!(!run("山田のキッチン", false, raw, &ShopName::Skip).blocks.is_empty(), "預填值未確認");
    let confirmed = run("山田のキッチン", true, raw, &ShopName::Skip);
    assert!(confirmed.blocks.is_empty(), "使用者確認（手動值）後放行");
    assert_eq!(confirmed.warnings.len(), 1, "仍含假名：提醒不擋");
}

#[test]
fn manual_kana_value_warns_but_passes() {
    let c = run("ぎんやんま", true, "- **ブランド**：ぎんやんま\n- **メーカー**：晃祐堂", &ShopName::Skip);
    assert!(c.blocks.is_empty());
    assert!(c.warnings[0].contains("假名"));
}

#[test]
fn good_vendor_passes_clean() {
    let c = run("Sensereo", false, SENSEREO, &ShopName::Fresh(SHOP.into()));
    assert_eq!(c, VendorCheck::default());
    assert_eq!(c.block_message(), None);
}

#[test]
fn all_problems_listed_at_once() {
    let c = run("我的商店", true, "- **ブランド**：A\n- **型番**：我的商店", &ShopName::Skip);
    assert_eq!(c.blocks.len(), 2, "禁止值和型號一次列出：{:?}", c.blocks);
}
