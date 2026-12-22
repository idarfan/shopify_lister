//! Threads 自動填入：經 9222 CDP 開「自己的」Threads 分頁，逐則填入串文，第一則附上翻譯好的圖，填完就停。
//! 安全規則（與 X 版相同，另加串文專用）:
//! - 程式絕不點「發佈」鍵；本檔沒有任何發佈鍵的選擇器，也沒有任何按鍵事件（換行用 insertText 的 "\n"）。
//! - 只點兩種按鈕：「新串文」（開對話框）、「新增到串文」（加一則，不是發佈）；兩個都用文字比對找，
//!   絕不用「對話框裡第一個按鈕」這種會點錯的找法。
//! - 只操作 `browser.new_page` 開的分頁（記下 target id），其他分頁不讀、不切換、不關閉。
//! - 未登入（網址停在登入頁）就停下回報，不嘗試登入；找不到入口／發文框是另一種錯誤，
//!   訊息分開寫，不誤報未登入（2026-12-11 實機回報：入口是只有「＋」圖示、名稱在
//!   aria-label 的圖示按鈕，只找可見文字會點不到）。
//! - 每則填完都讀回比對，不符就停下回報；附圖找不到欄位或縮圖數不對也停下回報，不假裝成功。
//! - 填完分頁保持開著，讓使用者檢查後自己按發佈。

use super::threads_selectors::{
    ADD_TO_THREAD_TEXT, ATTACHMENT_IMAGES, COMPOSE_ENTRY_TEXT, COMPOSE_URL, COMPOSE_WAIT_SECS,
    EDITOR_SELECTORS, FILE_INPUT, LOGIN_PATHS,
};
use anyhow::{anyhow, bail, Context, Result};
use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::dom::SetFileInputFilesParams;
use chromiumoxide::cdp::browser_protocol::input::InsertTextParams;
use chromiumoxide::cdp::browser_protocol::target::CreateTargetParams;
use chromiumoxide::page::Page;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::{sleep, timeout, Instant};

pub const MSG_NOT_LOGGED_IN: &str = "Chrome 尚未登入 Threads：請先在 9222 的 Chrome 登入 Threads 再按一次（程式不會嘗試登入）";
/// 已開分頁但找不到入口／發文框（不等於未登入，不要誤報）
pub const MSG_ENTRY_NOT_FOUND: &str = "找不到「新串文」入口或發文框打不開（Threads 可能改版）；分頁保留給你檢查。若分頁顯示未登入，請登入後再按一次";
const NEW_TAB_TIMEOUT: Duration = Duration::from_secs(15);
const EVAL_TIMEOUT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(500);
/// 「新增到串文」後等下一則發文框出現的上限
const ADD_WAIT_SECS: u64 = 10;
/// 附圖上傳完成（縮圖出現）的等待上限
const ATTACH_TIMEOUT: Duration = Duration::from_secs(90);
/// DOM.setFileInputFiles 的回應等待上限
const SET_FILES_TIMEOUT: Duration = Duration::from_secs(30);
/// 每輸入這麼多字回報一次進度
const PROGRESS_EVERY: usize = 200;

/// 填入結果（寫進狀態列）
#[derive(Debug, Clone, PartialEq)]
pub struct ThreadsFillReport {
    pub target_id: String,
    pub posts: usize,
    pub chars: usize,
    pub images: usize,
}

/// 登入判斷：網址路徑是登入頁
pub fn is_login_url(url: &str) -> bool {
    let path = url.split("://").nth(1).and_then(|r| r.find('/').map(|i| &r[i..])).unwrap_or("");
    LOGIN_PATHS.iter().any(|p| path.starts_with(p))
}

/// 讀回的文字是否與要填的相同（contenteditable 的 innerText 會把 \r\n 正規化成 \n；結尾換行不計）
pub fn same_text(expected: &str, actual: &str) -> bool {
    let norm = |s: &str| s.replace("\r\n", "\n").trim_end_matches('\n').to_owned();
    norm(expected) == norm(actual)
}

