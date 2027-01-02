//! 既有標籤補上（使用者裁示 2026-12-17）：新版新增商品頁的標籤欄，店裡已有的標籤用程式選
//! 只會打勾、不會加進欄位（實測；Sidekick 也說沒有官方支援的寫法）。改成：
//! - 頁面上只加新標籤，既有標籤先記下來；
//! - 背景盯住自開分頁，使用者按儲存（網址變 `/products/<id>`）後，用 Admin API `tagsAdd` 補上，再讀回確認；
//! - 最多等 30 分鐘；沒存（捨棄、關分頁、導到別頁）就不補。結果送到狀態列。
//!
//! P2（使用者 2026-12-24）：同一個背景工作也記下商品 ID（每次建立都盯），並用 Admin API 寫入使用者確認的類別、讀回確認 ID 相同。

use super::admin_api::AdminApi;
use crate::category::Category;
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

/// 儲存後要做的事（P2 起每次「建立」都會盯：至少要記下商品 ID）
#[derive(Debug, Clone)]
pub(super) struct Job {
    /// 頁面加不進去的既有標籤（空的就不補）
    pub tags: Vec<String>,
    /// 使用者確認的類別（沒選就不寫）
    pub category: Option<Category>,
    /// 本機 `listed_products.id`，存商品 ID 用
    pub listed_id: String,
    /// 頁面上的狀態沒改成草稿（P2 r1 質詢 2）：存好後用 Admin API 改回草稿
    pub ensure_draft: bool,
}

/// 沒儲存時商品 ID 那一行（P2 r1 問題 2：不可讓狀態列變成空白）
pub(super) fn product_id_not_saved(outcome: &PatchOutcome) -> String {
    match outcome {
        PatchOutcome::TimedOut => "30 分鐘內沒有偵測到儲存，商品 ID 沒記下".to_owned(),
        PatchOutcome::NotSaved(why) => format!("商品沒有儲存（{}），商品 ID 沒記下", why),
        PatchOutcome::WrongProduct(why) => format!("分頁上的不是這次填的商品（{}），商品 ID 沒記下", why),
        PatchOutcome::Failed(e) => format!("⚠️ 存好後的處理失敗（{}），商品 ID 沒記下", e),
        PatchOutcome::Added => String::new(),
    }
}

/// 改回草稿的結果文字
pub(super) fn draft_message(result: &Result<(), String>) -> String {
    match result {
        Ok(()) => "⚠️ 頁面上的狀態沒改成草稿，存好後已用 Admin API 改回草稿（讀回 DRAFT）".to_owned(),
        Err(e) => format!("⛔ 頁面上的狀態沒改成草稿，用 Admin API 改回草稿也失敗（{}）：商品可能是啟用狀態，請馬上到後台改成草稿", e),
    }
}

/// 儲存後要不要確認草稿：頁面狀態沒改成草稿（P2）優先；廠商核對沒通過（P4 決定 3）也要確認
#[derive(Debug, PartialEq)]
pub(super) enum DraftStep {
    PageNotDraft,
    KeepDraft,
    None,
}

pub(super) fn draft_step(page_not_draft: bool, vendor_may_go_live: bool) -> DraftStep {
    if page_not_draft {
        DraftStep::PageNotDraft
    } else if !vendor_may_go_live {
        DraftStep::KeepDraft
    } else {
        DraftStep::None
    }
}

/// 廠商核對沒通過時確認草稿的結果文字
pub(super) fn kept_draft_message(result: &Result<(), String>) -> String {
    match result {
        Ok(()) => "已確認商品是草稿（讀回 DRAFT）".to_owned(),
        Err(e) => format!("⛔ 廠商核對沒通過，但確認草稿失敗（{}）：請馬上到後台確認商品是草稿", e),
    }
}

/// 寫入前 Shopify 上的類別（P2 r1 問題 1：證明類別是被 API 改過去的）
pub(super) fn before_text(before: Option<&str>) -> String {
    match before {
        Some(id) => format!("寫入前商店上是 {}", crate::category::short_id(id).unwrap_or(id)),
        None => "寫入前商店上沒有類別".to_owned(),
    }
}

