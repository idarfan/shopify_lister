//! 審閱頁「🖼 重畫這張圖」改在背景執行緒跑（規格裁示 10）：
//! 原本在 UI 執行緒同步重畫，畫面凍住、看不出有沒有在處理。
//! 現在按下後立刻回到畫面，顯示 ⏳ 狀態與轉圈，期間停用重畫、送出與修改；做完自動重新載入。
//! v0.9.0 換 Tauri：背景工作與訊息文案原樣搬出，做完由 Tauri 端 emit 事件通知前端。

use crate::db::{open_db, DB_PATH};
use crate::review::{self, ReviewData};
use crate::translate::image_positions::Positions;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

/// 重畫結果：成功＝（圖序號, 字框是否用現行程式重算, 要提醒的事）
pub type Done = Result<(i64, Positions, Vec<String>), String>;

/// 進行中的重畫工作
pub struct RerenderJob {
    pub image_id: i64,
    pub started: Instant,
    rx: Receiver<Done>,
}

impl RerenderJob {
    /// 已經過的秒數（畫面顯示用）
    pub fn elapsed_secs(&self) -> f32 {
        self.started.elapsed().as_secs_f32()
    }

    /// 還沒做完回 None；做完回結果。執行緒意外結束（沒送結果）也回 Err，按鍵一定會解除
    pub fn poll(&self) -> Option<Done> {
        match self.rx.try_recv() {
            Ok(res) => Some(res),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("重畫中斷（背景工作意外結束）".to_owned())),
        }
    }
}

/// 在背景執行 `work`；做完呼叫 `wake`。panic 會轉成 Err
pub fn spawn_with<W, F>(image_id: i64, work: W, wake: F) -> RerenderJob
where
    W: FnOnce() -> Done + Send + 'static,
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

/// 重畫一張圖（自己開 DB 連線，不跟介面執行緒共用）
pub fn spawn<F>(data: ReviewData, image_id: i64, wake: F) -> RerenderJob
where
    F: FnOnce() + Send + 'static,
{
    let work = move || {
        let conn = open_db(Path::new(DB_PATH)).map_err(|e| format!("{e:#}"))?;
        review::rerender(&conn, &data, image_id).map_err(|e| format!("{e:#}"))
    };
    spawn_with(image_id, work, wake)
}

/// 做完後顯示的訊息
pub fn done_note(res: &Done, secs: f32) -> String {
    let mut note = base_note(res, secs);
    // 裁示 60：照片大字 AI 修補失敗（已改用一般修補）
    if let Ok((_, _, warnings)) = res {
        warnings.iter().for_each(|w| note.push_str(&format!("。⚠️ {w}")));
    }
    note
}

fn base_note(res: &Done, secs: f32) -> String {
    match res {
        Ok((idx, Positions::Recomputed { mismatched, ocr_failed }, _)) => {
            let mut note = format!("✅ 圖 {idx} 已重畫：字框用現行程式重算，從原圖重新擦字、畫字（{secs:.1} 秒）");
            if *mismatched > 0 {
                note.push_str(&format!("。⚠️ 其中 {mismatched} 段位置對不上，列為未換字"));
            }
            if *ocr_failed > 0 {
                note.push_str(&format!("。⚠️ {ocr_failed} 段裁切重跑 OCR 失敗，先用大約範圍畫（下次重畫再試）"));
            }
            note
        }
        Ok((idx, Positions::NoSource, _)) => format!(
            "✅ 圖 {idx} 已從原圖重畫（{secs:.1} 秒）。⚠️ 這張是舊翻譯，沒有存位置來源，字框沿用舊的；新的位置修正要按「🔁 重翻這張」才會套用"
        ),
        Err(e) => format!("❌ 重畫失敗：{e}"),
    }
}

/// 進行中的狀態文字
pub fn running_note(idx: Option<i64>, secs: f32) -> String {
    let which = idx.map_or_else(|| "圖片".to_owned(), |i| format!("圖 {i}"));
    format!("⏳ 正在重畫{which}（已 {secs:.0} 秒）：完成後自動重新載入，期間不能重畫其他圖、送出或修改。")
}

#[cfg(test)]
#[path = "rerender_tests.rs"]
mod tests;
