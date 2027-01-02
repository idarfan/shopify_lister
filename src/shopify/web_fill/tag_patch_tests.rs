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
        let m = category_message(&o, &c, None);
        assert!(m.contains(&c.full_name), "{m}");
    }
    assert!(category_message(&PatchOutcome::Added, &c, None).contains("讀回 ID 相同"));
    assert!(category_message(&PatchOutcome::Failed("HTTP 503".into()), &c, None).contains("手動選"));
}

#[test]
fn part_messages_only_for_parts_that_exist() {
    let none = Job { tags: vec![], category: None, listed_id: "p1".into(), ensure_draft: false };
    // P2 r1 問題 2：沒標籤沒類別也一定有商品 ID 那一行，狀態列不會變空白
    assert_eq!(part_messages(&PatchOutcome::TimedOut, &none), vec!["30 分鐘內沒有偵測到儲存，商品 ID 沒記下".to_owned()]);
    let both = Job { tags: tags(&["精選團購"]), category: Some(lamp()), listed_id: "p1".into(), ensure_draft: false };
    let m = part_messages(&PatchOutcome::TimedOut, &both);
    assert_eq!(m.len(), 3);
    assert!(m[0].contains("商品 ID 沒記下") && m[1].contains("精選團購") && m[2].contains("露營燈具"));
}

#[test]
fn not_saved_always_says_product_id_not_recorded() {
    for o in [
        PatchOutcome::TimedOut,
        PatchOutcome::NotSaved("回到商品列表（捨棄）".into()),
        PatchOutcome::WrongProduct("網址代碼是 jp-x".into()),
        PatchOutcome::Failed("未設定環境變數".into()),
    ] {
        let line = product_id_not_saved(&o);
        assert!(line.contains("商品 ID 沒記下"), "{line}");
        let job = Job { tags: vec![], category: None, listed_id: "p1".into(), ensure_draft: false };
        assert!(!part_messages(&o, &job).join("；").is_empty(), "狀態列不可送空字串");
    }
    assert!(product_id_not_saved(&PatchOutcome::NotSaved("分頁已關閉".into())).contains("分頁已關閉"));
}

#[test]
fn category_message_shows_value_before_write() {
    let c = lamp();
    let changed = category_message(&PatchOutcome::Added, &c, Some(Some("gid://shopify/TaxonomyCategory/hb-3-12-17-1")));
    assert!(changed.contains("寫入前商店上是 hb-3-12-17-1") && changed.contains("sg-4-2-3"), "{changed}");
    let empty = category_message(&PatchOutcome::Added, &c, Some(None));
    assert!(empty.contains("寫入前商店上沒有類別"), "{empty}");
    let failed = category_message(&PatchOutcome::Failed("HTTP 503".into()), &c, Some(Some("gid://shopify/TaxonomyCategory/hb-3-12-17-1")));
    assert!(failed.contains("HTTP 503") && failed.contains("寫入前"), "{failed}");
    assert!(!category_message(&PatchOutcome::TimedOut, &c, None).contains("寫入前"), "沒讀到就不提");
}

#[test]
fn draft_messages_and_unsaved_warning_when_page_status_failed() {
    assert!(draft_message(&Ok(())).contains("已用 Admin API 改回草稿"));
    let bad = draft_message(&Err("HTTP 503".into()));
    assert!(bad.starts_with("⛔") && bad.contains("HTTP 503") && bad.contains("改成草稿"), "{bad}");
    let job = Job { tags: vec![], category: None, listed_id: "p1".into(), ensure_draft: true };
    let m = part_messages(&PatchOutcome::NotSaved("分頁已關閉".into()), &job);
    assert!(m.iter().any(|l| l.starts_with("⛔") && l.contains("草稿")), "{m:?}");
}

#[test]
fn failed_or_unverified_vendor_after_save_keeps_draft() {
    // P4 決定 3：儲存後廠商核對沒通過或沒核對到 → 確認草稿；頁面沒改成草稿時沿用 P2 的訊息
    assert_eq!(draft_step(false, false), DraftStep::KeepDraft);
    assert_eq!(draft_step(true, false), DraftStep::PageNotDraft);
    assert_eq!(draft_step(true, true), DraftStep::PageNotDraft);
    assert_eq!(draft_step(false, true), DraftStep::None);
    assert!(kept_draft_message(&Ok(())).contains("草稿"));
    assert!(kept_draft_message(&Err("x".into())).starts_with("⛔"));
}

#[test]
fn may_go_live_only_after_every_step_succeeds() {
    // P4 審查 r1 問題 1：廠商通過但類別失敗時，不能出現「可上架」
    let all = SavedSteps { id_saved: true, vendor_ok: true, category_ok: true, draft_ok: true };
    assert_eq!(go_live_line(all), MSG_MAY_GO_LIVE);
    for broken in [
        SavedSteps { category_ok: false, ..all },
        SavedSteps { vendor_ok: false, ..all },
        SavedSteps { id_saved: false, ..all },
        SavedSteps { draft_ok: false, ..all },
    ] {
        let line = go_live_line(broken);
        assert!(!line.contains("可上架") && line.contains("維持草稿"), "{broken:?} → {line}");
    }
    // 沒儲存、逾時、不是這件時的各行也不會出現「可上架」
    let job = Job { tags: vec!["a".into()], category: None, listed_id: "1".into(), ensure_draft: true };
    for o in [PatchOutcome::TimedOut, PatchOutcome::NotSaved("x".into()), PatchOutcome::Failed("x".into())] {
        assert!(part_messages(&o, &job).iter().all(|l| !l.contains("可上架")));
    }
}

#[test]
fn only_back_to_product_list_counts_as_discarded() {
    use super::super::cleanup::TabOutcome;
    // P7l：按「捨棄」（回到商品列表）才刪本機紀錄；關分頁、導到別頁無法確定沒存，不刪
    assert!(discarded(&TabOutcome::ProductList));
    // 2027-01-01 實測：按捨棄後留在新增商品頁、表單清空，也算捨棄
    assert!(discarded(&TabOutcome::DiscardedInPlace));
    assert!(!discarded(&TabOutcome::Saved("gid://shopify/Product/1".into())));
    assert!(!discarded(&TabOutcome::Closed));
    assert!(!discarded(&TabOutcome::Left("/orders".into())));
}

#[test]
fn discard_is_confirmed_only_when_store_has_no_product_with_this_handle() {
    use super::super::admin_api::StoreProduct;
    // P7l r1 質詢：回到商品列表前可能已按儲存（2 秒才讀一次網址）→ 刪本機紀錄前先查商店
    assert_eq!(discard_check(Ok(None)), DiscardCheck::NotInStore);
    let p = StoreProduct { gid: "gid://shopify/Product/9".into(), title: "t".into(), handle: "h".into(), status: "DRAFT".into() };
    assert_eq!(discard_check(Ok(Some(p))), DiscardCheck::Saved("gid://shopify/Product/9".into()));
    // 查不到商店（網路、權杖）：不能當成沒有，紀錄先保留
    assert!(matches!(discard_check(Err("逾時".into())), DiscardCheck::Unsure(e) if e == "逾時"));
    assert!(unsure_line("逾時").contains("先保留"));
}