/// 類別的狀態列文字（沿用標籤的結果種類；Added＝寫入且讀回 ID 相同）。
/// `before`：寫入前讀到的類別（外層 None＝沒讀到，例如沒儲存）
pub(super) fn category_message(outcome: &PatchOutcome, cat: &Category, before: Option<Option<&str>>) -> String {
    let name = &cat.full_name;
    let was = before.map(|b| format!("；{}", before_text(b))).unwrap_or_default();
    match outcome {
        PatchOutcome::Added => format!("✅ 已用 Admin API 寫入類別：{}（{}，讀回 ID 相同{}）", name, cat.short_id(), was),
        PatchOutcome::TimedOut => format!("⚠️ 30 分鐘內沒有偵測到儲存，類別沒有寫入，請到後台手動選：{}", name),
        PatchOutcome::NotSaved(why) => format!("商品沒有儲存（{}），類別（{}）不寫", why, name),
        PatchOutcome::WrongProduct(why) => format!("⚠️ 分頁上的不是這次填的商品（{}），類別不寫，請手動選：{}", why, name),
        PatchOutcome::Failed(e) => format!("⚠️ 寫入類別失敗（{}{}），請到後台手動選：{}", e, was, name),
    }
}

/// 讀回的類別 ID 要等於要寫的（規格 P2：payload 的類別 ID 等於 DB 儲存值、讀回確認）
pub(super) fn check_category_read_back(want: &str, written: &str, read_back: Option<&str>) -> Result<(), String> {
    if written != want {
        return Err(format!("Shopify 回的類別是 {}，要寫的是 {}", written, want));
    }
    match read_back {
        Some(got) if got == want => Ok(()),
        Some(got) => Err(format!("讀回的類別是 {}，要寫的是 {}", got, want)),
        None => Err("讀回時商品沒有類別".to_owned()),
    }
}

async fn add_tags(api: &AdminApi, gid: &str, tags: &[String]) -> PatchOutcome {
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

/// 寫類別：先讀寫入前的類別，寫入，再讀回比對。回傳結果與寫入前的類別（外層 None＝寫入前就讀失敗）
async fn set_category(api: &AdminApi, gid: &str, cat: &Category) -> (PatchOutcome, Option<Option<String>>) {
    let before = match api.product_category(gid).await {
        Ok(v) => v,
        Err(e) => return (PatchOutcome::Failed(format!("寫入前讀類別失敗：{:#}", e)), None),
    };
    let written = match api.set_product_category(gid, &cat.id).await {
        Ok(id) => id,
        Err(e) => return (PatchOutcome::Failed(format!("{:#}", e)), Some(before)),
    };
    let read_back = match api.product_category(gid).await {
        Ok(v) => v,
        Err(e) => return (PatchOutcome::Failed(format!("寫入後讀回失敗：{:#}", e)), Some(before)),
    };
    let outcome = match check_category_read_back(&cat.id, &written, read_back.as_deref()) {
        Ok(()) => PatchOutcome::Added,
        Err(why) => PatchOutcome::Failed(why),
    };
    (outcome, Some(before))
}

/// 頁面狀態沒改成草稿時：讀狀態，不是草稿就改回草稿並讀回確認
async fn ensure_draft(api: &AdminApi, gid: &str) -> Result<(), String> {
    let now = api.product_status(gid).await.map_err(|e| format!("讀狀態失敗：{:#}", e))?;
    if now != "DRAFT" {
        api.set_product_draft(gid).await.map_err(|e| format!("{:#}", e))?;
    }
    match api.product_status(gid).await {
        Ok(s) if s == "DRAFT" => Ok(()),
        Ok(s) => Err(format!("讀回狀態是 {}", s)),
        Err(e) => Err(format!("讀回狀態失敗：{:#}", e)),
    }
}

/// 把商品 ID 存進本機；回傳有沒有存下與狀態列文字
fn remember_product_id(listed_id: &str, gid: &str) -> (bool, String) {
    let saved = crate::db::open_db(std::path::Path::new(crate::db::DB_PATH))
        .and_then(|conn| crate::db::category_store::save_product_id(&conn, listed_id, gid));
    match saved {
        Ok(true) => (true, format!("已記下 Shopify 商品 ID（{}）", gid)),
        Ok(false) => (false, format!("⚠️ 本機找不到這件商品的紀錄，商品 ID（{}）沒有存下", gid)),
        Err(e) => (false, format!("⚠️ 商品 ID（{}）沒存進本機：{:#}", gid, e)),
    }
}

/// 儲存後各步驟有沒有做成（P4 審查 r1 裁示 1：全部做成才可上架；標籤不算）
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SavedSteps {
    pub id_saved: bool,
    pub vendor_ok: bool,
    /// 類別寫入並讀回相同；沒有要寫的類別算沒做成（P4 起建立前一定要選類別）
    pub category_ok: bool,
    /// 需要確認草稿時確認成功；不需要時為 true
    pub draft_ok: bool,
}

pub(crate) const MSG_MAY_GO_LIVE: &str = "✅ 儲存後全部通過，可上架（目前是草稿，確認後到後台改成上架中）";
pub(crate) const MSG_NOT_READY: &str = "⚠️ 儲存後還有項目沒做成（見上面），商品維持草稿，先不要改成上架中";

/// 狀態列最後一行：全部做成才說「可上架」
pub(super) fn go_live_line(s: SavedSteps) -> &'static str {
    if s.id_saved && s.vendor_ok && s.category_ok && s.draft_ok {
        MSG_MAY_GO_LIVE
    } else {
        MSG_NOT_READY
    }
}

