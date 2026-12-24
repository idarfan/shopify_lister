//! P2 類別查詢：先看本機快取，沒有才呼叫 Admin API，查到就存（查到 0 筆也存）。
//! 建議＝標題切詞逐詞查，挑最多 3 個最末端類別（`category::pick_suggestions`），只給使用者選，不自動套用。

use crate::category::{pick_suggestions, suggest_terms, Category};
use crate::db::category_store::{cached_search, save_search};
use anyhow::{anyhow, Result};
use rusqlite::Connection;
use std::future::Future;
use std::path::Path;

/// 搜尋詞最長幾個字（避免把整段描述貼進來）
pub const MAX_TERM_CHARS: usize = 40;

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub items: Vec<Category>,
    /// 這次是不是從本機快取拿的
    pub cached: bool,
    /// 查到了但沒存進快取等提醒（不擋使用）
    pub note: Option<String>,
}

/// 檢查搜尋詞：去掉前後空白，不可空白、不可太長
pub fn clean_term(term: &str) -> Result<String> {
    let t = term.trim();
    if t.is_empty() {
        return Err(anyhow!("請輸入要搜尋的類別關鍵字"));
    }
    if t.chars().count() > MAX_TERM_CHARS {
        return Err(anyhow!("關鍵字太長（最多 {} 個字）", MAX_TERM_CHARS));
    }
    Ok(t.to_owned())
}

/// 只在這個閉包裡開連線（連線不跨 await，指令的 future 才能跨執行緒）；打不開回 None
fn with_db<T>(db: Option<&Path>, f: impl FnOnce(&Connection) -> T) -> Option<T> {
    let conn = crate::db::open_db(db?).ok()?;
    Some(f(&conn))
}

/// 快取 → API → 存快取。`db` 是資料庫路徑（None＝不用快取）；`fetch` 由呼叫端提供（正式是 Admin API，測試用假的）
pub async fn search_with<F, Fut>(db: Option<&Path>, term: &str, fetch: F) -> Result<Found>
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = Result<Vec<Category>>>,
{
    let term = clean_term(term)?;
    if let Some(items) = with_db(db, |c| cached_search(c, &term)).flatten() {
        return Ok(Found { items, cached: true, note: None });
    }
    let items = fetch(term.clone()).await.map_err(|e| anyhow!("查詢 Shopify 類別失敗：{:#}", e))?;
    let note = match with_db(db, |c| save_search(c, &term, &items)) {
        None => Some("本機資料庫打不開，這次結果沒有存進快取".to_owned()),
        Some(saved) => saved.err().map(|e| format!("這次結果沒有存進快取：{:#}", e)),
    };
    Ok(Found { items, cached: false, note })
}

/// 建議：逐詞查（各詞都走快取）；全部失敗才報錯，部分失敗列在 note
pub async fn suggest_with<F, Fut>(db: Option<&Path>, title: &str, fetch: F) -> Result<Found>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = Result<Vec<Category>>>,
{
    let terms = suggest_terms(title);
    if terms.is_empty() {
        return Ok(Found { items: vec![], cached: true, note: Some("標題裡沒有可以搜尋的中文詞".to_owned()) });
    }
    let mut per_term = Vec::new();
    let mut errors = Vec::new();
    let mut all_cached = true;
    for term in &terms {
        match search_with(db, term, &fetch).await {
            Ok(found) => {
                all_cached &= found.cached;
                errors.extend(found.note);
                per_term.push(found.items);
            }
            Err(e) => errors.push(format!("{}：{:#}", term, e)),
        }
    }
    if per_term.is_empty() {
        return Err(anyhow!("類別建議查詢全部失敗：{}", errors.join("；")));
    }
    let note = (!errors.is_empty()).then(|| errors.join("；"));
    Ok(Found { items: pick_suggestions(&per_term), cached: all_cached, note })
}

/// 審閱畫面的「搜尋類別」
pub async fn search(term: &str) -> Result<Found> {
    let db = Path::new(crate::db::DB_PATH);
    search_with(Some(db), term, |t| async move { super::web_fill::search_store_categories(&t).await }).await
}

/// 審閱畫面的「建議類別」（依中文標題）
pub async fn suggest(title: &str) -> Result<Found> {
    let db = Path::new(crate::db::DB_PATH);
    suggest_with(Some(db), title, |t| async move { super::web_fill::search_store_categories(&t).await }).await
}

/// 審閱畫面選定或清掉類別（`product_key`＝正規化 Amazon 網址）；不是最末端或 ID 不合法就不存
pub fn choose_in(conn: &Connection, amazon_url: &str, cat: Option<&Category>) -> Result<()> {
    let key = crate::models::normalize_amazon_url(amazon_url);
    match cat {
        Some(c) => crate::db::category_store::save_category(conn, &key, c),
        None => crate::db::category_store::clear_category(conn, &key),
    }
}

/// 這件商品目前選定的類別（審閱畫面顯示用）
pub fn chosen_in(conn: &Connection, amazon_url: &str) -> Result<Option<Category>> {
    crate::db::category_store::load_category(conn, &crate::models::normalize_amazon_url(amazon_url))
}

#[cfg(test)]
#[path = "category_lookup_tests.rs"]
mod tests;