/// 任一則超過 500 字就擋下填入（切分器已保證每則在限內；手改預覽後可能超標）
pub fn over_limit(chunks: &[String]) -> Option<usize> {
    chunks.iter().position(|c| super::threads::threads_len(c) > super::threads::THREADS_LIMIT)
}

/// 任一則超過 5 個不同連結就擋下填入（P49；Threads 2025-12-22 起拒絕超過 5 個連結的貼文）
pub fn links_over(chunks: &[String]) -> Option<usize> {
    chunks.iter().position(|c| super::threads::link_count(c) > super::threads::THREADS_MAX_LINKS)
}

/// 開分頁、逐則填字、第一則附圖；`progress` 回報狀態列文字
pub async fn fill_threads_post(
    browser: &Browser,
    chunks: &[String],
    images: &[PathBuf],
    progress: &(dyn Fn(String) + Sync),
) -> Result<ThreadsFillReport> {
    if chunks.is_empty() {
        bail!("沒有可填的串文內容");
    }
    if let Some(i) = over_limit(chunks) {
        bail!("第 {} 則超過 500 字，請縮短後再填入", i + 1);
    }
    if let Some(i) = links_over(chunks) {
        bail!("第 {} 則超過 5 個連結，請刪減後再填入", i + 1);
    }
    let page = timeout(NEW_TAB_TIMEOUT, browser.new_page(CreateTargetParams::new(COMPOSE_URL)))
        .await
        .context("開啟 Threads 分頁逾時")?
        .context("開啟 Threads 分頁失敗")?;
    let target_id = page.target_id().inner().clone();
    progress(format!("⏳ 已開 Threads 分頁（{}），確認登入中...", short_id(&target_id)));
    let editor_sel = wait_compose_ready(&page).await?;
    let total_chars: usize = chunks.iter().map(|c| c.chars().count()).sum();
    let mut attached = 0usize;
    for (i, chunk) in chunks.iter().enumerate() {
        type_chunk(&page, editor_sel, i, chunk, progress).await?;
        if i == 0 {
            attached = attach_images(&page, images, progress).await?;
        }
        if i + 1 < chunks.len() {
            progress(format!("⏳ 正在加第 {} 則串文...", i + 2));
            add_to_thread(&page).await?;
            wait_editor_count(&page, editor_sel, i + 2).await?;
        }
    }
    Ok(ThreadsFillReport { target_id, posts: chunks.len(), chars: total_chars, images: attached })
}

fn short_id(id: &str) -> &str {
    &id[..id.len().min(8)]
}

fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

pub(super) async fn eval<T: serde::de::DeserializeOwned>(page: &Page, expr: &str) -> Result<T> {
    timeout(EVAL_TIMEOUT, page.evaluate_expression(expr))
        .await
        .context("Threads 分頁執行逾時")?
        .context("Threads 分頁執行失敗")?
        .into_value()
        .context("Threads 分頁回傳值無法解析")
}

/// 對話框內的發文框（挑「裡面有發文框」的那個對話框，避免被頁面上其他 dialog 擋住；
/// 沒有對話框時退回整個文件）
fn scoped(sel: &str) -> String {
    format!(
        "(() => {{ const ds = [...document.querySelectorAll('[role=\"dialog\"]')]; \
         const root = ds.find(d => d.querySelector('div[contenteditable=\"true\"], textarea, [role=\"textbox\"]')) || ds[0] || document; \
         return root.querySelectorAll({}); }})()",
        js_str(sel)
    )
}

fn count_js(sel: &str) -> String {
    format!("{}.length", scoped(sel))
}

fn read_js(sel: &str, idx: usize) -> String {
    format!(
        "(() => {{ const els = {}; const el = els[{}]; if (!el) return ''; return el.tagName === 'TEXTAREA' ? el.value : el.innerText; }})()",
        scoped(sel),
        idx
    )
}