/// 沒做成（沒儲存、逾時、不是這件、失敗）時的狀態列各行：商品 ID 一定有一行，標籤、類別有才列
pub(super) fn part_messages(outcome: &PatchOutcome, job: &Job) -> Vec<String> {
    let mut out = vec![product_id_not_saved(outcome)];
    if job.ensure_draft {
        out.push("⛔ 頁面上的狀態沒改成草稿；若已儲存，請到後台確認商品是草稿".to_owned());
    }
    if !job.tags.is_empty() {
        out.push(message(outcome, &job.tags));
    }
    if let Some(cat) = &job.category {
        out.push(category_message(outcome, cat, None));
    }
    out
}

async fn after_saved(gid: &str, job: &Job, target: &Target) -> Vec<String> {
    let api = match AdminApi::from_env().await {
        Ok(api) => api,
        Err(e) => return part_messages(&PatchOutcome::Failed(format!("{:#}", e)), job),
    };
    // P41：handle 晚一步才寫入時多等一下（最多 HANDLE_SETTLE_WAIT），早建立的商品照舊不等、不寫
    if let Err(outcome) = settle_identity(|| api.product_identity(gid), target, HANDLE_POLL, HANDLE_SETTLE_WAIT).await {
        return part_messages(&outcome, job);
    }
    let (id_saved, id_line) = remember_product_id(&job.listed_id, gid);
    let mut out = vec![id_line];
    // P4 決定 3：讀回商店裡的廠商再核對一次（使用者可能在網頁上改過）；沒通過或沒核對到一律維持草稿
    let vendor = super::vendor_after_save::store_vendor_verdict(&api, gid).await;
    out.push(vendor.message().to_owned());
    let draft = match draft_step(job.ensure_draft, vendor.may_go_live()) {
        DraftStep::PageNotDraft => Some((ensure_draft(&api, gid).await, true)),
        DraftStep::KeepDraft => Some((ensure_draft(&api, gid).await, false)),
        DraftStep::None => None,
    };
    if let Some((result, page_not_draft)) = &draft {
        out.push(if *page_not_draft { draft_message(result) } else { kept_draft_message(result) });
    }
    if !job.tags.is_empty() {
        // 標籤補寫失敗只列出，不影響「可上架」（使用者 12-25 裁示）
        out.push(message(&add_tags(&api, gid, &job.tags).await, &job.tags));
    }
    let category_ok = match &job.category {
        Some(cat) => {
            let (outcome, before) = set_category(&api, gid, cat).await;
            out.push(category_message(&outcome, cat, before.as_ref().map(|b| b.as_deref())));
            outcome == PatchOutcome::Added
        }
        None => false,
    };
    let draft_ok = draft.as_ref().is_none_or(|(r, _)| r.is_ok());
    out.push(go_live_line(SavedSteps { id_saved, vendor_ok: vendor.may_go_live(), category_ok, draft_ok }).to_owned());
    out
}

