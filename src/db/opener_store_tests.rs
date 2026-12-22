use super::*;
use crate::db::open_db;
use std::path::Path;

fn row(hash: &str, raw: &str, edited: Option<&str>) -> OpenerRow {
    OpenerRow { source_hash: hash.into(), raw_text: raw.into(), edited_text: edited.map(str::to_owned) }
}

#[test]
fn auto_decision_follows_spec_72() {
    // 沒有紀錄：寫
    assert_eq!(auto_decision(None, "h1"), AutoDecision::Generate);
    // 輸入沒變：不寫（改過的也一樣不動）
    assert_eq!(auto_decision(Some(&row("h1", "a", None)), "h1"), AutoDecision::Unchanged);
    assert_eq!(auto_decision(Some(&row("h1", "a", Some("b"))), "h1"), AutoDecision::Unchanged);
    // 輸入變了、沒改過：寫
    assert_eq!(auto_decision(Some(&row("h1", "a", None)), "h2"), AutoDecision::Generate);
    // 輸入變了、改過或清空過（含空字串）：不蓋
    assert_eq!(auto_decision(Some(&row("h1", "a", Some("b"))), "h2"), AutoDecision::KeepEdited);
    assert_eq!(auto_decision(Some(&row("h1", "a", Some(""))), "h2"), AutoDecision::KeepEdited);
}

#[test]
fn stale_only_when_generated_hash_differs() {
    assert!(!row("h1", "a", None).is_stale("h1"));
    assert!(row("h1", "a", None).is_stale("h2"));
    // 使用者手打、還沒產生過（hash 空）：不提醒
    assert!(!row("", "", Some("手打")).is_stale("h2"));
}

#[test]
fn effective_and_confirm_rules() {
    assert_eq!(row("h", "AI 寫的", None).effective(), "AI 寫的");
    assert_eq!(row("h", "AI 寫的", Some("我改的")).effective(), "我改的");
    assert_eq!(row("h", "AI 寫的", Some("")).effective(), "");
    assert!(row("h", "a", Some("我改的")).edited_nonempty());
    assert!(!row("h", "a", Some("")).edited_nonempty());
    assert!(!row("h", "a", None).edited_nonempty());
}

#[test]
fn save_generated_replaces_and_clears_edit() {
    let conn = open_db(Path::new(":memory:")).unwrap();
    assert_eq!(load_opener(&conn, "k").unwrap(), None);
    save_generated(&conn, "k", "h1", "  第一版？ ", "m").unwrap();
    assert_eq!(load_opener(&conn, "k").unwrap(), Some(row("h1", "第一版？", None)));
    save_opener_edit(&conn, "k", "我改的？").unwrap();
    assert_eq!(load_opener(&conn, "k").unwrap(), Some(row("h1", "第一版？", Some("我改的？"))));
    save_generated(&conn, "k", "h2", "第二版？", "m").unwrap();
    assert_eq!(load_opener(&conn, "k").unwrap(), Some(row("h2", "第二版？", None)));
}

#[test]
fn edit_without_generated_row_and_clearing() {
    let conn = open_db(Path::new(":memory:")).unwrap();
    save_opener_edit(&conn, "k", "手打的？").unwrap();
    assert_eq!(load_opener(&conn, "k").unwrap(), Some(row("", "", Some("手打的？"))));
    save_opener_edit(&conn, "k", "").unwrap();
    assert_eq!(load_opener(&conn, "k").unwrap().unwrap().effective(), "");
}
