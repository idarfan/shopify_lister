//! 既有標籤補上（使用者裁示 2026-12-17）：新版新增商品頁的標籤欄，店裡已有的標籤用程式選
//! 只會打勾、不會加進欄位（實測；Sidekick 也說沒有官方支援的寫法）。改成：
//! - 頁面上只加新標籤，既有標籤先記下來；
//! - 背景盯住自開分頁，使用者按儲存（網址變 `/products/<id>`）後，用 Admin API `tagsAdd` 補上，再讀回確認；
//! - 最多等 30 分鐘；沒存（捨棄、關分頁、導到別頁）就不補。結果送到狀態列。

use super::admin_api::AdminApi;
use super::cleanup::{wait_tab_done, TabOutcome};
use chromiumoxide::page::Page;
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio::time::timeout;

/// 等使用者按儲存的上限（使用者同意 12-17）
pub(super) const TAG_PATCH_WAIT: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, PartialEq)]
pub(super) enum PatchOutcome {
    Added,
    TimedOut,
    NotSaved(String),
    /// 分頁停在某個商品頁，但不是這次填的新商品（例如從搜尋列開了既有商品；L1 r1 問題 1）
    WrongProduct(String),
    Failed(String),
}

/// 本機與 Shopify 時鐘可能有落差：商品建立時間早於開分頁不超過這麼久，仍算這次建的
pub(super) const CLOCK_SKEW: Duration = Duration::from_secs(2 * 60);

fn handle_mismatch(expected_handle: &str, handle: &str) -> String {
    format!("網址控制代碼是 {}，這次填的是 {}", handle, expected_handle)
}

/// 建立時間要晚於開分頁（容許時鐘誤差）
fn check_created_after(started: chrono::DateTime<chrono::FixedOffset>, created_at: &str) -> Result<(), String> {
    let created = chrono::DateTime::parse_from_rfc3339(created_at)
        .map_err(|_| format!("讀不懂商品建立時間「{}」", created_at))?;
    let earliest = started - chrono::Duration::from_std(CLOCK_SKEW).unwrap_or_default();
    if created < earliest {
        return Err(format!("商品建立於 {}，早於這次開分頁（{}）", created_at, started.to_rfc3339()));
    }
    Ok(())
}

/// P41：handle 對不上、但商品是開分頁之後才建立的，最多再等這麼久讓 handle 跟上
/// （2026-12-21 CL-9301C：儲存時 Shopify 先用標題產生的 handle 建商品，70 秒後才改成這次填的）
pub(super) const HANDLE_SETTLE_WAIT: Duration = Duration::from_secs(3 * 60);
/// 等 handle 跟上時，每隔多久重讀一次
pub(super) const HANDLE_POLL: Duration = Duration::from_secs(10);

/// 讀回商品身分後的判斷
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Identity {
    /// 就是這次填的
    Same,
    /// 開分頁之後才建立，但 handle 還沒變成這次填的：值得再等
    HandleNotYet(String),
    /// 建立時間早於開分頁、或讀不懂：不是這次填的，不等
    Wrong(String),
}

/// 確認儲存的就是這次填的商品才寫入：建立時間晚於開分頁（容許時鐘誤差），而且 handle 等於這次填的。
/// 建立時間先判（早建立的一律不寫、不等），再看 handle
pub(super) fn judge_identity(
    expected_handle: &str,
    started: chrono::DateTime<chrono::FixedOffset>,
    handle: &str,
    created_at: &str,
) -> Identity {
    if let Err(why) = check_created_after(started, created_at) {
        return Identity::Wrong(why);
    }
    if handle == expected_handle {
        Identity::Same
    } else {
        Identity::HandleNotYet(handle_mismatch(expected_handle, handle))
    }
}

