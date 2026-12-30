//! 工作執行緒裡與 web-fill 有關的處理（S3）：建立商品改走網頁填寫、啟動補清、待清理筆數。

use crate::cdp;
use crate::models::ListedProduct;
use crate::shopify::{cleanup_pending_on_startup, fill_new_product_page, pending_cleanup_count, FillProgress, Later};
use crate::bridge::WorkerMsg;
use chromiumoxide::browser::Browser;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::sleep;

/// 待清理筆數的檢查間隔（背景清理完成後，畫面最晚這麼久會更新）
const PENDING_POLL_INTERVAL: Duration = Duration::from_secs(10);

const MSG_NO_BROWSER: &str = "程式啟動時沒有連上 9222 Chrome，無法開 Shopify 新增商品頁；請先啟動 Chrome 再重開程式，或改按「匯出 CSV（備用）」";

/// 「建立」：CDP 預檢 → 開 Shopify 新增商品頁填寫（只填不存，使用者自己按儲存）
pub async fn create_by_web_fill(
    browser: Option<&Browser>,
    product: ListedProduct,
    tx: &Sender<WorkerMsg>,
) -> Result<(ListedProduct, String), String> {
    cdp::precheck(cdp::CDP_VERSION_URL).await?;
    let browser = browser.ok_or_else(|| MSG_NO_BROWSER.to_owned())?;
    // std mpsc Sender 是 Send 但不是 Sync；包 Mutex 才能放進 Send + Sync 的進度回呼
    let later_tx = tx.clone();
    let tx = std::sync::Mutex::new(tx.clone());
    let progress = move |p: FillProgress| {
        if let Ok(tx) = tx.lock() {
            let _ = tx.send(WorkerMsg::FillProgress(p));
        }
    };
    let done = fill_new_product_page(browser, &product, &progress)
        .await
        .map_err(|e| format!("{:#}", e))?;
    if let Some(later) = done.later {
        // 存好後的背景工作（記商品 ID、改回草稿、補既有標籤、寫類別），結果另外送到狀態列（使用者裁示 12-17、P2）
        // P7l：使用者按了「捨棄」時改送 FillDiscarded，由主程式刪掉這次寫的本機已上架紀錄（沒有商品 ID 的才刪）
        let listed_id = product.id.clone();
        tokio::spawn(async move {
            let msg = match later.await {
                Ok(Later { status, discarded: true }) => WorkerMsg::FillDiscarded { listed_id, status },
                Ok(Later { status, .. }) => WorkerMsg::Status(status),
                Err(e) => WorkerMsg::Status(format!("⚠️ 存好後的背景工作（記商品 ID、補既有標籤、寫類別）中斷：{}", e)),
            };
            let _ = later_tx.send(msg);
        });
    }
    // P3：網址代碼撞名改成 -2、-3（或去掉了編號）時寫回 #01，存檔記下的網址代碼才和網頁上一致
    let product = match done.handle_override {
        Some(h) => {
            let mut overrides = product.shopify_field_overrides.clone();
            overrides.insert(crate::db::listed_handle_store::FIELD_HANDLE, h);
            ListedProduct { shopify_field_overrides: overrides, ..product }
        }
        None => product,
    };
    Ok((product, done.report.status_message()))
}

/// 啟動補清：處理上次留下、分頁已關閉的上傳圖片；結果顯示在狀態列（詳細寫在 image_cache/upload_cleanup.log）
pub fn spawn_startup_cleanup(browser: Arc<Browser>, tx: Sender<WorkerMsg>) {
    tokio::spawn(async move {
        let text = match cleanup_pending_on_startup(&browser).await {
            Ok(lines) if lines.is_empty() => return,
            Ok(lines) => format!(
                "啟動時處理上次留下的上傳圖片 {} 筆：{}（檔案 ID 見 image_cache\\upload_cleanup.log）",
                lines.len(),
                lines.iter().map(|l| status_summary(l)).collect::<Vec<_>>().join("；")
            ),
            Err(e) => format!("⚠️ 啟動補清失敗（上傳圖片仍在待清理清單，下次啟動再試）：{:#}", e),
        };
        let _ = tx.send(WorkerMsg::Status(text));
        send_pending_count(&tx).await;
    });
}

async fn send_pending_count(tx: &Sender<WorkerMsg>) {
    let count = pending_cleanup_count().await.map_err(|e| format!("{:#}", e));
    let _ = tx.send(WorkerMsg::PendingCleanup(count));
}

/// 定期讀待清理清單筆數，有變化才通知畫面（S2b r3 質詢 1：避免檔案庫默默累積）
pub fn spawn_pending_watch(tx: Sender<WorkerMsg>) {
    tokio::spawn(async move {
        let mut last: Option<Result<usize, String>> = None;
        loop {
            let count = pending_cleanup_count().await.map_err(|e| format!("{:#}", e));
            if last.as_ref() != Some(&count) {
                if tx.send(WorkerMsg::PendingCleanup(count.clone())).is_err() {
                    return; // 畫面已關閉
                }
                last = Some(count);
            }
            sleep(PENDING_POLL_INTERVAL).await;
        }
    });
}

/// 狀態列只放摘要：去掉「啟動補清：」前綴、分頁 ID 縮成前 8 碼、拿掉檔案 ID 清單（完整內容在 log；S3 實測回饋）
fn status_summary(line: &str) -> String {
    let line = line.strip_prefix("啟動補清：").unwrap_or(line);
    let line = line.split(" [").next().unwrap_or(line).trim_end();
    match line.strip_prefix("分頁 ").and_then(|rest| rest.split_once('：')) {
        Some((id, rest)) => format!("分頁 {}…：{}", id.chars().take(8).collect::<String>(), rest),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::status_summary;

    #[test]
    fn startup_status_is_short() {
        let line = "啟動補清：分頁 8D5F0AF57938F7D62F0C69A026A68BDE：分頁已關閉；刪除 16 個未使用檔案，保留 0 個使用中，0 個已不存在 [\"gid://shopify/MediaImage/1\"]";
        assert_eq!(
            status_summary(line),
            "分頁 8D5F0AF5…：分頁已關閉；刪除 16 個未使用檔案，保留 0 個使用中，0 個已不存在"
        );
        assert_eq!(status_summary("分頁 ABCDEF1234：仍開著，重新盯住"), "分頁 ABCDEF12…：仍開著，重新盯住");
    }
}
