//! 審閱頁「🖼 重畫這張圖」改在背景執行緒跑（規格裁示 10）：
//! 原本 `Action::Rerender` 在 UI 執行緒同步重畫，畫面凍住、看不出有沒有在處理。
//! 現在按下後立刻回到畫面，顯示 ⏳ 狀態與轉圈，期間停用重畫、送出與修改；做完自動重新載入。

use crate::db::{open_db, DB_PATH};
use crate::review::{self, ReviewData};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

/// 進行中的重畫工作
pub(super) struct RerenderJob {
    pub image_id: i64,
    pub started: Instant,
    rx: Receiver<Result<i64, String>>,
}

impl RerenderJob {
    /// 已經過的秒數（畫面顯示用）
    pub fn elapsed_secs(&self) -> f32 {
        self.started.elapsed().as_secs_f32()
    }

    /// 還沒做完回 None；做完回結果。執行緒意外結束（沒送結果）也回 Err，按鍵一定會解除
    pub fn poll(&self) -> Option<Result<i64, String>> {
        match self.rx.try_recv() {
            Ok(res) => Some(res),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("重畫中斷（背景工作意外結束）".to_owned())),
        }
    }
}

/// 在背景執行 `work`；做完呼叫 `wake`（叫醒畫面重繪）。panic 會轉成 Err
pub(super) fn spawn_with<W, F>(image_id: i64, work: W, wake: F) -> RerenderJob
where
    W: FnOnce() -> Result<i64, String> + Send + 'static,
    F: FnOnce() + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err("重畫途中發生內部錯誤".to_owned()));
        let _ = tx.send(res);
        wake();
    });
    RerenderJob { image_id, started: Instant::now(), rx }
}

/// 重畫一張圖（自己開 DB 連線，不跟 UI 執行緒共用）
pub(super) fn spawn(data: ReviewData, image_id: i64, ctx: eframe::egui::Context) -> RerenderJob {
    let work = move || {
        let conn = open_db(Path::new(DB_PATH)).map_err(|e| format!("{e:#}"))?;
        review::rerender(&conn, &data, image_id).map_err(|e| format!("{e:#}"))
    };
    spawn_with(image_id, work, move || ctx.request_repaint())
}

/// 做完後顯示的訊息
pub(super) fn done_note(res: &Result<i64, String>, secs: f32) -> String {
    match res {
        Ok(idx) => format!("✅ 圖 {idx} 已依目前譯文重畫（{secs:.1} 秒）"),
        Err(e) => format!("❌ 重畫失敗：{e}"),
    }
}

/// 進行中的狀態文字
pub(super) fn running_note(idx: Option<i64>, secs: f32) -> String {
    let which = idx.map_or_else(|| "圖片".to_owned(), |i| format!("圖 {i}"));
    format!("⏳ 正在重畫{which}（已 {secs:.0} 秒）：完成後自動重新載入，期間不能重畫其他圖、送出或修改。")
}

#[cfg(test)]
#[path = "review_rerender_tests.rs"]
mod tests;
