//! 捨棄留在原頁（2027-01-01 實測）：新增商品頁按「捨棄」後網址仍是 `/products/new`，
//! 標題清空、儲存列移出畫面，不會回到商品列表。只看網址會一直當成「還在編輯」。
//!
//! 判斷（使用者 2027-01-02 同意）：先看過「標題有字＋儲存列在畫面上」，之後網址沒變、
//! 連續 `CLEARED_POLLS` 次都是「標題空＋儲存列不在畫面上」才算捨棄。
//! 剛打開的新頁也是標題空、沒有儲存列，所以一定要先看過有字的狀態。不看媒體區（S2b r2 必改 1）。

use chromiumoxide::page::Page;
use serde::Deserialize;
use std::time::Duration;
use tokio::time::timeout;

pub(super) const DISCARD_JS: &str = include_str!("../js/new_product_discard.js");
/// 連續幾次輪詢都是清空狀態才算捨棄（每次間隔 2 秒），避開表單重新載入時的一瞬間
const CLEARED_POLLS: u32 = 2;

/// 新增商品頁上讀到的表單訊號
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(super) struct FormSignal {
    /// 標題欄有沒有字；找不到標題欄為 None
    pub title: Option<bool>,
    /// 儲存列是否在畫面上
    pub bar: bool,
}

/// 判斷狀態：看過有字的表單沒有、連續幾次是清空狀態
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct DiscardWatch {
    dirty_seen: bool,
    cleared: u32,
}

impl DiscardWatch {
    /// 收進一次訊號，回傳新狀態（不改原值）
    pub(super) fn observe(self, s: FormSignal) -> DiscardWatch {
        match (s.title, s.bar) {
            (Some(true), true) => DiscardWatch { dirty_seen: true, cleared: 0 },
            (Some(false), false) if self.dirty_seen => DiscardWatch { cleared: self.cleared + 1, ..self },
            _ => DiscardWatch { cleared: 0, ..self },
        }
    }

    pub(super) fn discarded(&self) -> bool {
        self.dirty_seen && self.cleared >= CLEARED_POLLS
    }
}

pub(super) fn parse_signal(raw: &str) -> Option<FormSignal> {
    serde_json::from_str(raw).ok()
}

/// 讀一次表單訊號；讀不到（逾時、凍結分頁、頁面還在載入）回傳 None，不拿來判斷
pub(super) async fn read_signal(page: &Page, wait: Duration) -> Option<FormSignal> {
    let expr = format!("({})(null)", DISCARD_JS.trim_end().trim_end_matches(';'));
    let raw = timeout(wait, page.evaluate_expression(expr))
        .await
        .ok()?
        .ok()?
        .into_value::<String>()
        .ok()?;
    parse_signal(&raw)
}

#[cfg(test)]
#[path = "discard_watch_tests.rs"]
mod tests;
