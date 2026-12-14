use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(5);

fn wait(job: &RerenderJob) -> Done {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(res) = job.poll() {
            return res;
        }
        assert!(Instant::now() < deadline, "背景工作沒有在期限內結束");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// 裁示 10：按下後不等重畫做完就回來（UI 執行緒不會凍住）
#[test]
fn spawn_returns_before_work_finishes() {
    let (go_tx, go_rx) = mpsc::channel::<()>();
    let job = spawn_with(7, move || {
        go_rx.recv().ok();
        Ok((3, Positions::Recomputed { mismatched: 0, ocr_failed: 0 }, vec![]))
    }, || {});
    assert_eq!(job.image_id, 7);
    assert!(job.poll().is_none(), "工作還在跑時 poll 回 None（畫面顯示 ⏳）");
    go_tx.send(()).unwrap();
    assert_eq!(wait(&job), Ok((3, Positions::Recomputed { mismatched: 0, ocr_failed: 0 }, vec![])));
}

#[test]
fn failure_and_panic_both_end_as_error() {
    let failed = spawn_with(1, || Err("壞掉".to_owned()), || {});
    assert_eq!(wait(&failed), Err("壞掉".to_owned()));
    let panicked = spawn_with(1, || panic!("測試用"), || {});
    assert!(wait(&panicked).unwrap_err().contains("內部錯誤"), "panic 也要解除按鍵");
}

#[test]
fn wake_is_called_after_result_is_sent() {
    let woke = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&woke);
    let job = spawn_with(1, || Ok((2, Positions::NoSource, vec![])), move || flag.store(true, Ordering::SeqCst));
    assert_eq!(wait(&job), Ok((2, Positions::NoSource, vec![])));
    let deadline = Instant::now() + WAIT;
    while !woke.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn notes() {
    assert_eq!(done_note(&Ok((4, Positions::Recomputed { mismatched: 0, ocr_failed: 0 }, vec![])), 0.43), "✅ 圖 4 已重畫：字框用現行程式重算，從原圖重新擦字、畫字（0.4 秒）");
    let dropped = done_note(&Ok((4, Positions::Recomputed { mismatched: 1, ocr_failed: 0 }, vec![])), 0.43);
    assert!(dropped.contains("其中 1 段位置對不上，列為未換字"), "{dropped}");
    let ocr = done_note(&Ok((4, Positions::Recomputed { mismatched: 0, ocr_failed: 2 }, vec![])), 0.43);
    assert!(ocr.starts_with("✅ 圖 4 已重畫") && ocr.contains("2 段裁切重跑 OCR 失敗，先用大約範圍畫"), "{ocr}");
    let old = done_note(&Ok((3, Positions::NoSource, vec![])), 2.0);
    assert!(old.starts_with("✅ 圖 3 已從原圖重畫（2.0 秒）") && old.contains("🔁 重翻這張"), "{old}");
    assert_eq!(done_note(&Err("x".to_owned()), 1.0), "❌ 重畫失敗：x");
    // 裁示 60：照片大字 AI 修補失敗也寫進完成訊息
    let repair = done_note(&Ok((7, Positions::Recomputed { mismatched: 0, ocr_failed: 0 }, vec!["照片大字的 AI 修補失敗，改用一般修補（x）".into()])), 1.0);
    assert!(repair.starts_with("✅ 圖 7 已重畫") && repair.contains("⚠️ 照片大字的 AI 修補失敗"), "{repair}");
    assert!(running_note(Some(4), 3.2).starts_with("⏳ 正在重畫圖 4（已 3 秒）"));
}