/// 點名稱是 `text` 且未停用的按鈕；回傳是否點到。
/// 「新串文」入口是只有「＋」圖示的圖示按鈕，名稱只在 aria-label、沒有可見文字，
/// 所以候選含 [role="button"] 與 a，比對 aria-label 與可見文字，完全相等優先。
/// 只會被拿來找「新串文」與「新增到串文」，兩者都不會誤中「發佈」。
fn click_button_js(text: &str) -> String {
    format!(
        "(() => {{ const want = {}; \
         const els = [...document.querySelectorAll('button, [role=\"button\"], a')]; \
         const label = x => (x.getAttribute('aria-label') || '').trim(); \
         const shown = x => x.textContent.trim(); \
         const usable = x => !x.disabled && x.getAttribute('aria-disabled') !== 'true'; \
         const b = els.find(x => usable(x) && (label(x) === want || shown(x) === want)) \
         || els.find(x => usable(x) && (label(x).includes(want) || shown(x).includes(want))); \
         if (!b) return false; b.click(); return true; }})()",
        js_str(text)
    )
}

/// 開對話框、等發文框出現；回傳命中的發文框 selector。
/// 網址停在登入頁超過 3 秒才判定未登入（避開登入狀態還原時的短暫跳轉）；
/// 逾時還找不到發文框是「入口找不到」，不誤報未登入。
async fn wait_compose_ready(page: &Page) -> Result<&'static str> {
    let deadline = Instant::now() + Duration::from_secs(COMPOSE_WAIT_SECS);
    let mut login_since: Option<Instant> = None;
    while Instant::now() < deadline {
        sleep(POLL).await;
        let url: String = match eval(page, "location.href").await {
            Ok(v) => v,
            Err(_) => continue,
        };
        if is_login_url(&url) {
            let since = *login_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_secs(3) {
                bail!(MSG_NOT_LOGGED_IN);
            }
            continue;
        }
        login_since = None;
        // 發文框已出現（對話框已開）就直接用，不重複點入口
        for sel in EDITOR_SELECTORS {
            if let Ok(n) = eval::<usize>(page, &count_js(sel)).await {
                if n >= 1 {
                    return Ok(sel);
                }
            }
        }
        // 還沒開：點「新串文」入口（圖示按鈕，名稱在 aria-label）
        let _: bool = eval(page, &click_button_js(COMPOSE_ENTRY_TEXT)).await.unwrap_or(false);
    }
    bail!(MSG_ENTRY_NOT_FOUND)
}

async fn wait_editor_count(page: &Page, sel: &str, want: usize) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(ADD_WAIT_SECS);
    while Instant::now() < deadline {
        sleep(POLL).await;
        if let Ok(n) = eval::<usize>(page, &count_js(sel)).await {
            if n >= want {
                return Ok(());
            }
        }
    }
    bail!("點了「新增到串文」後等不到第 {} 則發文框（Threads 可能改版）；分頁保留給你檢查", want)
}

/// 點「新增到串文」加一則（不是發佈鍵）
async fn add_to_thread(page: &Page) -> Result<()> {
    let clicked: bool = eval(page, &click_button_js(ADD_TO_THREAD_TEXT)).await?;
    if !clicked {
        bail!("找不到可點的「新增到串文」（上一則可能是空白、或 Threads 改版）；分頁保留給你檢查");
    }
    Ok(())
}

