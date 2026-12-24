//! web-fill S2：商品圖片先存進 `image_cache/`，再用 `DOM.setFileInputFiles` 上傳到新增商品頁的媒體欄位。
//! 不點「上傳新檔案」按鈕（會開 Windows 檔案對話框）。
//! 注意：Shopify 選好檔案當下就把圖寫進商店「檔案」庫，不等按儲存（規格裁示 7）。
//! 上傳時順便記下 fileCreate 回傳的檔案 ID，供 S2b 清理未使用的檔案（`cleanup.rs`）。

use super::file_ids::FileIdCapture;
use super::square_pad;
use super::{call_js, eval_json, FieldFillResult, FillProgress, Progress};
use crate::amazon::CachedImage;
use anyhow::{anyhow, Context, Result};
use chromiumoxide::cdp::browser_protocol::dom::SetFileInputFilesParams;
use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;
use chromiumoxide::page::Page;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::{sleep, Instant};

pub(super) const FIELD: &str = "圖片";
/// 讀取媒體區目前圖片（只讀）
pub(super) const MEDIA_JS: &str = include_str!("../js/new_product_media.js");
/// 媒體區的檔案 input（在 s-internal-drop-zone 的 shadow root 裡；見 docs/shopify-new-product-dom.md）
const FILE_INPUT_JS: &str = "(() => { const h = document.querySelector('s-internal-drop-zone'); \
     return h && h.shadowRoot ? h.shadowRoot.querySelector('input[type=\"file\"]') : null; })()";
/// 2026-12-17 版面：媒體區沒有 file input，要開「選取檔案」視窗上傳、照順序勾選後按「完成」
const MODAL_JS: &str = include_str!("../js/new_product_media_modal.js");
/// 「選取檔案」視窗裡的檔案 input（避開側邊面板 _MockDropZoneWrapper 裡的另一個）
const MODAL_INPUT_JS: &str = "(() => { const d = document.querySelector('[aria-label=\"檔案選擇器互動視窗\"]'); \
     return d ? d.querySelector('.Polaris-Modal-Section input[type=\"file\"]') : null; })()";
/// 按「完成」後等媒體區顯示正確順序的上限
const MODAL_MEDIA_WAIT: Duration = Duration::from_secs(30);
/// 媒體區最多畫出幾張縮圖（S3 實測只畫前 7 張），順序只能比對看得到的這幾張
const MEDIA_VISIBLE_MAX: usize = 7;
/// 多久沒有新完成的圖就判定逾時（S3 實測：15 張大圖超過 90 秒仍在正常上傳，改看進度而非總時間）
const UPLOAD_IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// 總時間上限（防止無限等待）
const UPLOAD_MAX_TOTAL: Duration = Duration::from_secs(600);
const MEDIA_POLL_INTERVAL: Duration = Duration::from_secs(1);
/// fileCreate 收齊後，等畫面預覽圖換成正式圖的上限
const PREVIEW_SETTLE_WAIT: Duration = Duration::from_secs(30);
/// 媒體區顯示完成後，再等 fileCreate 回應的上限（通常已收到）
const FILE_ID_WAIT: Duration = Duration::from_secs(10);

/// 轉成 Chrome（Windows 端）讀得到的絕對路徑。
/// 正式版是 Windows exe：直接用絕對路徑（`std::path::absolute` 不加 `\\?\` 前綴）。
#[cfg(windows)]
pub(super) fn chrome_visible_path(path: &Path) -> Result<String> {
    let abs = std::path::absolute(path).with_context(|| format!("無法取得絕對路徑：{}", path.display()))?;
    abs.to_str()
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("路徑含無法轉換的字元：{}", abs.display()))
}

