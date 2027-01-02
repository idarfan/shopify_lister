//! web-fill S2b：清理「上傳了但沒被使用」的圖片（規格裁示 7）。
//!
//! - 上傳後把這次的檔案 ID 與自開分頁 ID 記進 `image_cache/pending_upload_cleanup.json`。
//! - 背景盯住自開分頁（只看網址，不看媒體區 DOM；S2b r2 必改 1）：
//!   - 儲存：網址變成 `/products/<id>` → 讀該商品的多媒體，在商品裡的一律保留（不依賴搜尋索引）。
//!   - 回到商品列表 `/products`：舊版新增商品頁按「捨棄」的行為 → 清理。
//!   - 捨棄留在原頁（2027-01-01 實測）：網址不變、標題清空、儲存列移出畫面 → 清理（判斷見 `discard_watch`）。
//!   - 分頁關閉或導到其他頁面：**不當下刪除**，留在清單，下次啟動程式時由 `cleanup_pending_on_startup` 補清
//!     （使用者裁示，S2b r2 質詢 2 折衷：這時無法確認是否剛儲存，等時間過了索引一定更新）。
//!   - 分頁還在新增商品頁（包括凍結的背景分頁）時一律不刪。
//! - 清理：先等 `settle`；不在商品裡、且 `used_in:none`（沒被任何地方使用）的檔案，隔 `recheck` 再查一次
//!   （商品多媒體也重讀），兩次都符合才刪。

use super::admin_api::{AdminApi, FileUse};
use super::discard_watch::{read_signal, DiscardWatch};
use crate::amazon::IMAGE_CACHE_DIR;
use anyhow::{anyhow, Context, Result};
use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::target::{GetTargetInfoParams, TargetId};
use chromiumoxide::page::Page;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::fs;
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

const PENDING_FILE: &str = "pending_upload_cleanup.json";
const LOG_FILE: &str = "upload_cleanup.log";
const TAB_POLL_INTERVAL: Duration = Duration::from_secs(2);
const TAB_EVAL_TIMEOUT: Duration = Duration::from_secs(5);
/// 連續幾次讀不到分頁網址，才去確認分頁是否已關閉
const TAB_CHECK_AFTER_FAILURES: u32 = 3;
/// 分頁已關閉時，chromiumoxide 已移除該分頁的連線，送指令會得到這個錯誤（實測，見 S2b r3 request）
const PAGE_GONE_ERROR: &str = "receiver is gone";

/// 清理的等待時間：離開分頁後先等 `settle`（讓儲存完成），兩次查詢間隔 `recheck`
#[derive(Debug, Clone, Copy)]
pub(super) struct CleanupTiming {
    pub settle: Duration,
    pub recheck: Duration,
}

pub(super) const DEFAULT_TIMING: CleanupTiming = CleanupTiming {
    settle: Duration::from_secs(10),
    recheck: Duration::from_secs(15),
};

/// 待清理的上傳：哪個自開分頁上傳了哪些檔案
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct PendingUpload {
    pub target_id: String,
    pub file_ids: Vec<String>,
    pub uploaded_at: String,
}

/// 一次清理的結果；`deferred` 為 true 表示沒有清理，留到下次啟動
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct CleanupReport {
    pub outcome: String,
    pub deferred: bool,
    pub deleted: Vec<String>,
    pub kept_in_use: Vec<String>,
    pub missing: Vec<String>,
    /// kept_in_use 之中，只靠檔案搜尋（`used_in`）判定使用中、不是這次儲存商品的媒體
    pub in_use_by_index: Vec<String>,
    /// 剛上傳不久、可能是搜尋索引還沒更新：留在待清理清單，下次再確認（S3 r1 送審前實測）
    pub rechecking: Vec<String>,
}