/// 逐字輸入第 `idx` 則（CDP Input.insertText，一次一個字；換行也用 insertText，不送任何按鍵）
async fn type_chunk(page: &Page, sel: &str, idx: usize, text: &str, progress: &(dyn Fn(String) + Sync)) -> Result<()> {
    let focus = format!(
        "(() => {{ const els = {}; const t = els[{}]; if (!t) return false; t.focus(); const cur = t.tagName === 'TEXTAREA' ? t.value : t.innerText; return cur.trim().length === 0; }})()",
        scoped(sel),
        idx
    );
    let empty: bool = eval(page, &focus).await?;
    if !empty {
        bail!("第 {} 則發文框裡已經有文字（可能是草稿），為避免混在一起，已停止填入；請清空後再按一次", idx + 1);
    }
    let total = text.chars().count();
    for (i, ch) in text.chars().enumerate() {
        timeout(EVAL_TIMEOUT, page.execute(InsertTextParams::new(ch.to_string())))
            .await
            .context("Threads 發文框輸入逾時；分頁保留給你檢查")?
            .context("Threads 發文框輸入失敗")?;
        if (i + 1) % PROGRESS_EVERY == 0 {
            progress(format!("⏳ 正在逐字填入 Threads 第 {} 則：{} / {} 字", idx + 1, i + 1, total));
        }
    }
    let read_back: String = eval(page, &read_js(sel, idx)).await?;
    if !same_text(text, &read_back) {
        bail!(
            "第 {} 則讀回的文字與預覽不同（預覽 {} 字、讀回 {} 字）；分頁保留給你檢查",
            idx + 1,
            total,
            read_back.chars().count()
        );
    }
    Ok(())
}

/// 第一則附圖：用 DOM.setFileInputFiles 傳 Windows 路徑，等縮圖數量到齊。
/// 附圖欄位 2026-12-11 Console 實測存在，2026-12-18 實際發文附圖成功（成功路徑已驗證）；
/// 找不到欄位或縮圖數量不對時明確報錯、不假裝附圖成功（失敗路徑未驗證）。
async fn attach_images(page: &Page, images: &[PathBuf], progress: &(dyn Fn(String) + Sync)) -> Result<usize> {
    if images.is_empty() {
        return Ok(0);
    }
    progress(format!("⏳ 文字已填好，正在附上 {} 張圖...", images.len()));
    let input = timeout(EVAL_TIMEOUT, page.find_element(FILE_INPUT))
        .await
        .context("找附圖欄位逾時；分頁保留給你檢查")?
        .context("找不到 Threads 的附圖欄位（Threads 可能改版，或附圖欄位要先點「附加影音內容」才出現；文字已填好，分頁保留給你檢查，圖片請手動附上）")?;
    let files: Vec<String> = images.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let params = SetFileInputFilesParams::builder()
        .files(files)
        .node_id(input.node_id)
        .build()
        .map_err(|e| anyhow!("附圖參數錯誤：{e}"))?;
    timeout(SET_FILES_TIMEOUT, page.execute(params)).await.context("附圖逾時；分頁保留給你檢查")?.context("附圖失敗")?;
    let count_js_expr = format!("document.querySelectorAll({}).length", js_str(ATTACHMENT_IMAGES));
    let deadline = Instant::now() + ATTACH_TIMEOUT;
    let mut seen = 0usize;
    while Instant::now() < deadline {
        sleep(POLL).await;
        seen = eval(page, &count_js_expr).await.unwrap_or(seen);
        if seen == images.len() {
            return Ok(seen);
        }
        if seen > images.len() {
            bail!("附圖數量不對：勾選 {} 張，Threads 分頁出現 {} 張縮圖（可能抓到別的圖）；分頁保留給你檢查", images.len(), seen);
        }
    }
    bail!("附圖逾時：{} 張只出現 {} 張縮圖（縮圖計數是未驗證的寫法，也可能只是 Threads 還在上傳）；分頁保留給你檢查", images.len(), seen)
}

/// 安裝目錄的相對路徑 → 絕對路徑（與 X 版相同）
pub fn absolute(rel: &str) -> PathBuf {
    let p = Path::new(rel);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf())
}

#[cfg(test)]
#[path = "threads_fill_tests.rs"]
mod tests;
