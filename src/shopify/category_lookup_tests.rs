use super::*;
use crate::category::GID_PREFIX;
use std::cell::RefCell;

fn fresh_db(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("category_lookup_{}_{}", name, crate::test_dirs::run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.db");
    crate::db::open_db(&path).unwrap();
    path
}

fn cached(db: &std::path::Path, term: &str) -> Option<Vec<Category>> {
    cached_search(&crate::db::open_db(db).unwrap(), term)
}

fn cat(short: &str, name: &str, leaf: bool) -> Category {
    Category { id: format!("{GID_PREFIX}{short}"), name: name.to_owned(), full_name: format!("上層 > {name}"), is_leaf: leaf }
}

#[test]
fn term_must_be_non_blank_and_short() {
    assert_eq!(clean_term("  露營燈 ").unwrap(), "露營燈");
    assert!(clean_term("   ").is_err());
    assert!(clean_term(&"字".repeat(MAX_TERM_CHARS + 1)).is_err());
    assert!(clean_term(&"字".repeat(MAX_TERM_CHARS)).is_ok());
}

#[tokio::test]
async fn second_search_comes_from_cache_without_api() {
    let conn = fresh_db("cache");
    let calls = RefCell::new(0);
    let fetch = |_t: String| {
        *calls.borrow_mut() += 1;
        async { Ok(vec![cat("sg-4-2-3", "露營燈具", true)]) }
    };
    let first = search_with(Some(conn.as_path()), "露營燈", fetch).await.unwrap();
    assert!(!first.cached);
    assert_eq!(first.note, None);
    let second = search_with(Some(conn.as_path()), " 露營燈", |_t: String| async { Err(anyhow!("不該呼叫 API")) }).await.unwrap();
    assert!(second.cached);
    assert_eq!(second.items, first.items);
    assert_eq!(*calls.borrow(), 1);
}

#[tokio::test]
async fn api_failure_is_error_and_not_cached() {
    let conn = fresh_db("fail");
    let err = search_with(Some(conn.as_path()), "露營燈", |_t: String| async { Err(anyhow!("HTTP 503")) }).await.unwrap_err();
    assert!(format!("{err:#}").contains("HTTP 503"), "{err:#}");
    assert_eq!(cached(&conn, "露營燈"), None, "失敗不寫快取，下次會重查");
}

#[tokio::test]
async fn without_db_still_returns_results_with_note() {
    let found = search_with(None, "露營燈", |_t: String| async { Ok(vec![cat("sg-4-2-3", "露營燈具", true)]) }).await.unwrap();
    assert_eq!(found.items.len(), 1);
    assert!(found.note.unwrap().contains("快取"));
}

#[tokio::test]
async fn suggest_uses_title_terms_and_picks_leaves() {
    let conn = fresh_db("suggest");
    let seen = RefCell::new(Vec::new());
    let fetch = |t: String| {
        seen.borrow_mut().push(t.clone());
        async move {
            Ok(match t.as_str() {
                "露營燈" => vec![cat("sg-4-2-3", "露營燈具", true)],
                "手電筒兩用" => vec![cat("ha-15-16-1", "手電筒", false), cat("ha-14-6", "手電筒配件", true)],
                _ => vec![],
            })
        }
    };
    let found = suggest_with(Some(conn.as_path()), "LED露營燈 手電筒兩用 CL-9301C", fetch).await.unwrap();
    assert_eq!(*seen.borrow(), vec!["露營燈", "手電筒兩用"], "型號不拿去查");
    let ids: Vec<&str> = found.items.iter().map(|c| c.short_id()).collect();
    assert_eq!(ids, vec!["sg-4-2-3", "ha-14-6"]);
    assert_eq!(found.note, None);
}

#[tokio::test]
async fn suggest_partial_failure_noted_all_failure_error() {
    let conn = fresh_db("partial");
    let fetch = |t: String| async move {
        if t == "露營燈" { Ok(vec![cat("sg-4-2-3", "露營燈具", true)]) } else { Err(anyhow!("逾時")) }
    };
    let found = suggest_with(Some(conn.as_path()), "露營燈 象牙白", fetch).await.unwrap();
    assert_eq!(found.items.len(), 1);
    assert!(found.note.unwrap().contains("象牙白"));
    let none = suggest_with(Some(conn.as_path()), "化妝刷 腮紅刷", |_t: String| async { Err(anyhow!("逾時")) }).await;
    assert!(none.is_err());
}

#[tokio::test]
async fn suggest_without_cjk_terms_is_empty_not_error() {
    let found = suggest_with(None, "PYKES PEAK 300ml", |_t: String| async { Err(anyhow!("不該呼叫")) }).await.unwrap();
    assert!(found.items.is_empty());
    assert!(found.note.unwrap().contains("沒有可以搜尋"));
}

#[test]
fn choose_saves_by_normalized_url_and_clears() {
    let db = fresh_db("choose");
    let conn = crate::db::open_db(&db).unwrap();
    let url = "https://www.amazon.co.jp/dp/B0TEST0001?th=1";
    choose_in(&conn, url, Some(&cat("sg-4-2-3", "露營燈具", true))).unwrap();
    assert_eq!(chosen_in(&conn, "https://www.amazon.co.jp/dp/B0TEST0001").unwrap().unwrap().short_id(), "sg-4-2-3");
    assert!(choose_in(&conn, url, Some(&cat("ha-15-16-1", "手電筒", false))).is_err(), "不是最末端不存");
    assert_eq!(chosen_in(&conn, url).unwrap().unwrap().short_id(), "sg-4-2-3", "存失敗時原本的選擇不變");
    choose_in(&conn, url, None).unwrap();
    assert_eq!(chosen_in(&conn, url).unwrap(), None);
}