/// 分頁目前的狀態（依網址）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TabState {
    /// 還在新增商品頁（使用者可能還在編輯）
    Editing,
    /// 已儲存：網址為 `/products/<數字>`，帶商品 gid
    Saved(String),
    /// 回到商品列表（新增商品頁按「捨棄」後的實測行為）
    ProductList,
    /// 導到其他頁面（帶 origin＋路徑，記進 log 供查原因）
    Left(String),
}

/// 依網址（origin＋路徑）判斷分頁狀態
pub(super) fn tab_state(href: &str, new_product_url: &str) -> TabState {
    let path = super::redact_url(href).trim_end_matches('/');
    let new_url = new_product_url.trim_end_matches('/');
    if path == new_url {
        return TabState::Editing;
    }
    // 商品列表網址＝新增商品頁去掉「/new」
    let products = new_url.strip_suffix("/new").unwrap_or(new_url);
    if path == products {
        return TabState::ProductList;
    }
    path.strip_prefix(products)
        .and_then(|rest| rest.strip_prefix('/'))
        .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
        .map_or_else(|| TabState::Left(path.to_owned()), |id| TabState::Saved(format!("gid://shopify/Product/{}", id)))
}

/// 盯分頁的結果
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TabOutcome {
    Saved(String),
    ProductList,
    /// 按「捨棄」後留在新增商品頁、表單清空（`discard_watch`）
    DiscardedInPlace,
    Left(String),
    Closed,
}

impl TabOutcome {
    pub(super) fn describe(&self) -> String {
        match self {
            TabOutcome::Saved(gid) => format!("已儲存（{}）", gid),
            TabOutcome::ProductList => "回到商品列表（捨棄）".to_owned(),
            TabOutcome::DiscardedInPlace => "按捨棄後表單清空（捨棄）".to_owned(),
            TabOutcome::Left(path) => format!("分頁導到其他頁面（{}）", path),
            TabOutcome::Closed => "分頁已關閉".to_owned(),
        }
    }

    fn product(&self) -> Option<&str> {
        match self {
            TabOutcome::Saved(gid) => Some(gid),
            _ => None,
        }
    }

    /// 關閉或導到其他頁面：無法確認是否剛儲存，不當下刪除，留到下次啟動（使用者裁示）
    pub(super) fn defers(&self) -> bool {
        matches!(self, TabOutcome::Left(_) | TabOutcome::Closed)
    }
}

pub(super) fn pending_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join(PENDING_FILE)
}

/// 讀寫待清理清單時互斥（同時有多個分頁在清理）
static PENDING_LOCK: Mutex<()> = Mutex::const_new(());

async fn load_pending(path: &Path) -> Result<Vec<PendingUpload>> {
    match fs::read_to_string(path).await {
        Ok(s) => serde_json::from_str(&s).with_context(|| format!("待清理清單格式錯誤：{}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e).with_context(|| format!("讀取待清理清單失敗：{}", path.display())),
    }
}

async fn save_pending(path: &Path, list: &[PendingUpload]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).await.context("建立待清理清單目錄失敗")?;
    }
    let tmp = path.with_extension("part");
    fs::write(&tmp, serde_json::to_vec_pretty(list)?)
        .await
        .with_context(|| format!("寫入待清理清單失敗：{}", tmp.display()))?;
    fs::rename(&tmp, path)
        .await
        .with_context(|| format!("待清理清單改名失敗：{}", path.display()))
}

pub(super) async fn add_pending(path: &Path, entry: PendingUpload) -> Result<()> {
    let _guard = PENDING_LOCK.lock().await;
    let id = entry.target_id.clone();
    let list: Vec<PendingUpload> = load_pending(path)
        .await?
        .into_iter()
        .filter(|p| p.target_id != id)
        .chain(std::iter::once(entry))
        .collect();
    save_pending(path, &list).await
}