/// WSL 端（開發與實機測試）：用 `wslpath -w` 轉成 `\\wsl.localhost\…`，S2 實驗確認 Chrome 讀得到。
#[cfg(not(windows))]
pub(super) fn chrome_visible_path(path: &Path) -> Result<String> {
    let abs = std::path::absolute(path).with_context(|| format!("無法取得絕對路徑：{}", path.display()))?;
    let out = std::process::Command::new("wslpath")
        .arg("-w")
        .arg(&abs)
        .output()
        .context("執行 wslpath 失敗")?;
    if !out.status.success() {
        return Err(anyhow!("wslpath 轉換失敗：{}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// 媒體區狀態；從 MEDIA_JS 的 { tiles, previews } 轉來，uploaded 已排好畫面順序、不含疊放縮圖（U1）
#[derive(Debug, Deserialize)]
#[serde(from = "super::media_order::RawMedia")]
pub(super) struct MediaState {
    pub uploaded: Vec<String>,
    pub previews: usize,
}

impl From<super::media_order::RawMedia> for MediaState {
    fn from(raw: super::media_order::RawMedia) -> Self {
        MediaState { uploaded: super::media_order::ordered_sources(&raw.tiles), previews: raw.previews }
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum MediaCheck {
    /// 張數與順序都符合
    Done,
    /// 還在上傳中
    Pending,
    /// 張數已到但順序或檔名不符
    Mismatch(String),
}

/// 比對媒體區已上傳的圖與預期檔名（不含副檔名），順序要一致。
/// Shopify CDN 網址為 `…/files/<檔名>[_<尺寸或重名後綴>].<副檔名>?…`。
pub(super) fn check_media(expected_stems: &[String], state: &MediaState) -> MediaCheck {
    if state.uploaded.len() < expected_stems.len() || state.previews > 0 {
        return MediaCheck::Pending;
    }
    if state.uploaded.len() > expected_stems.len() {
        return MediaCheck::Mismatch(format!(
            "媒體區有 {} 張，預期 {} 張",
            state.uploaded.len(),
            expected_stems.len()
        ));
    }
    let wrong: Vec<String> = expected_stems
        .iter()
        .zip(&state.uploaded)
        .enumerate()
        .filter(|(_, (stem, src))| !src.contains(&format!("/files/{}", stem)))
        .map(|(i, (stem, _))| format!("第 {} 張應為 {}", i + 1, stem))
        .collect();
    if wrong.is_empty() {
        MediaCheck::Done
    } else {
        MediaCheck::Mismatch(wrong.join("；"))
    }
}

fn result(ok: bool, detail: String) -> FieldFillResult {
    FieldFillResult {
        field: FIELD.to_owned(),
        ok,
        detail,
    }
}

/// 下載失敗的圖片說明（例如「第 3 張下載失敗：HTTP 404」）
fn download_failures(images: &[CachedImage]) -> Vec<String> {
    images
        .iter()
        .filter_map(|img| {
            img.result
                .as_ref()
                .err()
                .map(|e| format!("第 {} 張下載失敗：{}（{}）", img.index, e, img.url))
        })
        .collect()
}

/// 上傳結果：「圖片」欄，加上這次上傳到商店檔案庫的檔案 ID（供清理用）
pub(super) struct UploadOutcome {
    pub field: FieldFillResult,
    /// 圖片 alt 設定結果（SEO-1：上傳後以 fileUpdate 寫入；沒上傳就 None）
    pub alt_field: Option<FieldFillResult>,
    /// 有送出上傳的張數
    pub attempted: usize,
    /// 取得的檔案 ID（可能少於 attempted，見 id_problem）
    pub file_ids: Vec<String>,
    /// 檔案 ID 沒收齊的原因（沒收齊的檔案無法自動清理）
    pub id_problem: Option<String>,
}

/// 上傳已下載的圖片並等待完成。
/// 有任何一張下載或上傳失敗就判為失敗（其餘照常上傳，裁示 8），不假裝成功。
/// 上傳前把圖複製到暫存目錄改名 `<handle>-01.jpg`（SEO-1 規格第 5 節）；原圖不動。
/// P39：非正方形的圖同時補白邊成正方形（square_pad）；補不了的那張用原圖、記在 notes，不擋上傳。
/// 回傳暫存檔路徑（與輸入同序）；任一張複製失敗就整批回 Err，由呼叫端退回原檔名上傳並註記。
pub(super) fn stage_renamed(files: &[&Path], handle: &str, dir: &Path) -> Result<Staged> {
    std::fs::create_dir_all(dir).with_context(|| format!("建立上傳暫存目錄失敗：{}", dir.display()))?;
    let mut out = Staged::default();
    for (i, src) in files.iter().enumerate() {
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| "jpg".to_owned());
        let dest = dir.join(format!("{}-{:02}.{}", handle, i + 1, ext));
        match square_pad::pad_to_square(src, &dest) {
            Ok(true) => out.padded += 1,
            Ok(false) => {}
            Err(e) => {
                out.notes.push(format!("圖 {} 補白邊失敗，用原圖：{:#}", i + 1, e));
                std::fs::copy(src, &dest)
                    .with_context(|| format!("複製上傳暫存檔失敗（{} → {}）", src.display(), dest.display()))?;
            }
        }
        out.paths.push(dest);
    }
    Ok(out)
}

/// 上傳暫存檔
#[derive(Debug, Default)]
pub(super) struct Staged {
    /// 與輸入同序
    pub paths: Vec<PathBuf>,
    /// 補了白邊的張數
    pub padded: usize,
    /// 補白邊失敗、改用原圖的說明
    pub notes: Vec<String>,
}

impl Staged {
    /// 附在上傳結果後面的說明（前面帶「；」）；沒有要說的回空字串
    pub(super) fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.padded > 0 {
            parts.push(format!("{} 張補白邊成正方形", self.padded));
        }
        parts.extend(self.notes.iter().cloned());
        parts.iter().map(|p| format!("；{}", p)).collect()
    }
}

pub(super) async fn upload_images(
    page: &Page,
    images: &[CachedImage],
    handle: &str,
    alts: &[String],
    progress: Progress<'_>,
) -> UploadOutcome {
    let none = |field| UploadOutcome { field, alt_field: None, attempted: 0, file_ids: vec![], id_problem: None };
    if images.is_empty() {
        return none(result(false, "商品沒有圖片網址，未上傳".to_owned()));
    }
    let files: Vec<&Path> = images
        .iter()
        .filter_map(|img| img.result.as_ref().ok().map(|p| p.as_path()))
        .collect();
    let failures = download_failures(images);
    if files.is_empty() {
        return none(result(false, failures.join("；")));
    }
    // SEO-1：改名上傳（<handle>-01.jpg…）；改名失敗退回原檔名並在結果註記，不擋上傳
    let stage_dir = std::env::temp_dir().join(format!("shopify_lister_upload_{}", std::process::id()));
    let (staged, rename_note) = match stage_renamed(&files, handle, &stage_dir) {
        Ok(s) => {
            let note = s.summary();
            (Some(s.paths), note)
        }
        Err(e) => (None, format!("；圖片改名失敗，用原檔名上傳：{:#}", e)),
    };
    let upload_files: Vec<&Path> = match &staged {
        Some(paths) => paths.iter().map(|p| p.as_path()).collect(),
        None => files.clone(),
    };
    let capture = FileIdCapture::start(page).await;
    let uploaded = set_files_and_wait(page, &upload_files, capture.as_ref().ok(), progress).await;
    if staged.is_some() {
        let _ = std::fs::remove_dir_all(&stage_dir);
    }
    let (file_ids, id_problem) = match capture {
        Ok(c) => {
            let ids = c.finish(files.len(), FILE_ID_WAIT, &file_names(&upload_files)).await;
            let problem = (ids.len() != files.len())
                .then(|| format!("只取得 {}／{} 個上傳檔案 ID", ids.len(), files.len()));
            (ids, problem)
        }
        Err(e) => (vec![], Some(format!("無法監看上傳回應：{:#}", e))),
    };
    let field = match uploaded {
        Ok(detail) if failures.is_empty() => result(true, format!("{}{}", detail, rename_note)),
        Ok(detail) => result(false, format!("{}{}；{}", detail, rename_note, failures.join("；"))),
        Err(e) => {
            let all: Vec<String> = std::iter::once(format!("{:#}", e)).chain(failures).collect();
            result(false, all.join("；"))
        }
    };
    let alt_field = set_alts(&file_ids, alts).await;
    UploadOutcome { field, alt_field, attempted: files.len(), file_ids, id_problem }
}

async fn set_files_and_wait(
    page: &Page,
    files: &[&Path],
    capture: Option<&FileIdCapture>,
    progress: Progress<'_>,
) -> Result<String> {
    let paths = files
        .iter()
        .map(|p| chrome_visible_path(p))
        .collect::<Result<Vec<String>>>()?;
    let stems: Vec<String> = files
        .iter()
        .map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
        .collect();

    // 舊版面：媒體區 drop zone 裡就有 file input；2026-12-17 版面要先開「選取檔案」視窗
    let (object_id, modal) = match element_id(page, FILE_INPUT_JS).await? {
        Some(id) => (id, false),
        None => (open_modal_input(page).await?, true),
    };
    let set_files = SetFileInputFilesParams::builder()
        .files(paths)
        .object_id(object_id)
        .build()
        .map_err(|e| anyhow!(e))?;
    page.execute(set_files)
        .await
        .context("設定上傳檔案失敗（DOM.setFileInputFiles）")?;

    progress(upload_step(0, stems.len()));
    match (capture, modal) {
        (Some(c), false) => {
            let created = wait_file_created(c, stems.len(), progress).await?;
            Ok(format!("{}{}", created, wait_previews_settled(page).await))
        }
        (None, false) => wait_uploaded(page, &stems).await,
        (Some(c), true) => {
            let created = wait_file_created(c, stems.len(), progress).await?;
            let ids = c.ordered(&file_names(files));
            if ids.len() != stems.len() {
                return Err(anyhow!("只取得 {}／{} 個上傳檔案 ID，無法照順序放進商品", ids.len(), stems.len()));
            }
            let picked = run_modal(page, &ModalArgs { action: "pick", ids }).await?;
            Ok(format!("{}；{}；{}", created, picked, wait_modal_media(page, &stems).await?))
        }
        (None, true) => Err(anyhow!(
            "新版「選取檔案」視窗要靠上傳回應排圖片順序，但無法監看上傳回應；圖已上傳到檔案庫，請在視窗裡依序勾選後按完成"
        )),
    }
}

/// 上傳檔名（含副檔名），與 fileCreate 回應的 displayName 比對
fn file_names(files: &[&Path]) -> Vec<String> {
    files
        .iter()
        .map(|p| p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
        .collect()
}

/// 執行回傳 DOM 元素的 JS；元素不存在（null）回 None
async fn element_id(page: &Page, js: &str) -> Result<Option<chromiumoxide::cdp::js_protocol::runtime::RemoteObjectId>> {
    let res = page
        .execute(EvaluateParams::builder().expression(js).return_by_value(false).build().map_err(|e| anyhow!(e))?)
        .await
        .context("取得媒體檔案欄位失敗")?;
    Ok(res.result.result.object_id.clone())
}

#[derive(Debug, Serialize)]
struct ModalArgs {
    action: &'static str,
    ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ModalResult {
    ok: bool,
    detail: String,
}

async fn run_modal(page: &Page, args: &ModalArgs) -> Result<String> {
    let r: ModalResult = eval_json(page, &call_js(MODAL_JS, args)?).await?;
    if r.ok {
        Ok(r.detail)
    } else {
        Err(anyhow!("「選取檔案」視窗：{}", r.detail))
    }
}

async fn open_modal_input(page: &Page) -> Result<chromiumoxide::cdp::js_protocol::runtime::RemoteObjectId> {
    run_modal(page, &ModalArgs { action: "open", ids: vec![] }).await?;
    element_id(page, MODAL_INPUT_JS)
        .await?
        .ok_or_else(|| anyhow!("找不到媒體檔案欄位（舊版 drop zone 與新版「選取檔案」視窗都沒有 input[type=file]）"))
}

/// 媒體區看得到的縮圖（最多 MEDIA_VISIBLE_MAX 張）是否照順序；張數不足或還有預覽圖就是還沒好
pub(super) fn check_visible_order(expected_stems: &[String], state: &MediaState) -> MediaCheck {
    let need = expected_stems.len().min(MEDIA_VISIBLE_MAX);
    if state.uploaded.len() < need || state.previews > 0 {
        return MediaCheck::Pending;
    }
    check_media(&expected_stems[..state.uploaded.len().min(expected_stems.len())], &MediaState {
        uploaded: state.uploaded.iter().take(expected_stems.len()).cloned().collect(),
        previews: 0,
    })
}

/// 按「完成」後，確認媒體區的圖照商品順序（看得到的前幾張）
async fn wait_modal_media(page: &Page, stems: &[String]) -> Result<String> {
    let media_js = call_js(MEDIA_JS, &())?;
    let started = Instant::now();
    let mut last = MediaCheck::Pending;
    while started.elapsed() < MODAL_MEDIA_WAIT {
        if let Ok(state) = eval_json::<MediaState>(page, &media_js).await {
            last = check_visible_order(stems, &state);
            if last == MediaCheck::Done {
                return Ok(format!("媒體區順序與商品一致（核對前 {} 張）", state.uploaded.len().min(stems.len())));
            }
        }
        sleep(MEDIA_POLL_INTERVAL).await;
    }
    Err(anyhow!("按完成後媒體區順序不符或沒有出現圖片（{:?}），儲存前請確認", last))
}

fn upload_step(done: usize, total: usize) -> FillProgress {
    FillProgress { step: "上傳圖片到 Shopify".to_owned(), done, total }
}

/// fileCreate 收齊後，畫面上可見的本機預覽圖（data:／blob:）可能還沒換成 CDN 網址：再等一下讓畫面跟上。
/// 只看可見的縮圖（媒體區只畫前 7 張），逾時不算失敗、只在說明註記
async fn wait_previews_settled(page: &Page) -> String {
    let Ok(media_js) = call_js(MEDIA_JS, &()) else { return String::new() };
    let started = Instant::now();
    while started.elapsed() < PREVIEW_SETTLE_WAIT {
        if let Ok(state) = eval_json::<MediaState>(page, &media_js).await {
            if state.previews == 0 {
                return String::new();
            }
        }
        sleep(MEDIA_POLL_INTERVAL).await;
    }
    format!("；媒體區仍有預覽圖未換成正式圖（等了 {} 秒），儲存前請確認", PREVIEW_SETTLE_WAIT.as_secs())
}

/// 以 Shopify 的 fileCreate 回應計數判斷上傳完成（S3 實測：媒體區只畫出前 7 張縮圖，數畫面會永遠停在 7）
async fn wait_file_created(capture: &FileIdCapture, total: usize, progress: Progress<'_>) -> Result<String> {
    let started = Instant::now();
    let mut last_progress = Instant::now();
    let mut done = 0;
    while last_progress.elapsed() < UPLOAD_IDLE_TIMEOUT && started.elapsed() < UPLOAD_MAX_TOTAL {
        let now = capture.count();
        if now != done {
            done = now;
            last_progress = Instant::now();
            progress(upload_step(done.min(total), total));
        }
        if done >= total {
            return Ok(format!(
                "已上傳 {} 張（Shopify 已回應建立檔案，{:.0} 秒）",
                total,
                started.elapsed().as_secs_f64()
            ));
        }
        sleep(MEDIA_POLL_INTERVAL).await;
    }
    Err(anyhow!(
        "圖片上傳逾時（{} 秒沒有新完成的圖，共等 {:.0} 秒，Shopify 已建立 {}／{} 張）",
        UPLOAD_IDLE_TIMEOUT.as_secs(),
        started.elapsed().as_secs_f64(),
        done,
        total
    ))
}

async fn wait_uploaded(page: &Page, stems: &[String]) -> Result<String> {
    let media_js = call_js(MEDIA_JS, &())?;
    let started = Instant::now();
    let mut last: Option<MediaState> = None;
    let mut last_progress = Instant::now();
    while last_progress.elapsed() < UPLOAD_IDLE_TIMEOUT && started.elapsed() < UPLOAD_MAX_TOTAL {
        sleep(MEDIA_POLL_INTERVAL).await;
        let Ok(state) = eval_json::<MediaState>(page, &media_js).await else { continue };
        if made_progress(last.as_ref(), &state) {
            last_progress = Instant::now();
        }
        match check_media(stems, &state) {
            MediaCheck::Done => {
                return Ok(format!(
                    "已上傳 {} 張，順序與商品一致（{:.0} 秒）",
                    stems.len(),
                    started.elapsed().as_secs_f64()
                ))
            }
            MediaCheck::Mismatch(why) => return Err(anyhow!("上傳結果不符：{}", why)),
            MediaCheck::Pending => last = Some(state),
        }
    }
    let seen = last.map_or("無法讀取媒體區".to_owned(), |s| {
        format!("已完成 {} 張、上傳中 {} 張", s.uploaded.len(), s.previews)
    });
    Err(anyhow!(
        "圖片上傳逾時（{} 秒沒有新完成的圖，共等 {:.0} 秒，預期 {} 張，{}）",
        UPLOAD_IDLE_TIMEOUT.as_secs(),
        started.elapsed().as_secs_f64(),
        stems.len(),
        seen
    ))
}

/// 已完成張數增加，或媒體區第一次讀到，都算有進度
pub(super) fn made_progress(prev: Option<&MediaState>, now: &MediaState) -> bool {
    prev.is_none_or(|p| now.uploaded.len() > p.uploaded.len())
}

/// 上傳後以 Admin API fileUpdate 設定每張圖的 alt（SEO-1）。
/// 檔案 ID 與 alt 依上傳順序對應；ID 沒收齊或憑證未設定就照實回報失敗，不假裝成功。
async fn set_alts(file_ids: &[String], alts: &[String]) -> Option<FieldFillResult> {
    if alts.is_empty() {
        return None;
    }
    let field = |ok, detail| FieldFillResult { field: "圖片 alt".to_owned(), ok, detail };
    if file_ids.len() != alts.len() {
        return Some(field(
            false,
            format!("只取得 {}／{} 個上傳檔案 ID，alt 未設定", file_ids.len(), alts.len()),
        ));
    }
    let api = match super::admin_api::AdminApi::from_env().await {
        Ok(api) => api,
        Err(e) => return Some(field(false, format!("alt 未設定：{:#}", e))),
    };
    let items: Vec<(String, String)> = file_ids.iter().cloned().zip(alts.iter().cloned()).collect();
    let results = api.set_file_alts(&items).await;
    let failed: Vec<String> = results
        .iter()
        .enumerate()
        .filter_map(|(i, (_, r))| r.as_ref().err().map(|e| format!("第 {} 張：{}", i + 1, e)))
        .collect();
    if failed.is_empty() {
        Some(field(true, format!("已設定 {} 張圖片 alt", alts.len())))
    } else {
        Some(field(false, failed.join("；")))
    }
}
