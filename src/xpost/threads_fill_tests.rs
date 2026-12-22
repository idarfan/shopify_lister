use super::*;

#[test]
fn login_urls_are_detected() {
    assert!(is_login_url("https://www.threads.com/login"));
    assert!(is_login_url("https://www.threads.com/i/flow/login"));
    assert!(!is_login_url("https://www.threads.com/"));
    assert!(!is_login_url("https://www.threads.com/@yita.fan"));
}

#[test]
fn same_text_ignores_crlf_and_trailing_newlines() {
    assert!(same_text("第一則\n第二行", "第一則\r\n第二行\n"));
    assert!(!same_text("第一則", "第一則改過"));
    assert!(!same_text("第一則", ""));
}

#[test]
fn over_limit_finds_the_offending_chunk() {
    assert_eq!(over_limit(&["短".to_owned(), "啊".repeat(501)]), Some(1));
    assert_eq!(over_limit(&["啊".repeat(500)]), None);
    assert_eq!(over_limit(&[]), None);
}

#[test]
fn entry_click_matches_aria_label_not_only_visible_text() {
    // 「新串文」入口是只有「＋」圖示的圖示按鈕，名稱只在 aria-label；
    // 只找 <button> 的可見文字會點不到（2026-12-11 實機回報誤報未登入）
    let js = click_button_js(COMPOSE_ENTRY_TEXT);
    assert!(js.contains("aria-label"), "{js}");
    assert!(js.contains(r#"[role="button"]"#), "{js}");
    assert!(js.contains(COMPOSE_ENTRY_TEXT), "{js}");
    // 找不到入口的訊息不能跟未登入混為一談
    assert_ne!(MSG_ENTRY_NOT_FOUND, MSG_NOT_LOGGED_IN);
    assert!(!MSG_ENTRY_NOT_FOUND.contains("尚未登入"));
}

#[test]
fn selectors_do_not_include_a_publish_button() {
    // 程式絕不點發佈：選擇器檔裡不該出現發佈鍵的定位方式
    let src = include_str!("threads_selectors.rs");
    assert!(!src.contains("發佈\""), "選擇器不應包含發佈鍵");
    assert!(src.contains(ADD_TO_THREAD_TEXT));
    assert!(src.contains(COMPOSE_ENTRY_TEXT));
}

#[test]
fn links_over_finds_the_chunk_with_more_than_five_links() {
    let links = |n: usize| -> String { (1..=n).map(|i| format!("https://a.com/p{i}\n")).collect() };
    assert_eq!(links_over(&[links(5)]), None, "剛好 5 個不擋");
    assert_eq!(links_over(&["短".to_owned(), links(6)]), Some(1));
    assert_eq!(links_over(&[]), None);
}
