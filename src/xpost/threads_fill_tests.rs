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
fn selectors_do_not_include_a_publish_button() {
    // 程式絕不點發佈：選擇器檔裡不該出現發佈鍵的定位方式
    let src = include_str!("threads_selectors.rs");
    assert!(!src.contains("發佈\""), "選擇器不應包含發佈鍵");
    assert!(src.contains(ADD_TO_THREAD_TEXT));
    assert!(src.contains(COMPOSE_ENTRY_TEXT));
}
