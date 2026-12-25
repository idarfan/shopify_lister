use super::*;
use crate::listing_sync_fixture as fx;

fn row(asin: &str, handle: Option<&str>, id: Option<&str>) -> LocalRow {
    LocalRow {
        listed_id: "L1".into(),
        amazon_url: format!("https://www.amazon.co.jp/dp/{}?ref=x", asin),
        shopify_handle: handle.map(Into::into),
        shopify_product_id: id.map(Into::into),
        overrides: BTreeMap::new(),
        product_key: format!("https://www.amazon.co.jp/dp/{}", asin),
        category: None,
        handle_keywords: None,
    }
}

fn lamp_target() -> Target {
    Target { product_gid: fx::gid(fx::FOUR[0].0), asin: fx::FOUR[0].1.into() }
}

#[test]
fn old_handle_with_code_is_matched_by_source_code_and_id_filled() {
    let local = row("B07WPDDKGT", Some(fx::FOUR[0].4), None);
    let p = plan(&[lamp_target()], &fx::online(), &[local]);
    assert!(p.refused.is_empty() && p.skipped.is_empty(), "{:?}", p);
    let labels: Vec<&str> = p.changes.iter().map(|c| c.label).collect();
    assert_eq!(labels, ["商品 ID", "網址代碼", "廠商 #04", "類別"]);
    assert_eq!(p.changes[0].write, Write::ProductId(fx::gid(fx::FOUR[0].0)));
    assert_eq!(p.changes[1].old, fx::FOUR[0].4);
    assert_eq!(p.changes[1].write, Write::Handle("mitsubishi-led-lantern-flashlight-ipx4".into()));
    assert_eq!(p.changes[2].write, Write::Override(VENDOR_FIELD, "三菱電機".into()));
}

#[test]
fn product_without_local_record_is_skipped_not_created() {
    let p = plan(&fx::targets(), &fx::online(), &[]);
    assert!(p.changes.is_empty());
    assert_eq!(p.skipped.len(), 5);
    assert!(p.skipped.iter().any(|s| s.contains(fx::CUP.0) && s.contains("略過")));
}

#[test]
fn different_stored_id_or_unrelated_handle_is_refused() {
    let other_id = row("B07WPDDKGT", None, Some("gid://shopify/Product/1"));
    let p = plan(&[lamp_target()], &fx::online(), &[other_id]);
    assert!(p.changes.is_empty() && p.refused[0].contains("別的商品 ID"), "{:?}", p);

    let unrelated = row("B07WPDDKGT", Some("some-other-lamp"), None);
    let p = plan(&[lamp_target()], &fx::online(), &[unrelated]);
    assert!(p.changes.is_empty() && p.refused[0].contains("可能不是同一件"), "{:?}", p);
}

#[test]
fn two_local_records_of_same_source_are_refused() {
    let mut second = row("B07WPDDKGT", None, None);
    second.listed_id = "L2".into();
    let p = plan(&[lamp_target()], &fx::online(), &[row("B07WPDDKGT", None, None), second]);
    assert!(p.changes.is_empty() && p.refused[0].contains("2 筆"), "{:?}", p);
}

#[test]
fn product_missing_online_is_refused() {
    let p = plan(&[lamp_target()], &[], &[row("B07WPDDKGT", None, None)]);
    assert!(p.changes.is_empty() && p.refused[0].contains("線上讀不到"));
}

#[test]
fn stale_barcode_is_cleared_and_matching_values_make_no_change() {
    let mut local = row("B07WPDDKGT", Some("mitsubishi-led-lantern-flashlight-ipx4"), Some(&fx::gid(fx::FOUR[0].0)));
    local.overrides.insert(VENDOR_FIELD, "三菱電機".into());
    local.overrides.insert(BARCODE_FIELD, "B07WPDDKGT".into());
    local.category = Some(fx::category("ha-15-16-1-3"));
    let p = plan(&[lamp_target()], &fx::online(), &[local]);
    assert_eq!(p.changes.len(), 1, "{:?}", p.changes);
    assert_eq!(p.changes[0].write, Write::Override(BARCODE_FIELD, String::new()));
    assert_eq!(p.changes[0].new, "（空白）");
}

#[test]
fn handle_keywords_follow_online_handle_only_when_row_exists() {
    let mut brush = row("B0DGLNL2H1", Some(fx::FOUR[2].4), None);
    brush.handle_keywords = Some("kumano-makeup-brush-set-koyudo-pink".into());
    let t = Target { product_gid: fx::gid(fx::FOUR[2].0), asin: fx::FOUR[2].1.into() };
    let p = plan(&[t], &fx::online(), &[brush]);
    let kw: Vec<&Change> = p.changes.iter().filter(|c| c.label == "網址關鍵字").collect();
    assert_eq!(kw.len(), 1);
    assert_eq!(kw[0].write, Write::HandleKeywords("kumano-makeup-brush-set-koyudo".into()));

    let p = plan(&[lamp_target()], &fx::online(), &[row("B07WPDDKGT", None, None)]);
    assert!(p.changes.iter().all(|c| c.label != "網址關鍵字"));
}

#[test]
fn parse_target_accepts_number_or_gid_and_rejects_bad_input() {
    let t = parse_target("15667598721272=b07wpddkgt").unwrap();
    assert_eq!(t, Target { product_gid: fx::gid("15667598721272"), asin: "B07WPDDKGT".into() });
    assert_eq!(parse_target("gid://shopify/Product/15667598721272=B07WPDDKGT").unwrap(), t);
    assert!(parse_target("15667598721272").is_err());
    assert!(parse_target("abc=B07WPDDKGT").is_err());
    assert!(parse_target("15667598721272=B07").is_err());
}
