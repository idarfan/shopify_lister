//! 背景工作：填入 X 發文（x-post-spec P3）。
//! CDP 預檢 → 附圖前處理（超過上限壓縮到暫存，用完即刪）→ 開自己的分頁逐字填入、附圖 → 回報。
//! 填完分頁保持開著，發佈由使用者自己按。

use crate::cdp::{precheck, CDP_VERSION_URL};
use crate::db::x_posts_store::record_x_post;
use crate::db::{open_db, DB_PATH};
use futures::FutureExt;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use crate::bridge::WorkerMsg;
use crate::xpost::fill::{absolute, fill_x_post};
use crate::xpost::images::prepare;
use chromiumoxide::browser::Browser;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

/// `product_key`：預覽所屬的商品，隨結果送回（P4 寫進 x_posts）
pub async fn fill(
    browser: Option<&Browser>,
    product_key: String,
    text: String,
    images: Vec<String>,
    max_image_bytes: u64,
    msg_tx: &Sender<WorkerMsg>,
) {
    let res = guard(run(browser, &text, &images, max_image_bytes, msg_tx)).await.map(|ok| ok + &record(&product_key, &text, &images));
    let _ = msg_tx.send(WorkerMsg::XFilled { product_key, res });
}

/// 填入途中 panic 也一定回報錯誤，畫面才會解除「填入中」（P4 r1 質詢 1）
pub async fn guard<F: Future<Output = Result<String, String>>>(work: F) -> Result<String, String> {
    match AssertUnwindSafe(work).catch_unwind().await {
        Ok(res) => res,
        Err(payload) => {
            let detail = payload
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "未知原因".to_owned());
            eprintln!("[x_post] 填入途中發生內部錯誤：{detail}");
            Err(format!("填入途中發生內部錯誤（{detail}）；X 分頁若已開啟會保留，請檢查後再試"))
        }
    }
}

/// 填入成功才記一筆 x_posts（P4）；記錄失敗不影響已填好的分頁，只在狀態列附註
fn record(product_key: &str, text: &str, images: &[String]) -> String {
    record_at(Path::new(DB_PATH), product_key, text, images)
}

fn record_at(db: &Path, product_key: &str, text: &str, images: &[String]) -> String {
    let saved = open_db(db).and_then(|conn| record_x_post(&conn, product_key, text, images));
    match saved {
        Ok(_) => String::new(),
        Err(e) => {
            eprintln!("[x_posts] 寫入紀錄失敗：{e:#}");
            format!("（⚠ 填入紀錄沒寫進資料庫：{e:#}；下次預覽不會出現重複提醒）")
        }
    }
}

async fn run(
    browser: Option<&Browser>,
    text: &str,
    images: &[String],
    max_image_bytes: u64,
    msg_tx: &Sender<WorkerMsg>,
) -> Result<String, String> {
    precheck(CDP_VERSION_URL).await?;
    let browser = browser.ok_or("未連接 9222 Chrome：請確認 Chrome 已開啟遠端除錯後重開本程式")?;
    let paths: Vec<PathBuf> = images.iter().map(|p| absolute(p)).collect();
    let (upload, _temp) = prepare(&paths, max_image_bytes, &std::env::temp_dir()).map_err(|e| format!("{e:#}"))?;
    let status_tx = msg_tx.clone();
    let progress = move |s: String| {
        let _ = status_tx.send(WorkerMsg::Status(s));
    };
    // _temp 在函式結束（附圖已上傳完）時刪除壓縮暫存檔
    let report = fill_x_post(browser, text, &upload, &progress).await.map_err(|e| format!("{e:#}"))?;
    Ok(format!(
        "✅ 已在 X 分頁填好團購文（{} 字、{} 張圖）。請到 Chrome 的 X 分頁檢查，沒問題再自己按「Post」發佈（程式不會發佈）",
        report.chars, report.images
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn panic_during_fill_is_reported_as_error() {
        let res = guard(async {
            panic!("模擬內部錯誤");
            #[allow(unreachable_code)]
            Ok(String::new())
        })
        .await;
        let err = res.unwrap_err();
        assert!(err.contains("內部錯誤") && err.contains("模擬內部錯誤"), "{err}");
    }

    #[tokio::test]
    async fn normal_results_pass_through() {
        assert_eq!(guard(async { Ok("ok".to_owned()) }).await, Ok("ok".to_owned()));
        assert_eq!(guard(async { Err("e".to_owned()) }).await, Err("e".to_owned()));
    }

    /// P4 r1 質詢 2：x_posts 寫不進去時只在狀態列附註，不影響填入結果
    #[test]
    fn record_failure_appends_warning() {
        let note = record_at(Path::new("/nonexistent-dir-for-test/products.db"), "k", "t", &[]);
        assert!(note.contains("⚠ 填入紀錄沒寫進資料庫"), "{note}");
    }
}
