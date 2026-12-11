//! 背景工作：填入 Threads 串文（threads-post-spec 第二階段）。
//! CDP 預檢 → 附圖前處理（超過上限壓縮到暫存，用完即刪）→ 開自己的分頁逐則填入、第一則附圖 → 回報。
//! 填完分頁保持開著，發佈由使用者自己按。與 X 版不同：不寫 x_posts 紀錄（那是 X 專用的重複提醒），
//! Threads 目前沒有重複填入提醒。

use crate::cdp::{precheck, CDP_VERSION_URL};
use crate::bridge::WorkerMsg;
use crate::xpost::images::prepare;
use crate::xpost::threads_fill::{absolute, fill_threads_post};
use chromiumoxide::browser::Browser;
use futures::FutureExt;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

/// `product_key`：預覽所屬的商品，隨結果送回
pub async fn fill(
    browser: Option<&Browser>,
    product_key: String,
    chunks: Vec<String>,
    images: Vec<String>,
    max_image_bytes: u64,
    msg_tx: &Sender<WorkerMsg>,
) {
    let res = guard(run(browser, &chunks, &images, max_image_bytes, msg_tx)).await;
    let _ = msg_tx.send(WorkerMsg::ThreadsFilled { product_key, res });
}

/// 填入途中 panic 也一定回報錯誤，畫面才會解除「填入中」（與 X 版相同做法）
pub async fn guard<F: Future<Output = Result<String, String>>>(work: F) -> Result<String, String> {
    match AssertUnwindSafe(work).catch_unwind().await {
        Ok(res) => res,
        Err(payload) => {
            let detail = payload
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "未知原因".to_owned());
            eprintln!("[threads] 填入途中發生內部錯誤：{detail}");
            Err(format!("填入途中發生內部錯誤（{detail}）；Threads 分頁若已開啟會保留，請檢查後再試"))
        }
    }
}

async fn run(
    browser: Option<&Browser>,
    chunks: &[String],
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
    let report = fill_threads_post(browser, chunks, &upload, &progress).await.map_err(|e| format!("{e:#}"))?;
    let img_note = if images.is_empty() {
        "，無附圖".to_owned()
    } else if report.images == 0 {
        "，附圖未成功（分頁已保留，請檢查）".to_owned()
    } else {
        format!("、{} 張圖", report.images)
    };
    Ok(format!(
        "✅ 已在 Threads 分頁填好串文（共 {} 則、{} 字{}）。請到 Chrome 的 Threads 分頁逐則檢查，沒問題再自己按「發佈」（程式不會發佈）",
        report.posts, report.chars, img_note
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
}
