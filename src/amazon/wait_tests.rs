use super::*;

fn probe(dom_len: usize, res_count: usize) -> Option<Probe> {
    Some(Probe { has_title: false, captcha: false, not_found: false, dom_len, res_count })
}

const S: fn(u64) -> Duration = Duration::from_secs;

/// 裁示 22：有進度就一直等，不會因為總時間長而停（舊版 8～30 秒就關分頁）
#[test]
fn keeps_waiting_while_progress_continues() {
    let t0 = Instant::now();
    let mut w = WaitState::new(t0);
    for i in 1..=60u64 {
        // 每 5 秒有一點進度，總共 300 秒
        assert_eq!(w.judge(probe(i as usize * 1024, 0), t0 + S(i * 5)), Verdict::Keep, "第 {} 秒", i * 5);
    }
}

#[test]
fn pauses_only_after_90_seconds_without_progress() {
    let t0 = Instant::now();
    let mut w = WaitState::new(t0);
    assert_eq!(w.judge(probe(4096, 3), t0 + S(2)), Verdict::Keep);
    assert_eq!(w.judge(probe(4096, 3), t0 + S(91)), Verdict::Keep, "沒進度 89 秒還在等");
    assert_eq!(w.judge(probe(4096, 3), t0 + S(92)), Verdict::Pause(PauseReason::Stalled { waited: S(90) }));
}

#[test]
fn unreadable_probe_counts_as_no_progress() {
    let t0 = Instant::now();
    let mut w = WaitState::new(t0);
    assert_eq!(w.judge(None, t0 + S(89)), Verdict::Keep);
    assert!(matches!(w.judge(None, t0 + S(90)), Verdict::Pause(PauseReason::Stalled { .. })));
}

#[test]
fn title_means_ready_and_captcha_pauses_immediately() {
    let t0 = Instant::now();
    let mut w = WaitState::new(t0);
    let titled = Some(Probe { has_title: true, captcha: false, not_found: false, dom_len: 1, res_count: 1 });
    assert_eq!(w.judge(titled, t0 + S(1)), Verdict::Ready);
    let captcha = Some(Probe { has_title: false, captcha: true, not_found: false, dom_len: 1, res_count: 1 });
    assert_eq!(WaitState::new(t0).judge(captcha, t0 + S(1)), Verdict::Pause(PauseReason::Captcha));
}

/// 「再等一下」重新建立 WaitState：沒進度的計時歸零
#[test]
fn new_round_resets_idle_timer() {
    let t0 = Instant::now();
    let w = WaitState::new(t0 + S(100));
    assert_eq!(w.idle(t0 + S(150)), S(50));
}

#[test]
fn parse_probe_reads_script_output() {
    let p = parse_probe(r#"{"hasTitle":false,"captcha":true,"notFound":false,"domLen":2048,"resCount":7}"#).unwrap();
    assert_eq!(p, Probe { has_title: false, captcha: true, not_found: false, dom_len: 2048, res_count: 7 });
    assert!(parse_probe("not json").is_none());
}

#[test]
fn messages() {
    assert!(PauseReason::Captcha.message().contains("驗證碼"));
    assert!(PauseReason::Stalled { waited: S(90) }.message().contains("90 秒"));
    let t0 = Instant::now();
    assert!(WaitState::new(t0).status(t0 + S(12)).starts_with("⏳ 正在載入 Amazon 商品頁（已 12 秒"));
}

/// 裁示 33：看到「找不到頁面」立刻停（不用等 90 秒），而且即使頁面還在載入廣告也一樣
#[test]
fn not_found_stops_immediately_even_with_progress() {
    let t0 = Instant::now();
    let mut w = WaitState::new(t0);
    assert_eq!(w.judge(probe(1024, 3), t0 + S(1)), Verdict::Keep);
    let nf = Some(Probe { has_title: false, captcha: false, not_found: true, dom_len: 9999, res_count: 99 });
    assert_eq!(w.judge(nf, t0 + S(2)), Verdict::NotFound);
    let p = parse_probe(r#"{"hasTitle":false,"captcha":false,"notFound":true,"domLen":1,"resCount":1}"#).unwrap();
    assert!(p.not_found);
    assert!(NOT_FOUND_MESSAGE.contains("找不到商品"));
}

/// 裁示 35：只認實機讀到的錯誤頁文字與標題；實機沒命中、又太寬的條件不留
#[test]
fn not_found_probe_uses_real_error_page_text_only() {
    assert!(PROBE_JS.contains("入力されたウェブアドレスは当社サイトの有効なページではない"));
    assert!(PROBE_JS.contains("ページが見つかりません"));
    for wide in ["dogsofamazon", "/error/", "Page Not Found", "images || []"] {
        assert!(!PROBE_JS.contains(wide), "{wide}");
    }
}
