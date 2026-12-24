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
    assert_eq!(judge_identity("jp-b0hfjbnhfl", started, "jp-b0hfjbnhfl", "2026-12-17T02:05:00Z"), Identity::Same);
    // 時鐘誤差 2 分鐘內也算
    assert_eq!(judge_identity("jp-b0hfjbnhfl", started, "jp-b0hfjbnhfl", "2026-12-17T01:59:00Z"), Identity::Same);
}

#[test]
fn existing_product_with_other_handle_is_not_written() {
    // 既有商品（早建立）handle 不同：直接判錯，不等
    let started = at("2026-12-17T10:00:00+08:00");
    let j = judge_identity("jp-b0hfjbnhfl", started, "jp-b084drz4jq", "2026-12-11T10:32:30Z");
    assert!(matches!(j, Identity::Wrong(_)), "{:?}", j);
}

#[test]
fn product_created_before_fill_started_is_not_written() {
    let started = at("2026-12-17T10:00:00+08:00");
    let wrong = |c: &str| matches!(judge_identity("jp-b0hfjbnhfl", started, "jp-b0hfjbnhfl", c), Identity::Wrong(_));
    assert!(wrong("2026-12-11T10:32:30Z"));
    assert!(wrong("2026-12-17T01:57:00Z"), "超過 2 分鐘誤差");
    assert!(wrong("not a time"));
}

#[test]
fn wrong_product_message_says_not_added() {
    let m = message(&PatchOutcome::WrongProduct("網址代碼是 jp-x".into()), &tags(&["精選團購"]));
    assert!(m.contains("不是這次填的商品") && m.contains("不補") && m.contains("手動加") && m.contains("精選團購"), "{}", m);
}

// ── P41：handle 晚一步寫入（2026-12-21 CL-9301C 實例：建立時是中文標題產生的 handle，70 秒後才變成這次填的）──

#[test]
fn just_created_product_with_other_handle_is_worth_waiting_for() {
    let started = at("2026-12-21T19:05:00+08:00");
    let j = judge_identity("mitsubishi-x", started, "led露營燈-x", "2026-12-21T11:07:29Z");
    assert!(matches!(j, Identity::HandleNotYet(ref why) if why.contains("led露營燈-x")), "{:?}", j);
    assert_eq!(judge_identity("mitsubishi-x", started, "mitsubishi-x", "2026-12-21T11:07:29Z"), Identity::Same);
}

#[test]
fn old_or_unreadable_product_is_wrong_without_waiting() {
    let started = at("2026-12-21T19:05:00+08:00");
    assert!(matches!(judge_identity("h", started, "other", "2026-12-11T10:32:30Z"), Identity::Wrong(_)), "早建立的不等");
    assert!(matches!(judge_identity("h", started, "h", "2026-12-11T10:32:30Z"), Identity::Wrong(_)), "handle 對但早建立也不寫");
    assert!(matches!(judge_identity("h", started, "h", "not a time"), Identity::Wrong(_)));
}

#[test]
fn settle_wait_is_three_minutes_polling_every_ten_seconds() {
    assert_eq!(HANDLE_SETTLE_WAIT, std::time::Duration::from_secs(3 * 60));
    assert_eq!(HANDLE_POLL, std::time::Duration::from_secs(10));
}

fn target() -> Target {
    Target { handle: "mitsubishi-x".into(), started: at("2026-12-21T19:05:00+08:00") }
}

type Ident = anyhow::Result<(String, String)>;

/// 依序回傳給定的讀取結果；只剩一筆時一直回那一筆
fn reader(seq: Vec<Ident>) -> impl FnMut() -> std::future::Ready<Ident> {
    let mut seq: std::collections::VecDeque<_> = seq.into();
    move || {
        let next = if seq.len() > 1 {
            seq.pop_front().unwrap()
        } else {
            match seq.front().unwrap() {
                Ok(v) => Ok(v.clone()),
                Err(e) => Err(anyhow::anyhow!("{:#}", e)),
            }
        };
        std::future::ready(next)
    }
}