/// 背景工作的結果：狀態列文字，以及使用者是不是按了「捨棄」（P7l：要刪這次寫的本機已上架紀錄）
#[derive(Debug, Clone, PartialEq)]
pub struct Later {
    pub status: String,
    pub discarded: bool,
}

/// 按「捨棄」才算：回到商品列表，或留在新增商品頁、表單清空（2027-01-01 實測）。關分頁、導到別頁無法確定沒存，不算（使用者裁示）
pub(super) fn discarded(outcome: &TabOutcome) -> bool {
    matches!(outcome, TabOutcome::ProductList | TabOutcome::DiscardedInPlace)
}

/// 回到商品列表後先等這麼久再查商店（剛按的儲存要先完成）
const DISCARD_SETTLE: Duration = Duration::from_secs(5);

/// P7l r1 質詢：網址 2 秒才讀一次，按儲存後很快點回商品列表也會看成「回到商品列表」。
/// 刪本機紀錄前先用網址代碼查商店：沒有才算捨棄；有就當成已儲存；查不到不能當成沒有
#[derive(Debug, Clone, PartialEq)]
pub(super) enum DiscardCheck {
    NotInStore,
    Saved(String),
    Unsure(String),
}

pub(super) fn discard_check(lookup: Result<Option<super::admin_api::StoreProduct>, String>) -> DiscardCheck {
    match lookup {
        Ok(None) => DiscardCheck::NotInStore,
        Ok(Some(p)) => DiscardCheck::Saved(p.gid),
        Err(e) => DiscardCheck::Unsure(e),
    }
}

pub(super) fn unsure_line(why: &str) -> String {
    format!("⚠️ 查不到商店確認有沒有儲存（{}），本機已上架紀錄先保留；確定沒存可到「已上架商品」手動刪除", why)
}

async fn check_store(target: &Target) -> DiscardCheck {
    tokio::time::sleep(DISCARD_SETTLE).await;
    let lookup = match AdminApi::from_env().await {
        Ok(api) => api.product_by_handle(&target.handle).await.map_err(|e| format!("{:#}", e)),
        Err(e) => Err(format!("{:#}", e)),
    };
    discard_check(lookup)
}

pub(super) async fn run(page: Page, new_product_url: String, job: Job, target: Target, wait: Duration) -> Later {
    let (lines, discarded) = match timeout(wait, wait_tab_done(&page, &new_product_url)).await {
        Err(_) => (part_messages(&PatchOutcome::TimedOut, &job), false),
        Ok(TabOutcome::Saved(gid)) => (after_saved(&gid, &job, &target).await, false),
        Ok(other) if discarded(&other) => {
            let not_saved = || part_messages(&PatchOutcome::NotSaved(other.describe()), &job);
            match check_store(&target).await {
                DiscardCheck::NotInStore => (not_saved(), true),
                // 其實已儲存：照存好後的流程記商品 ID（after_saved 會再核對是不是這次填的商品）
                DiscardCheck::Saved(gid) => (after_saved(&gid, &job, &target).await, false),
                DiscardCheck::Unsure(why) => ([not_saved(), vec![unsure_line(&why)]].concat(), false),
            }
        }
        Ok(other) => (part_messages(&PatchOutcome::NotSaved(other.describe()), &job), false),
    };
    Later { status: lines.join("；"), discarded }
}

/// 背景盯分頁、存好後記商品 ID、補標籤、寫類別；JoinHandle 完成時回傳狀態列文字與是否捨棄
pub(super) fn spawn(page: Page, new_product_url: String, job: Job, target: Target) -> JoinHandle<Later> {
    tokio::spawn(run(page, new_product_url, job, target, TAG_PATCH_WAIT))
}

#[cfg(test)]
#[path = "tag_patch_tests.rs"]
mod tests;
