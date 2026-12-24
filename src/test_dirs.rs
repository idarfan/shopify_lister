//! 測試用暫存路徑的唯一識別（P1 r1 質詢 4，另開單位 T1）。
//! 以前測試用 `temp_dir()/<名稱>_<pid>`，沙盒的 PID namespace 會重用 pid，
//! 上一次留下的檔案（例如 t.db）讓新的一次測試讀到舊資料而失敗。
//! `run_id()` 每次呼叫都不同（pid＋時間＋計數），放進原本放 pid 的位置即可。

use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// 每次呼叫都不同的識別字串；同一個路徑要用兩次時，請存成變數再用
pub(crate) fn run_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{}_{}_{}", std::process::id(), nanos, n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_call_is_different_even_back_to_back() {
        let ids: Vec<String> = (0..200).map(|_| run_id()).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len());
        assert!(ids[0].starts_with(&format!("{}_", std::process::id())), "仍帶 pid，方便辨認是哪一次測試留下的");
    }

    #[test]
    fn same_name_never_reuses_leftover_dir() {
        // 模擬 pid 重用：上一次留下同名資料夾裡的檔案，新的一次拿到的路徑不同、裡面是空的
        let old = std::env::temp_dir().join(format!("t1_leftover_{}", std::process::id()));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("t.db"), b"stale").unwrap();
        let fresh = std::env::temp_dir().join(format!("t1_leftover_{}", run_id()));
        assert_ne!(fresh, old);
        assert!(!fresh.join("t.db").exists());
        let _ = std::fs::remove_dir_all(&old);
    }
}
