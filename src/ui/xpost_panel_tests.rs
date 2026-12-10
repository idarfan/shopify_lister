use super::*;
use std::sync::mpsc::channel;

fn pending() -> PendingFill {
    PendingFill { text: "團購文".to_owned(), images: vec!["a.png".to_owned(), "b.png".to_owned()] }
}

fn cmd() -> WorkerCmd {
    WorkerCmd::FillXPost { product_key: "k".into(), text: "t".into(), images: vec![], max_image_bytes: 1 }
}

#[test]
fn confirm_message_states_counts_and_no_publish() {
    let m = confirm_message(&pending(), None);
    assert!(m.contains("3 字、2 張圖"));
    assert!(m.contains("不會發佈"));
    assert!(!m.contains("已填入過"));
}

#[test]
fn confirm_message_repeats_duplicate_notice() {
    let prior = PriorFills { count: 1, last_filled_at: "2026-12-08 10:00:00".into() };
    assert!(confirm_message(&pending(), Some(&prior)).contains("此商品已填入過 X"));
}

#[test]
fn dispatch_ok_enters_filling() {
    let (tx, _rx) = channel();
    assert!(dispatch_fill(&tx, cmd()).0);
}

#[test]
fn dispatch_failure_does_not_get_stuck_filling() {
    let (tx, rx) = channel();
    drop(rx);
    let (filling, status) = dispatch_fill(&tx, cmd());
    assert!(!filling);
    assert!(status.starts_with("❌"));
}