/// 這筆只留下 `keep` 裡的檔案（空的就整筆移除）；其他筆不動
pub(super) async fn keep_pending_only(path: &Path, target_id: &str, keep: &[String]) -> Result<()> {
    let _guard = PENDING_LOCK.lock().await;
    let list: Vec<PendingUpload> = load_pending(path)
        .await?
        .into_iter()
        .filter_map(|p| {
            if p.target_id != target_id {
                Some(p)
            } else if keep.is_empty() {
                None
            } else {
                Some(PendingUpload { file_ids: keep.to_vec(), ..p })
            }
        })
        .collect();
    save_pending(path, &list).await
}

async fn append_log(cache_dir: &Path, line: &str) {
    let path = cache_dir.join(LOG_FILE);
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path).await {
        let _ = f.write_all(format!("{} {}\n", stamp, line).as_bytes()).await;
    }
}

fn recheck_note(n: usize) -> String {
    if n == 0 {
        String::new()
    } else {
        format!("（其中 {} 個剛上傳、搜尋索引可能還沒更新，留在待清理清單，下次啟動再確認）", n)
    }
}

fn describe(target_id: &str, result: &Result<CleanupReport>) -> String {
    match result {
        Ok(r) if r.deferred => format!("分頁 {}：{}；先不刪，留在待清理清單，下次啟動程式時補清", target_id, r.outcome),
        Ok(r) => format!(
            "分頁 {}：{}；刪除 {} 個未使用檔案，保留 {} 個使用中，{} 個已不存在{} {:?}",
            target_id,
            r.outcome,
            r.deleted.len(),
            r.kept_in_use.len(),
            r.missing.len(),
            recheck_note(r.rechecking.len()),
            r.deleted
        ),
        Err(e) => format!("分頁 {}：清理失敗，保留在待清理清單（{:#}）", target_id, e),
    }
}

async fn read_href(page: &Page) -> Option<String> {
    timeout(TAB_EVAL_TIMEOUT, page.evaluate_expression("location.href"))
        .await
        .ok()
        .and_then(|r| r.ok())
        .and_then(|r| r.into_value::<String>().ok())
}

/// 分頁是否還開著（S2b r2 質詢 1）：`Target.getTargetInfo` 由瀏覽器程序回答，凍結的背景分頁也查得到。
/// 已關閉 → Some(false)；查得到 → Some(true)；逾時或其他錯誤 → None（當作還開著，不判關閉）
async fn target_still_open(page: &Page) -> Option<bool> {
    let params = GetTargetInfoParams::builder()
        .target_id(page.target_id().clone())
        .build();
    match timeout(TAB_EVAL_TIMEOUT, page.execute(params)).await {
        Ok(Ok(_)) => Some(true),
        Ok(Err(e)) if e.to_string().contains(PAGE_GONE_ERROR) => Some(false),
        _ => None,
    }
}

/// 等到自開分頁儲存、捨棄（回到商品列表或留在原頁清空）、導到其他頁面或關閉
pub(super) async fn wait_tab_done(page: &Page, new_product_url: &str) -> TabOutcome {
    let mut failures = 0;
    let mut watch = DiscardWatch::default();
    loop {
        sleep(TAB_POLL_INTERVAL).await;
        let Some(href) = read_href(page).await else {
            failures += 1;
            if failures >= TAB_CHECK_AFTER_FAILURES {
                if target_still_open(page).await == Some(false) {
                    return TabOutcome::Closed;
                }
                failures = 0; // 分頁還在（例如被凍結）或無法確認：繼續等
            }
            continue;
        };
        failures = 0;
        match tab_state(&href, new_product_url) {
            TabState::Editing => {
                if let Some(signal) = read_signal(page, TAB_EVAL_TIMEOUT).await {
                    watch = watch.observe(signal);
                }
                if watch.discarded() {
                    return TabOutcome::DiscardedInPlace;
                }
            }
            TabState::Saved(gid) => return TabOutcome::Saved(gid),
            TabState::ProductList => return TabOutcome::ProductList,
            TabState::Left(path) => return TabOutcome::Left(path),
        }
    }
}

