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

/// T1 質詢 3：測試暫存資料夾，離開範圍（含測試失敗 panic）就整個刪掉。
/// 以前各測試只建不刪，每跑一次 `cargo test` 在 TMPDIR 多留一份（2026-12-31 實測 24 種、各 11 份）
pub(crate) struct TestDir(std::path::PathBuf);

impl TestDir {
    /// `temp_dir()/<名稱>_<run_id>`，建好空資料夾
    pub(crate) fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("{}_{}", name, run_id()));
        std::fs::create_dir_all(&path).expect("建立測試暫存資料夾失敗");
        Self(path)
    }

    pub(crate) fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 暫存資料夾裡的測試 DB：連線先關、再刪資料夾（欄位照宣告順序 drop）
pub(crate) struct TestDb {
    conn: rusqlite::Connection,
    _dir: TestDir,
}

impl TestDb {
    /// `<名稱>_<run_id>/t.db`
    pub(crate) fn new(name: &str) -> Self {
        let dir = TestDir::new(name);
        let conn = crate::db::open_db(&dir.path().join("t.db")).expect("開啟測試 DB 失敗");
        Self { conn, _dir: dir }
    }
}

impl std::ops::Deref for TestDb {
    type Target = rusqlite::Connection;
    fn deref(&self) -> &Self::Target {
        &self.conn
    }
}

impl std::ops::DerefMut for TestDb {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.conn
    }
}

/// 暫存資料夾裡的 DB 路徑（已建好 schema）；用完就刪資料夾
pub(crate) struct TestDbPath {
    path: std::path::PathBuf,
    _dir: TestDir,
}

impl TestDbPath {
    pub(crate) fn new(name: &str) -> Self {
        let dir = TestDir::new(name);
        let path = dir.path().join("t.db");
        crate::db::open_db(&path).expect("建立測試 DB 失敗");
        Self { path, _dir: dir }
    }
}

impl std::ops::Deref for TestDbPath {
    type Target = std::path::PathBuf;
    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dir_and_db_are_removed_when_dropped() {
        let dir = TestDir::new("t1q3_dir");
        let kept = dir.path().to_path_buf();
        std::fs::write(kept.join("a.txt"), b"x").unwrap();
        drop(dir);
        assert!(!kept.exists(), "資料夾要整個刪掉");

        let db = TestDb::new("t1q3_db");
        db.execute_batch("CREATE TABLE IF NOT EXISTS t1q3 (x INTEGER)").unwrap();
        let folder = std::path::Path::new(db.path().unwrap()).parent().unwrap().to_path_buf();
        assert!(folder.exists());
        drop(db);
        assert!(!folder.exists(), "連線關掉後資料夾刪掉");

        let p = TestDbPath::new("t1q3_path");
        let folder = p.parent().unwrap().to_path_buf();
        assert!(p.exists());
        drop(p);
        assert!(!folder.exists());
    }

    #[test]
    fn test_dir_is_removed_even_when_the_test_panics() {
        let mut seen = None;
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let dir = TestDir::new("t1q3_panic");
            seen = Some(dir.path().to_path_buf());
            panic!("測試失敗");
        }));
        assert!(r.is_err());
        assert!(!seen.unwrap().exists());
    }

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
