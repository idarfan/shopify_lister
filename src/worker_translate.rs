//! 背景翻譯（translation-spec P4／P5）：在 tokio 背景 task 執行，UI 與其他指令不等待；全域一次只有一個 Claude 呼叫。
//! P5 r1 後使用者裁示：抓取完成只自動「存圖（D2）→ 文字翻譯（P4）」；圖片文字翻譯（P5）由「翻譯圖片」按鈕觸發。

use crate::db::{get_cached_scrape, DB_PATH};
use crate::image_store::{store_product_images, IMAGE_STORE_DIR};
use crate::models::{ProductIds, ScrapedProduct};
use crate::translate::cli::CliConfig;
use crate::translate::image_text::{translate_images, ImageJob};
use crate::translate::opener::{generate_opener, should_write_opener, OpenerOutcome};
use crate::translate::text::{translate_text, TextJob};
use crate::bridge::WorkerMsg;
use std::future::Future;
use std::path::Path;
use std::sync::mpsc::Sender;

/// 裁示 44：升版後第一次啟動，在另一個執行緒把含日文直書的舊換字圖重畫一次（不呼叫 Claude、不跑 OCR）
pub fn spawn_vertical_redraw(msg_tx: Sender<WorkerMsg>) {
    std::thread::spawn(move || {
        let progress = |i: usize, n: usize| {
            let _ = msg_tx.send(WorkerMsg::Status(format!("⏳ 重畫含日文直書的換字圖 {}/{}…", i, n)));
        };
        let result = crate::db::open_db(Path::new(DB_PATH))
            .and_then(|conn| crate::translate::vertical_redraw::run_once(&conn, progress));
        let text = match result {
            Ok(None) => return,
            Ok(Some(outcome)) => crate::translate::vertical_redraw::summary(&outcome),
            Err(e) => format!("⚠️ 直書換字圖重畫失敗（下次啟動再試）：{:#}", e),
        };
        let _ = msg_tx.send(WorkerMsg::Status(text));
    });
}

/// 存圖失敗的提示接在文字翻譯狀態後面；有提示時開頭改成 ⚠️（已是 ❌ 的不變），狀態列顏色才正確
fn with_store_warnings(text: String, warnings: &[String]) -> String {
    if warnings.is_empty() {
        return text;
    }
    let note = format!("　⚠️ 存圖：{}", warnings.join("；"));
    if text.starts_with('❌') || text.contains('⚠') {
        format!("{}{}", text, note)
    } else {
        let body = text.trim_start_matches(['✅', '♻', '\u{fe0f}', ' ']);
        format!("⚠️ {}{}", body, note)
    }
}

fn send_status(msg_tx: &Sender<WorkerMsg>) -> impl Fn(String) + Copy + '_ {
    move |s| {
        let _ = msg_tx.send(WorkerMsg::Status(s));
    }
}

/// 存圖（D2）＋文字翻譯（P4）
async fn store_and_translate_text(job: TextJob, image_urls: Vec<String>, msg_tx: &Sender<WorkerMsg>) -> Result<String, String> {
    let db = Path::new(DB_PATH);
    let status = send_status(msg_tx);
    status("⏳ 正在把商品圖片存到本機 image_store/ ...".to_owned());
    let store_warnings = store_product_images(db, Path::new(IMAGE_STORE_DIR), &job.source_url, &image_urls).await?;
    let config = CliConfig::wsl_default();
    let outcome = translate_text(db, &config, &job, status).await?;
    let text = with_store_warnings(outcome.status_line(), &store_warnings);
    if !should_write_opener(&outcome) {
        return Ok(text);
    }
    status("⏳ 文字翻好了，正在請 Claude 寫開場白...".to_owned());
    let key = crate::models::normalize_amazon_url(&job.source_url);
    let opener = generate_opener(db, &config, &key, &forbidden_words(), false).await;
    Ok(with_opener_note(text, &opener))
}

/// 預覽的「✍️ 產生開場白」「🔄 重寫開場白」按鈕（裁示 72）：照寫，不看自動規則；確認框由前端處理
pub fn generate_opener_now(product_key: String, msg_tx: &Sender<WorkerMsg>) {
    let tx = msg_tx.clone();
    tokio::spawn(async move {
        let status = send_status(&tx);
        status("⏳ 正在請 Claude 寫開場白...".to_owned());
        let res = generate_opener(Path::new(DB_PATH), &CliConfig::wsl_default(), &product_key, &forbidden_words(), true).await;
        let _ = tx.send(WorkerMsg::OpenerGenerated { product_key, res });
    });
}

/// 設定檔的禁用詞（讀不到就只用固定的禁用字串，開場白照寫）
fn forbidden_words() -> Vec<String> {
    crate::xpost::config::XPostConfig::load_or_create(Path::new("."))
        .map(|c| c.forbidden_words)
        .unwrap_or_default()
}

