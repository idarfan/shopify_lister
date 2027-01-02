use super::*;

fn sig(title: Option<bool>, bar: bool) -> FormSignal {
    FormSignal { title, bar }
}

fn run(signals: &[FormSignal]) -> DiscardWatch {
    signals.iter().fold(DiscardWatch::default(), |w, s| w.observe(*s))
}

const FILLED: FormSignal = FormSignal { title: Some(true), bar: true };
const CLEARED: FormSignal = FormSignal { title: Some(false), bar: false };

#[test]
fn fresh_page_is_never_a_discard() {
    // 剛打開的新增商品頁：標題空、沒有儲存列，不能當成捨棄
    assert!(!run(&[CLEARED, CLEARED, CLEARED, CLEARED]).discarded());
}

#[test]
fn filled_then_cleared_twice_is_a_discard() {
    assert!(run(&[FILLED, CLEARED, CLEARED]).discarded());
}

#[test]
fn one_cleared_poll_is_not_enough() {
    assert!(!run(&[FILLED, CLEARED]).discarded());
}

#[test]
fn clearing_only_the_title_keeps_editing() {
    // 使用者自己刪掉標題、儲存列還在：還在編輯
    assert!(!run(&[FILLED, sig(Some(false), true), sig(Some(false), true), sig(Some(false), true)]).discarded());
}

#[test]
fn unreadable_poll_breaks_the_streak() {
    assert!(!run(&[FILLED, CLEARED, sig(None, false), CLEARED]).discarded());
    assert!(run(&[FILLED, CLEARED, sig(None, false), CLEARED, CLEARED]).discarded());
}

#[test]
fn refilled_form_resets_the_streak() {
    assert!(!run(&[FILLED, CLEARED, FILLED, CLEARED]).discarded());
}

#[test]
fn title_without_bar_does_not_count_as_filled() {
    // 標題有字但沒有儲存列（例如填寫中儲存列還沒出現）：不算看過有字的表單
    assert!(!run(&[sig(Some(true), false), CLEARED, CLEARED]).discarded());
}

#[test]
fn observe_does_not_change_the_original() {
    let w = DiscardWatch::default();
    let _ = w.observe(FILLED);
    assert_eq!(w, DiscardWatch::default());
}

#[test]
fn parses_js_output() {
    assert_eq!(parse_signal(r#"{"title":true,"bar":true}"#), Some(FILLED));
    assert_eq!(parse_signal(r#"{"title":null,"bar":false}"#), Some(sig(None, false)));
    assert_eq!(parse_signal("not json"), None);
}

#[test]
fn discard_js_is_read_only_arrow_function() {
    let body = DISCARD_JS.trim_end().trim_end_matches(';');
    assert!(body.ends_with('}') && body.contains(") => {"));
    assert!(!DISCARD_JS.contains(".click(") && !DISCARD_JS.contains("submit"));
    assert!(!DISCARD_JS.contains("media"), "不看媒體區（S2b r2 必改 1）");
}