/// 反覆讀商品身分，直到確認是這次填的（回傳讀了幾次）；handle 一直沒跟上、早建立、讀取失敗都回對應的結果。
/// `read` 由呼叫端提供（正式是 Admin API，測試用假的），等待間隔與上限也由呼叫端給。
pub(super) async fn settle_identity<F, Fut>(mut read: F, target: &Target, poll: Duration, max: Duration) -> Result<u32, PatchOutcome>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<(String, String)>>,
{
    let deadline = tokio::time::Instant::now() + max;
    let mut reads = 0;
    loop {
        reads += 1;
        let (handle, created_at) =
            read().await.map_err(|e| PatchOutcome::Failed(format!("寫入前確認商品失敗：{:#}", e)))?;
        match judge_identity(&target.handle, target.started, &handle, &created_at) {
            Identity::Same => return Ok(reads),
            Identity::Wrong(why) => return Err(PatchOutcome::WrongProduct(why)),
            Identity::HandleNotYet(why) if tokio::time::Instant::now() + poll > deadline => {
                return Err(PatchOutcome::WrongProduct(format!("{}；等了 {} 秒仍不符", why, max.as_secs())));
            }
            Identity::HandleNotYet(_) => tokio::time::sleep(poll).await,
        }
    }
}

fn norm(tag: &str) -> String {
    tag.trim().to_lowercase()
}

/// 讀回的商品標籤裡還缺哪些（Shopify 標籤比對不分大小寫）
pub(super) fn missing_tags(want: &[String], got: &[String]) -> Vec<String> {
    let got: Vec<String> = got.iter().map(|t| norm(t)).collect();
    want.iter().filter(|t| !got.contains(&norm(t))).cloned().collect()
}

/// 狀態列文字
pub(super) fn message(outcome: &PatchOutcome, tags: &[String]) -> String {
    let list = tags.join("、");
    match outcome {
        PatchOutcome::Added => format!("✅ 已用 Admin API 幫剛儲存的商品補上既有標籤：{}", list),
        PatchOutcome::TimedOut => format!("⚠️ 30 分鐘內沒有偵測到儲存，既有標籤沒有補上，請手動加：{}", list),
        PatchOutcome::NotSaved(why) => format!("商品沒有儲存（{}），既有標籤（{}）不補", why, list),
        PatchOutcome::WrongProduct(why) => {
            format!("⚠️ 分頁上的不是這次填的商品（{}），既有標籤不補，請手動加：{}", why, list)
        }
        PatchOutcome::Failed(e) => format!("⚠️ 補既有標籤失敗（{}），請手動加：{}", e, list),
    }
}

/// 寫入的對象：這次填的 handle 與開分頁的時間
#[derive(Debug, Clone)]
pub(super) struct Target {
    pub handle: String,
    pub started: chrono::DateTime<chrono::FixedOffset>,
}

async fn add_and_verify(gid: &str, tags: &[String], target: &Target) -> PatchOutcome {
    let api = match AdminApi::from_env().await {
        Ok(api) => api,
        Err(e) => return PatchOutcome::Failed(format!("{:#}", e)),
    };
    // P41：handle 晚一步才寫入時多等一下（最多 HANDLE_SETTLE_WAIT），早建立的商品照舊不等、不寫
    if let Err(outcome) = settle_identity(|| api.product_identity(gid), target, HANDLE_POLL, HANDLE_SETTLE_WAIT).await {
        return outcome;
    }
    let run = async {
        api.add_product_tags(gid, tags).await?;
        let got = api.product_tags(gid).await?;
        let missing = missing_tags(tags, &got);
        if missing.is_empty() {
            Ok(())
        } else {
            Err(anyhow::anyhow!("tagsAdd 後讀回仍缺：{}", missing.join("、")))
        }
    };
    match run.await {
        Ok(()) => PatchOutcome::Added,
        Err(e) => PatchOutcome::Failed(format!("{:#}", e)),
    }
}

pub(super) async fn run(page: Page, new_product_url: String, tags: Vec<String>, target: Target, wait: Duration) -> String {
    let outcome = match timeout(wait, wait_tab_done(&page, &new_product_url)).await {
        Err(_) => PatchOutcome::TimedOut,
        Ok(TabOutcome::Saved(gid)) => add_and_verify(&gid, &tags, &target).await,
        Ok(other) => PatchOutcome::NotSaved(other.describe()),
    };
    message(&outcome, &tags)
}

/// 背景盯分頁、存好後補標籤；JoinHandle 完成時回傳狀態列文字
pub(super) fn spawn(page: Page, new_product_url: String, tags: Vec<String>, target: Target) -> JoinHandle<String> {
    tokio::spawn(run(page, new_product_url, tags, target, TAG_PATCH_WAIT))
}

#[cfg(test)]
#[path = "tag_patch_tests.rs"]
mod tests;
