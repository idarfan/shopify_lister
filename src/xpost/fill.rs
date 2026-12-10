//! P3：經 9222 CDP 開「自己的」X 發文分頁，逐字填入團購文並附上翻譯好的圖，填完就停。
//! 安全規則（x-post-button-reply.md 一、5）：
//! - 程式絕不點發佈鍵；本檔沒有任何點擊，也沒有任何按鍵事件（換行用 insertText 的 "\n"，
//!   所以不可能送出 Ctrl/Cmd+Enter）。
//! - 只操作 `browser.new_page` 開的分頁（記下 target id），其他分頁不讀、不切換、不關閉。
//! - 未登入（網址跳到登入頁，或 10 秒內沒有發文框）就停下回報，不嘗試登入。
//! - 填完分頁保持開著，讓使用者檢查後自己按發佈。

use super::selectors::{ATTACHMENT_IMAGES, COMPOSE_TEXTAREA, COMPOSE_URL, FILE_INPUT, LOGIN_PATHS, LOGIN_WAIT_SECS};
use anyhow::{anyhow, bail, Context, Result};
use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::dom::SetFileInputFilesParams;
use chromiumoxide::cdp::browser_protocol::input::InsertTextParams;
use chromiumoxide::cdp::browser_protocol::target::CreateTargetParams;
use chromiumoxide::page::Page;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::{sleep, timeout, Instant};

pub const MSG_NOT_LOGGED_IN: &str = "Chrome 尚未登入 X：請先在 9222 的 Chrome 登入 X 再按一次（程式不會嘗試登入）";
const NEW_TAB_TIMEOUT: Duration = Duration::from_secs(15);
const EVAL_TIMEOUT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(500);
/// 附圖上傳完成（縮圖出現）的等待上限
const ATTACH_TIMEOUT: Duration = Duration::from_secs(90);
/// DOM.setFileInputFiles 的回應等待上限（P5 r1 質詢 2：每個 await 都要有逾時）
const SET_FILES_TIMEOUT: Duration = Duration::from_secs(30);
/// 每輸入這麼多字回報一次進度
const PROGRESS_EVERY: usize = 200;

/// 填入結果（寫進狀態列與 P4 的 x_posts）
#[derive(Debug, Clone, PartialEq)]
pub struct FillReport {
    pub target_id: String,
    pub chars: usize,
    pub images: usize,
}

/// 登入判斷：網址路徑是登入頁
pub fn is_login_url(url: &str) -> bool {
    let path = url.split("://").nth(1).and_then(|r| r.find('/').map(|i| &r[i..])).unwrap_or("");
    LOGIN_PATHS.iter().any(|p| path.starts_with(p))
}

/// 讀回的文字是否與要填的相同（textarea 會把 \r\n 正規化成 \n；結尾換行不計）
pub fn same_text(expected: &str, actual: &str) -> bool {
    let norm = |s: &str| s.replace("\r\n", "\n").trim_end_matches('\n').to_owned();
    norm(expected) == norm(actual)
}

/// 開分頁、填字、附圖；`progress` 回報狀態列文字
pub async fn fill_x_post(
    browser: &Browser,
    text: &str,
    images: &[PathBuf],
    progress: &(dyn Fn(String) + Sync),
) -> Result<FillReport> {
    let page = timeout(NEW_TAB_TIMEOUT, browser.new_page(CreateTargetParams::new(COMPOSE_URL)))
        .await
        .context("開啟 X 發文分頁逾時")?
        .context("開啟 X 發文分頁失敗")?;
    let target_id = page.target_id().inner().clone();
    progress(format!("⏳ 已開 X 發文分頁（{}），確認登入中...", short_id(&target_id)));
    wait_compose_ready(&page).await?;
    type_text(&page, text, progress).await?;
    let attached = attach_images(&page, images, progress).await?;
    Ok(FillReport { target_id, chars: text.chars().count(), images: attached })
}

fn short_id(id: &str) -> &str {
    &id[..id.len().min(8)]
}

pub(super) async fn eval<T: serde::de::DeserializeOwned>(page: &Page, expr: &str) -> Result<T> {
    timeout(EVAL_TIMEOUT, page.evaluate_expression(expr))
        .await
        .context("X 分頁執行逾時")?
        .context("X 分頁執行失敗")?
        .into_value()
        .context("X 分頁回傳值無法解析")
}

fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// 等發文框出現；網址跳到登入頁、或超過 10 秒都沒有發文框就判定未登入
pub(super) async fn wait_compose_ready(page: &Page) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(LOGIN_WAIT_SECS);
    let probe = format!("[location.href, !!document.querySelector({})]", js_str(COMPOSE_TEXTAREA));
    while Instant::now() < deadline {
        sleep(POLL).await;
        let (url, ready): (String, bool) = match eval(page, &probe).await {
            Ok(v) => v,
            Err(_) => continue, // 載入中切換頁面時暫時讀不到
        };
        if is_login_url(&url) {
            bail!(MSG_NOT_LOGGED_IN);
        }
        if ready {
            return Ok(());
        }
    }
    bail!(MSG_NOT_LOGGED_IN)
}