/// 一張檔案這一輪的判定：在商品多媒體裡 → 使用中；否則看 files 查詢
fn keep_in_use(report: &mut CleanupReport, id: &str, product_media: &[String]) {
    report.kept_in_use.push(id.to_owned());
    if !product_media.iter().any(|m| m == id) {
        report.in_use_by_index.push(id.to_owned());
    }
}

/// 上傳後多久內，「搜尋說使用中」不可信（S3 實測：上傳後約 3 秒查 `used_in:none` 仍查不到，幾分鐘後才正確）
pub(super) const INDEX_LAG_GRACE: Duration = Duration::from_secs(10 * 60);

/// uploaded_at（RFC 3339）距 now 是否還在 grace 內；讀不懂的舊紀錄視為不是剛上傳
pub(super) fn uploaded_recently(uploaded_at: &str, now: chrono::DateTime<chrono::FixedOffset>, grace: Duration) -> bool {
    chrono::DateTime::parse_from_rfc3339(uploaded_at)
        .ok()
        .and_then(|t| (now - t).to_std().ok())
        .is_some_and(|age| age < grace)
}

async fn classify(api: &AdminApi, id: &str, product_media: &[String]) -> Result<FileUse> {
    if product_media.iter().any(|m| m == id) {
        return Ok(FileUse::InUse);
    }
    api.file_use(id).await
}

async fn product_media(api: &AdminApi, product: Option<&str>) -> Result<Vec<String>> {
    match product {
        Some(gid) => api.product_media_ids(gid).await,
        None => Ok(vec![]),
    }
}

/// 逐張判定；未使用的隔 `recheck` 再判定一次（商品多媒體重讀），兩次都未使用才刪
pub(super) async fn cleanup_files(
    api: &AdminApi,
    ids: &[String],
    product: Option<&str>,
    recheck: Duration,
) -> Result<CleanupReport> {
    let mut report = CleanupReport::default();
    let media = product_media(api, product).await?;
    let mut candidates = Vec::new();
    for id in ids {
        match classify(api, id, &media).await? {
            FileUse::Unused => candidates.push(id.clone()),
            FileUse::InUse => keep_in_use(&mut report, id, &media),
            FileUse::Missing => report.missing.push(id.clone()),
        }
    }
    if candidates.is_empty() {
        return Ok(report);
    }
    sleep(recheck).await;
    let media = product_media(api, product).await?;
    let mut confirmed = Vec::new();
    for id in candidates {
        match classify(api, &id, &media).await? {
            FileUse::Unused => confirmed.push(id),
            FileUse::InUse => keep_in_use(&mut report, &id, &media),
            FileUse::Missing => report.missing.push(id),
        }
    }
    let deleted = api.delete_files(&confirmed).await?;
    if deleted.len() != confirmed.len() {
        return Err(anyhow!(
            "fileDelete 只刪除 {}／{} 個檔案：{:?}",
            deleted.len(),
            confirmed.len(),
            deleted
        ));
    }
    report.deleted = deleted;
    Ok(report)
}

async fn cleanup_entry(
    cache_dir: &Path,
    entry: &PendingUpload,
    outcome: &TabOutcome,
    recheck: Duration,
) -> Result<CleanupReport> {
    let api = AdminApi::from_env().await?;
    let report = cleanup_files(&api, &entry.file_ids, outcome.product(), recheck).await?;
    let now = chrono::Local::now().fixed_offset();
    let rechecking = if uploaded_recently(&entry.uploaded_at, now, INDEX_LAG_GRACE) {
        report.in_use_by_index.clone()
    } else {
        Vec::new()
    };
    keep_pending_only(&pending_path(cache_dir), &entry.target_id, &rechecking).await?;
    Ok(CleanupReport { outcome: outcome.describe(), rechecking, ..report })
}