fn ident(handle: &str) -> Ident {
    Ok((handle.to_owned(), "2026-12-21T11:07:29Z".to_owned()))
}

const FAST: std::time::Duration = std::time::Duration::from_millis(1);

#[tokio::test]
async fn handle_that_catches_up_is_accepted() {
    let read = reader(vec![ident("led露營燈-x"), ident("led露營燈-x"), ident("mitsubishi-x")]);
    assert_eq!(settle_identity(read, &target(), FAST, std::time::Duration::from_secs(5)).await, Ok(3), "第 3 次讀到才對上");
}

#[tokio::test]
async fn handle_that_never_matches_gives_up_after_the_limit() {
    let read = reader(vec![ident("led露營燈-x")]);
    let e = settle_identity(read, &target(), FAST, std::time::Duration::from_millis(30)).await.unwrap_err();
    assert!(matches!(e, PatchOutcome::WrongProduct(ref why) if why.contains("led露營燈-x") && why.contains("等了")), "{:?}", e);
}

#[tokio::test]
async fn old_product_is_rejected_on_first_read() {
    let read = reader(vec![Ok(("mitsubishi-x".to_owned(), "2026-12-11T10:32:30Z".to_owned()))]);
    let e = settle_identity(read, &target(), FAST, std::time::Duration::from_secs(5)).await.unwrap_err();
    assert!(matches!(e, PatchOutcome::WrongProduct(_)), "{:?}", e);
}

#[tokio::test]
async fn read_error_is_a_failure_not_a_retry() {
    let read = reader(vec![Err(anyhow::anyhow!("HTTP 500"))]);
    let e = settle_identity(read, &target(), FAST, std::time::Duration::from_secs(5)).await.unwrap_err();
    assert!(matches!(e, PatchOutcome::Failed(ref why) if why.contains("HTTP 500")), "{:?}", e);
}

fn lamp() -> crate::category::Category {
    crate::category::Category {
        id: "gid://shopify/TaxonomyCategory/sg-4-2-3".into(),
        name: "露營燈具".into(),
        full_name: "體育用品 > 室外休閒 > 露營和健行 > 露營燈具".into(),
        is_leaf: true,
    }
}

#[test]
fn category_read_back_must_equal_wanted_id() {
    let want = "gid://shopify/TaxonomyCategory/sg-4-2-3";
    assert!(check_category_read_back(want, want, Some(want)).is_ok());
    assert!(check_category_read_back(want, "gid://shopify/TaxonomyCategory/sg-4-2", Some(want)).unwrap_err().contains("Shopify 回的"));
    assert!(check_category_read_back(want, want, Some("gid://shopify/TaxonomyCategory/sg-4-2")).unwrap_err().contains("讀回"));
    assert!(check_category_read_back(want, want, None).unwrap_err().contains("沒有類別"));
}

#[test]
fn category_messages_name_the_full_path_for_every_outcome() {
    let c = lamp();
    for o in [
        PatchOutcome::Added,
        PatchOutcome::TimedOut,
        PatchOutcome::NotSaved("分頁已關閉".into()),
        PatchOutcome::WrongProduct("網址代碼是 jp-x".into()),
        PatchOutcome::Failed("HTTP 503".into()),
    ] {
        let m = category_message(&o, &c);
        assert!(m.contains(&c.full_name), "{m}");
    }
    assert!(category_message(&PatchOutcome::Added, &c).contains("讀回 ID 相同"));
    assert!(category_message(&PatchOutcome::Failed("HTTP 503".into()), &c).contains("手動選"));
}

#[test]
fn part_messages_only_for_parts_that_exist() {
    let none = Job { tags: vec![], category: None, listed_id: "p1".into() };
    assert!(part_messages(&PatchOutcome::TimedOut, &none).is_empty(), "沒標籤沒類別就只記商品 ID");
    let both = Job { tags: tags(&["精選團購"]), category: Some(lamp()), listed_id: "p1".into() };
    let m = part_messages(&PatchOutcome::TimedOut, &both);
    assert_eq!(m.len(), 2);
    assert!(m[0].contains("精選團購") && m[1].contains("露營燈具"));
}