/// 開場白的結果接在翻譯狀態列後面；開場白失敗只把 ✅ 改成 ⚠️，不會變成 ❌（裁示 72）
fn with_opener_note(text: String, opener: &Result<OpenerOutcome, String>) -> String {
    let (note, warn) = match opener {
        Ok(o) => match o.note() {
            Some(n) => (n, o.is_warning()),
            None => return text,
        },
        Err(e) => (format!("⚠️ 開場白沒寫成：{}", e.trim_start_matches(['❌', ' '])), true),
    };
    if !warn || text.starts_with('❌') || text.contains('⚠') {
        return format!("{}　{}", text, note);
    }
    let body = text.trim_start_matches(['✅', '♻', '\u{fe0f}', ' ']);
    format!("⚠️ {}　{}", body, note)
}

fn spawn(msg_tx: Sender<WorkerMsg>, work: impl Future<Output = Result<String, String>> + Send + 'static) {
    tokio::spawn(async move {
        let res = work.await;
        let _ = msg_tx.send(WorkerMsg::Translated(res));
    });
}

/// 抓取完成後：存圖＋翻文字；`ids` 為 None 表示快取命中（沒有重新抓頁面），不比對識別值
pub fn after_scrape(source_url: &str, product: &ScrapedProduct, ids: Option<ProductIds>, msg_tx: &Sender<WorkerMsg>) {
    let job = TextJob {
        source_url: source_url.to_owned(),
        title: product.title.clone(),
        description_text: product.description_text.clone(),
        ids,
        force: false,
    };
    let (urls, tx) = (product.image_urls.clone(), msg_tx.clone());
    spawn(msg_tx.clone(), async move { store_and_translate_text(job, urls, &tx).await });
}

/// 重翻文字：忽略快取；原文取本機抓取快取，不是編輯器裡可能已被修改的文字
pub fn retranslate(source_url: String, msg_tx: &Sender<WorkerMsg>) {
    match get_cached_scrape(&source_url) {
        Ok(Some((product, _))) => {
            let job = TextJob { source_url, title: product.title.clone(), description_text: product.description_text.clone(), ids: None, force: true };
            let tx = msg_tx.clone();
            spawn(msg_tx.clone(), async move { store_and_translate_text(job, product.image_urls, &tx).await });
        }
        Ok(None) => {
            let _ = msg_tx.send(WorkerMsg::Translated(Err("❌ 找不到這個網址的抓取資料，請先抓取商品再重翻".to_owned())));
        }
        Err(e) => {
            let _ = msg_tx.send(WorkerMsg::Translated(Err(format!("❌ 讀取抓取快取失敗：{:#}", e))));
        }
    }
}

/// 「翻譯圖片」按鈕（P5）：翻編輯器目前的圖片清單（使用者移除的圖不翻）；已翻過的圖沿用。
/// `force`：使用者確認後整批重翻（P6）
pub fn translate_product_images(source_url: String, image_urls: Vec<String>, force: bool, only: Option<String>, msg_tx: &Sender<WorkerMsg>) {
    let tx = msg_tx.clone();
    spawn(msg_tx.clone(), async move {
        let job = ImageJob { source_url, image_urls, force, only };
        let outcome = translate_images(Path::new(DB_PATH), &CliConfig::wsl_default(), &job, send_status(&tx)).await?;
        Ok(outcome.status_line())
    });
}

#[cfg(test)]
mod tests {
    use super::{with_opener_note, with_store_warnings, OpenerOutcome};

    #[test]
    fn opener_failure_never_turns_status_red() {
        let ok = |s: &str| "✅ 已翻好".to_owned() + s;
        assert_eq!(with_opener_note(ok(""), &Ok(OpenerOutcome::Unchanged)), "✅ 已翻好");
        assert_eq!(with_opener_note(ok(""), &Ok(OpenerOutcome::Saved("x".into()))), "✅ 已翻好　✍️ 已寫好開場白");
        assert_eq!(with_opener_note(ok(""), &Ok(OpenerOutcome::KeptEdited)), "✅ 已翻好　ℹ️ 開場白是你改過的，沒有重寫");
        let rejected = with_opener_note(ok(""), &Ok(OpenerOutcome::Rejected("字數 10".into())));
        assert_eq!(rejected, "⚠️ 已翻好　⚠️ 開場白沒寫成：字數 10");
        let failed = with_opener_note(ok(""), &Err("❌ 開啟資料庫失敗".into()));
        assert!(failed.starts_with("⚠️") && !failed.contains('❌'), "{failed}");
        // 翻譯本身已是 ⚠️ 的不再改開頭
        assert!(with_opener_note("⚠️ 有 1 段待確認".into(), &Ok(OpenerOutcome::Failed("x".into()))).starts_with("⚠️ 有 1 段"));
    }

    #[test]
    fn store_warnings_turn_status_into_warning() {
        assert_eq!(with_store_warnings("✅ 已翻好".into(), &[]), "✅ 已翻好");
        assert_eq!(with_store_warnings("✅ 已翻好".into(), &["圖 2 下載失敗".into()]), "⚠️ 已翻好　⚠️ 存圖：圖 2 下載失敗");
        assert!(with_store_warnings("❌ 翻譯失敗".into(), &["x".into()]).starts_with('❌'));
        assert!(with_store_warnings("♻️ 沿用".into(), &["x".into()]).starts_with("⚠️ 沿用"));
    }
}