/// 記下待清理的上傳，並在背景盯住自開分頁：儲存或回到商品列表後清理；關閉或導到其他頁面則留到下次啟動
pub(super) async fn register(
    page: Page,
    cache_dir: PathBuf,
    file_ids: Vec<String>,
    new_product_url: String,
    timing: CleanupTiming,
) -> Result<JoinHandle<Result<CleanupReport>>> {
    let entry = PendingUpload {
        target_id: page.target_id().inner().clone(),
        file_ids,
        uploaded_at: chrono::Local::now().to_rfc3339(),
    };
    add_pending(&pending_path(&cache_dir), entry.clone()).await?;
    Ok(tokio::spawn(async move {
        let outcome = wait_tab_done(&page, &new_product_url).await;
        let result = if outcome.defers() {
            Ok(CleanupReport { outcome: outcome.describe(), deferred: true, ..CleanupReport::default() })
        } else {
            sleep(timing.settle).await;
            cleanup_entry(&cache_dir, &entry, &outcome, timing.recheck).await
        };
        append_log(&cache_dir, &describe(&entry.target_id, &result)).await;
        result
    }))
}

/// 自開分頁是否還在：查不到該 target 才算已關閉；其他錯誤（例如 CDP 斷線）回傳 None，不清理
async fn target_alive(browser: &Browser, target_id: &str) -> Option<bool> {
    let params = GetTargetInfoParams::builder().target_id(TargetId::new(target_id)).build();
    match browser.execute(params).await {
        Ok(_) => Some(true),
        Err(e) if format!("{}", e).contains("No target with given id") => Some(false),
        Err(_) => None,
    }
}

/// 待清理清單裡還有幾筆（每筆＝一個自開分頁的上傳；S2b r3 質詢 1：讓使用者看得出是否累積）。
/// 清單讀不到或格式錯誤時回傳錯誤，由呼叫端顯示，不當成 0。
pub async fn pending_cleanup_count() -> Result<usize> {
    pending_count_in(Path::new(IMAGE_CACHE_DIR)).await
}

pub(super) async fn pending_count_in(cache_dir: &Path) -> Result<usize> {
    let _guard = PENDING_LOCK.lock().await;
    Ok(load_pending(&pending_path(cache_dir)).await?.len())
}

/// 程式啟動時處理上次沒清完的上傳：分頁已關閉才清理；分頁還開著就重新盯住它；無法判斷就留到下次
pub async fn cleanup_pending_on_startup(browser: &Browser) -> Result<Vec<String>> {
    cleanup_pending_in(browser, Path::new(IMAGE_CACHE_DIR), &super::new_product_url()?, DEFAULT_TIMING).await
}

pub(super) async fn cleanup_pending_in(
    browser: &Browser,
    cache_dir: &Path,
    new_product_url: &str,
    timing: CleanupTiming,
) -> Result<Vec<String>> {
    let pending = {
        let _guard = PENDING_LOCK.lock().await;
        load_pending(&pending_path(cache_dir)).await?
    };
    let mut lines = Vec::new();
    for entry in pending {
        let line = match target_alive(browser, &entry.target_id).await {
            Some(false) => {
                let result = cleanup_entry(cache_dir, &entry, &TabOutcome::Closed, timing.recheck).await;
                format!("啟動補清：{}", describe(&entry.target_id, &result))
            }
            Some(true) => match browser.get_page(TargetId::new(entry.target_id.clone())).await {
                // 一筆失敗不中斷其他紀錄（S2b r1 質詢 5）：記一行後處理下一筆
                Ok(page) => match register(
                    page,
                    cache_dir.to_owned(),
                    entry.file_ids.clone(),
                    new_product_url.to_owned(),
                    timing,
                )
                .await
                {
                    Ok(_) => format!("分頁 {}：仍開著，重新盯住", entry.target_id),
                    Err(e) => format!("分頁 {}：仍開著但無法重新盯住（{:#}），留到下次", entry.target_id, e),
                },
                Err(e) => format!("分頁 {}：仍開著但無法接手（{}），留到下次", entry.target_id, e),
            },
            None => format!("分頁 {}：無法確認是否關閉，留到下次", entry.target_id),
        };
        append_log(cache_dir, &line).await;
        lines.push(line);
    }
    Ok(lines)
}
