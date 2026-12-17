use super::*;

fn tags(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn missing_tags_ignore_case_and_spaces() {
    let want = tags(&["精選團購", "Outdoor"]);
    assert!(missing_tags(&want, &tags(&["outdoor ", "精選團購", "別的"])).is_empty());
    assert_eq!(missing_tags(&want, &tags(&["outdoor"])), tags(&["精選團購"]));
}

#[test]
fn messages_name_every_tag_and_outcome() {
    let t = tags(&["精選團購", "居家生活"]);
    let ok = message(&PatchOutcome::Added, &t);
    assert!(ok.starts_with('✅') && ok.contains("精選團購、居家生活"), "{}", ok);
    let late = message(&PatchOutcome::TimedOut, &t);
    assert!(late.contains("30 分鐘") && late.contains("手動加") && late.contains("精選團購"), "{}", late);
    let failed = message(&PatchOutcome::Failed("tagsAdd 失敗：x".into()), &t);
    assert!(failed.starts_with("⚠️") && failed.contains("tagsAdd 失敗：x") && failed.contains("手動加"), "{}", failed);
    let left = message(&PatchOutcome::NotSaved("回到商品列表（捨棄）".into()), &t);
    assert!(left.contains("沒有儲存") && left.contains("回到商品列表"), "{}", left);
}

#[test]
fn wait_limit_is_thirty_minutes() {
    assert_eq!(TAG_PATCH_WAIT, std::time::Duration::from_secs(30 * 60));
}

fn at(s: &str) -> chrono::DateTime<chrono::FixedOffset> {
    chrono::DateTime::parse_from_rfc3339(s).unwrap()
}

#[test]
fn only_the_product_this_fill_created_gets_tags() {
    let started = at("2026-12-17T10:00:00+08:00");
    // 這次填的：handle 相同、開分頁之後才建立（Shopify 回 UTC）
    assert!(check_same_product("jp-b0hfjbnhfl", started, "jp-b0hfjbnhfl", "2026-12-17T02:05:00Z").is_ok());
    // 時鐘誤差 2 分鐘內也算
    assert!(check_same_product("jp-b0hfjbnhfl", started, "jp-b0hfjbnhfl", "2026-12-17T01:59:00Z").is_ok());
}

#[test]
fn existing_product_with_other_handle_is_not_written() {
    let started = at("2026-12-17T10:00:00+08:00");
    let e = check_same_product("jp-b0hfjbnhfl", started, "jp-b084drz4jq", "2026-12-17T02:05:00Z").unwrap_err();
    assert!(e.contains("jp-b084drz4jq"), "{}", e);
}

#[test]
fn product_created_before_fill_started_is_not_written() {
    let started = at("2026-12-17T10:00:00+08:00");
    assert!(check_same_product("jp-b0hfjbnhfl", started, "jp-b0hfjbnhfl", "2026-12-11T10:32:30Z").is_err());
    assert!(check_same_product("jp-b0hfjbnhfl", started, "jp-b0hfjbnhfl", "2026-12-17T01:57:00Z").is_err(), "超過 2 分鐘誤差");
    assert!(check_same_product("jp-b0hfjbnhfl", started, "jp-b0hfjbnhfl", "not a time").is_err());
}

#[test]
fn wrong_product_message_says_not_added() {
    let m = message(&PatchOutcome::WrongProduct("網址代碼是 jp-x".into()), &tags(&["精選團購"]));
    assert!(m.contains("不是這次填的商品") && m.contains("不補") && m.contains("手動加") && m.contains("精選團購"), "{}", m);
}