/// 逐字輸入（CDP Input.insertText，一次一個字；換行也用 insertText，不送任何按鍵）
pub(super) async fn type_text(page: &Page, text: &str, progress: &(dyn Fn(String) + Sync)) -> Result<()> {
    let focus = format!("(() => {{ const t = document.querySelector({}); if (!t) return false; t.focus(); return t.value.length === 0; }})()", js_str(COMPOSE_TEXTAREA));
    let empty: bool = eval(page, &focus).await?;
    if !empty {
        bail!("X 發文框裡已經有文字（可能是草稿），為避免混在一起，已停止填入；請清空後再按一次");
    }
    let total = text.chars().count();
    for (i, ch) in text.chars().enumerate() {
        timeout(EVAL_TIMEOUT, page.execute(InsertTextParams::new(ch.to_string())))
            .await
            .context("X 發文框輸入逾時；分頁保留給你檢查")?
            .context("X 發文框輸入失敗")?;
        if (i + 1) % PROGRESS_EVERY == 0 {
            progress(format!("⏳ 正在逐字填入 X 發文框：{} / {} 字", i + 1, total));
        }
    }
    let read_back: String = eval(page, &format!("document.querySelector({}).value", js_str(COMPOSE_TEXTAREA))).await?;
    if !same_text(text, &read_back) {
        bail!("X 發文框讀回的文字與預覽不同（預覽 {} 字、讀回 {} 字）；分頁保留給你檢查", total, read_back.chars().count());
    }
    Ok(())
}

/// 用 DOM.setFileInputFiles 傳 Windows 路徑（P0 實測可行、使用者裁示），等縮圖數量到齊
async fn attach_images(page: &Page, images: &[PathBuf], progress: &(dyn Fn(String) + Sync)) -> Result<usize> {
    if images.is_empty() {
        return Ok(0);
    }
    progress(format!("⏳ 文字已填好，正在附上 {} 張圖...", images.len()));
    let input = timeout(EVAL_TIMEOUT, page.find_element(FILE_INPUT))
        .await
        .context("找附圖欄位逾時；分頁保留給你檢查")?
        .context("找不到 X 的附圖欄位（X 可能改版，請更新 selectors.rs）")?;
    let files: Vec<String> = images.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let params = SetFileInputFilesParams::builder()
        .files(files)
        .node_id(input.node_id)
        .build()
        .map_err(|e| anyhow!("附圖參數錯誤：{e}"))?;
    // 傳檔本身只是把路徑交給 Chrome，實際上傳由下面的縮圖輪詢等（ATTACH_TIMEOUT）
    timeout(SET_FILES_TIMEOUT, page.execute(params)).await.context("附圖逾時；分頁保留給你檢查")?.context("附圖失敗")?;
    let count_js = format!("document.querySelectorAll({}).length", js_str(ATTACHMENT_IMAGES));
    let deadline = Instant::now() + ATTACH_TIMEOUT;
    let mut seen = 0usize;
    while Instant::now() < deadline {
        sleep(POLL).await;
        seen = eval(page, &count_js).await.unwrap_or(seen);
        match attach_check(seen, images.len()) {
            AttachCheck::Done => return Ok(seen),
            AttachCheck::Wait => {}
            AttachCheck::TooMany => bail!("附圖數量不對：勾選 {} 張，X 分頁出現 {} 張縮圖（可能抓到別的圖）；分頁保留給你檢查", images.len(), seen),
        }
    }
    bail!("附圖逾時：{} 張只出現 {} 張縮圖；分頁保留給你檢查", images.len(), seen)
}

/// 附圖縮圖數量的判斷（P3 r1 質詢 2：相等才算成功，多了就報錯）
#[derive(Debug, PartialEq, Eq)]
pub enum AttachCheck {
    Done,
    Wait,
    TooMany,
}

pub fn attach_check(seen: usize, wanted: usize) -> AttachCheck {
    match seen.cmp(&wanted) {
        std::cmp::Ordering::Equal => AttachCheck::Done,
        std::cmp::Ordering::Less => AttachCheck::Wait,
        std::cmp::Ordering::Greater => AttachCheck::TooMany,
    }
}

/// 安裝目錄的相對路徑 → 絕對路徑（Windows 版的工作目錄就是安裝目錄）
pub fn absolute(rel: &str) -> PathBuf {
    let p = Path::new(rel);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf())
}
