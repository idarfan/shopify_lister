//! 「🌐 翻譯審閱」分頁的 commands：載入、修改（隨時存回 DB）、送出、重畫、上傳翻譯圖。
//! 行為與舊 egui 審閱頁相同：每次修改後從 DB 重讀，提示文字不變。

use crate::dto::abs_path;
use crate::AppState;
use serde_json::{json, Value};
use shopify_lister::db::{open_db, DB_PATH};
use shopify_lister::models::normalize_amazon_url;
use shopify_lister::review::{self, ImageReview, Issue, IssueAt, ReviewData};
use shopify_lister::translate::schema::KIND_PHOTO;
use shopify_lister::translate::validate::validate_text;
use shopify_lister::ui_logic::clipboard_image::copy_image_file;
use shopify_lister::ui_logic::rerender::{done_note, spawn as spawn_rerender};
use shopify_lister::ui_logic::review_notes::{
    blocks_title, problems_tab_label, reminder_note, status_badge, warning_messages,
};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager, State};

fn load_data(url: &str, image_urls: &[String]) -> Result<ReviewData, String> {
    open_db(Path::new(DB_PATH))
        .and_then(|conn| review::load(&conn, &normalize_amazon_url(url), image_urls))
        .map_err(|e| format!("❌ 讀取翻譯資料失敗：{:#}", e))
}

fn jump_json(issue: &Issue) -> Value {
    match (&issue.at, issue.block) {
        (_, Some(block)) => json!({ "kind": "block", "id": block }),
        (IssueAt::Text(i), None) => json!({ "kind": "text", "index": i }),
        (IssueAt::Image(_), None) => Value::Null,
    }
}

fn issue_json(issue: &Issue) -> Value {
    json!({
        "place": issue.place,
        "detail": issue.detail,
        "fix": issue.fix,
        "jump": jump_json(issue),
    })
}

fn section_json(row: &shopify_lister::db::translation_store::SectionRow) -> Value {
    json!({
        "section": row.section,
        "title": review::section_title(&row.section),
        "status": row.status,
        "badge": status_badge(&row.status),
        "source_text": row.source_text,
        "effective": row.effective(),
        "raw_translation": row.raw_translation,
        "edited": row.edited_translation.is_some(),
        "warnings": warning_messages(row.warnings_json.as_deref()),
        "check_errors": review::check(row, row.effective()).errors.iter().map(|f| f.message.clone()).collect::<Vec<_>>(),
        "preview_md": review::compose_description(&[row]),
    })
}

fn problem_block_count(image: &ImageReview) -> usize {
    let mut ids: Vec<i64> = review::image_issues(image).into_iter().filter_map(|i| i.block).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.len()
}

fn image_json(image: &ImageReview) -> Value {
    let img = &image.image;
    let replaced = img.effective_replacement().is_some();
    let retexted = review::uses_retext(image);
    let problems = problem_block_count(image);
    let empty_message = if image.blocks.is_empty() {
        let photo = img.text_judgement.as_deref().is_some_and(|j| j.starts_with(KIND_PHOTO));
        Some(match (img.text_translated, photo) {
            (true, true) => "以圖為主，不需翻譯。",
            (true, false) => "圖中沒有要翻譯的說明文字。",
            _ => "尚未翻譯（在「新增 / 編輯上架」按「🖼 翻譯圖片」）。",
        })
    } else {
        None
    };
    json!({
        "id": img.id,
        "idx": img.idx,
        "url": img.url,
        "local_path": img.local_path,
        "local_path_abs": abs_path(&img.local_path),
        "text_translated": img.text_translated,
        "replacement_path": img.replacement_path,
        "replacement_path_abs": img.replacement_path.as_deref().map(abs_path),
        "retext_path": img.retext_path,
        "retext_path_abs": img.retext_path.as_deref().map(abs_path),
        "text_judgement": img.text_judgement,
        "use_original": img.use_original,
        "has_problem": !review::image_issues(image).is_empty(),
        "can_use_original": !img.use_original && (img.replacement_path.is_some() || img.retext_path.is_some()),
        "stale": image.blocks.iter().any(|b| b.retext_stale()),
        "replaced": replaced,
        "retexted": retexted,
        "blocks_title": blocks_title(image.blocks.len(), problems),
        "problem_count": problems,
        "empty_message": empty_message,
        "blocks": image.blocks.iter().map(|b| {
            // 與舊版相同：已確認、或沒併入也沒換字時，不顯示驗證錯誤
            let errors = if !b.accepted && (b.included || (retexted && b.retext.is_some())) {
                validate_text(&b.ja, &b.zh).errors.iter().map(|f| f.message.clone()).collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            let badge = match &b.retext {
                None => "none",
                Some(_) if b.retext_stale() => "stale",
                Some(s) if s.overflow => "overflow",
                Some(_) => "ok",
            };
            json!({
                "id": b.id,
                "role": b.role,
                "ja": b.ja,
                "zh": b.zh,
                "zh_raw": b.zh_raw,
                "edited": b.edited,
                "duplicate_of_text": b.duplicate_of_text,
                "included": b.included,
                "keep_original": b.keep_original,
                "accepted": b.accepted,
                "has_retext": b.retext.is_some(),
                "retext_badge": badge,
                "errors": errors,
            })
        }).collect::<Vec<_>>(),
    })
}

/// 整份審閱資料＋標題列要的衍生資訊（問題、提醒、送出檢查、分頁標籤）
fn review_json(data: &ReviewData) -> Value {
    let issues = review::issues(data);
    let reminders = review::reminders(data);
    let rows: Vec<_> = data.all_rows().collect();
    let check = review::can_submit(&rows);
    let count = |pred: fn(&IssueAt) -> bool| issues.iter().filter(|i| pred(&i.at)).count();
    let tab = |label: String, n: usize| if n > 0 { format!("{}　❌ {}", label, n) } else { label };
    json!({
        "sections": data.sections.iter().map(section_json).collect::<Vec<_>>(),
        "image_section": data.image_section.as_ref().map(section_json),
        "images": data.images.iter().map(image_json).collect::<Vec<_>>(),
        "issues": issues.iter().map(issue_json).collect::<Vec<_>>(),
        "reminders": reminders.iter().map(issue_json).collect::<Vec<_>>(),
        "can_submit": check.is_ok(),
        "submit_error": check.err(),
        "reminder_note": reminder_note(issues.len(), reminders.len()),
        "text_tab": tab(format!("📝 文字（{} 段）", data.sections.len()), count(|a| matches!(a, IssueAt::Text(_)))),
        "image_tab": tab(format!("🖼 圖片（{} 張）", data.images.len()), count(|a| matches!(a, IssueAt::Image(_)))),
        "problems_tab": problems_tab_label(issues.len(), reminders.len()),
    })
}

#[tauri::command]
pub fn review_load(url: String, image_urls: Vec<String>) -> Value {
    match load_data(&url, &image_urls) {
        Ok(data) => json!({ "ok": true, "review": review_json(&data) }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// 重畫中只允許不改資料的操作（與舊版相同）；改資料的 command 在重畫中直接忽略
fn rerender_running(state: &State<'_, AppState>) -> bool {
    state.rerender.lock().map(|g| g.is_some()).unwrap_or(false)
}

/// 修改後重讀並回傳（提示文字與舊版相同）
fn after_edit(url: &str, image_urls: &[String], result: Result<Option<String>, String>) -> Value {
    let note = match result {
        Ok(note) => note,
        Err(e) => Some(format!("❌ {}", e)),
    };
    match load_data(url, image_urls) {
        Ok(data) => json!({ "note": note, "review": review_json(&data) }),
        Err(e) => json!({ "note": note, "error": e }),
    }
}

fn edit<F>(state: &State<'_, AppState>, url: &str, image_urls: &[String], f: F) -> Value
where
    F: FnOnce(&ReviewData, &rusqlite::Connection) -> Result<Option<String>, String>,
{
    if rerender_running(state) {
        return json!({ "ignored": true });
    }
    let result = (|| {
        let data = load_data(url, image_urls)?;
        let conn = open_db(Path::new(DB_PATH)).map_err(|e| format!("{:#}", e))?;
        f(&data, &conn)
    })();
    after_edit(url, image_urls, result)
}

fn err(e: anyhow::Error) -> String {
    format!("{:#}", e)
}

#[tauri::command]
pub fn review_edit_text(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    index: usize,
    text: String,
) -> Value {
    edit(&state, &url, &image_urls, |data, conn| {
        let row = data.sections.get(index).ok_or("段落不存在")?;
        review::edit_text(conn, &data.product_key, row, &text).map_err(err)?;
        Ok(None)
    })
}

#[tauri::command]
pub fn review_edit_block(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    block_id: i64,
    zh: String,
) -> Value {
    edit(&state, &url, &image_urls, |data, conn| {
        let block = data
            .images
            .iter()
            .flat_map(|i| i.blocks.iter())
            .find(|b| b.id == block_id)
            .ok_or("區塊不存在")?;
        review::edit_block(conn, data, block, &zh).map_err(err)?;
        Ok(None)
    })
}

#[tauri::command]
pub fn review_include(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    block_id: i64,
    include: bool,
) -> Value {
    edit(&state, &url, &image_urls, |data, conn| {
        review::set_include(conn, data, block_id, include).map_err(err)?;
        Ok(None)
    })
}

#[tauri::command]
pub fn review_accept(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    block_id: i64,
    accept: bool,
) -> Value {
    edit(&state, &url, &image_urls, |data, conn| {
        review::set_block_accepted(conn, data, block_id, accept).map_err(err)?;
        Ok(None)
    })
}

#[tauri::command]
pub fn review_keep_original(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    block_id: i64,
    keep: bool,
) -> Value {
    edit(&state, &url, &image_urls, |data, conn| {
        let (idx, warnings) = review::set_block_keep_original(conn, data, block_id, keep).map_err(err)?;
        let note = if keep { "這段已取消，圖上保留原本的字" } else { "這段已恢復，重新換到圖上" };
        // 裁示 60：照片大字 AI 修補失敗（已改用一般修補）
        let extra: String = warnings.iter().map(|w| format!("。⚠️ {w}")).collect();
        Ok(Some(format!("✅ 圖 {}：{}{}", idx, note, extra)))
    })
}

#[tauri::command]
pub fn review_use_original(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    image_id: i64,
    on: bool,
) -> Value {
    edit(&state, &url, &image_urls, |data, conn| {
        let idx = review::set_use_original(conn, data, image_id, on).map_err(err)?;
        let note = if on { "整張改用原圖，上架用原圖" } else { "已改回翻譯好的圖" };
        Ok(Some(format!("✅ 圖 {}：{}", idx, note)))
    })
}

#[tauri::command]
pub fn review_cancel_upload(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    image_id: i64,
) -> Value {
    edit(&state, &url, &image_urls, |data, conn| {
        let old = data.images.iter().find(|i| i.image.id == image_id).and_then(|i| i.image.replacement_path.clone());
        review::set_replacement(conn, data, image_id, None).map_err(err)?;
        if let Some(path) = old {
            shopify_lister::image_replace::remove_copy(&path);
        }
        let back = data.images.iter().find(|i| i.image.id == image_id).is_some_and(|i| i.image.retext_path.is_some());
        let to = if back { "換字圖" } else { "原圖" };
        Ok(Some(format!("已取消上傳，上架改回用{}。", to)))
    })
}

/// 檢查並複製上傳檔，記到 DB；原圖不動（與舊版 upload 相同）
fn do_upload(data: &ReviewData, image_id: i64, src: &Path) -> Result<Option<String>, String> {
    let target = data.images.iter().find(|i| i.image.id == image_id).ok_or("圖片不存在")?;
    let dest = shopify_lister::image_replace::accept_upload(src, &target.image.local_path, target.image.idx)?;
    let conn = open_db(Path::new(DB_PATH)).map_err(|e| format!("{:#}", e))?;
    let old = target.image.replacement_path.clone();
    review::set_replacement(&conn, data, image_id, Some(&dest)).map_err(err)?;
    if let Some(old) = old.filter(|o| *o != dest) {
        shopify_lister::image_replace::remove_copy(&old);
    }
    Ok(Some(format!("✅ 圖 {} 已換成上傳的翻譯圖（上架時取代原圖，這張的譯文不併入說明）", target.image.idx)))
}

#[tauri::command]
pub fn review_upload(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    image_id: i64,
    path: String,
) -> Value {
    edit(&state, &url, &image_urls, |data, _conn| do_upload(data, image_id, Path::new(&path)))
}

#[cfg(windows)]
fn pick_file() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("選擇翻譯好的圖片")
        .add_filter("圖片（JPG／PNG／WebP）", &["jpg", "jpeg", "png", "webp"])
        .pick_file()
}

/// 開發用的 Linux 版沒有選檔視窗，只能拖放（與舊版相同）
#[cfg(not(windows))]
fn pick_file() -> Option<PathBuf> {
    None
}

#[tauri::command]
pub fn review_pick_upload(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    image_id: i64,
) -> Value {
    if rerender_running(&state) {
        return json!({ "ignored": true });
    }
    match pick_file() {
        Some(path) => edit(&state, &url, &image_urls, |data, _conn| do_upload(data, image_id, &path)),
        None => json!({ "cancelled": true }),
    }
}

/// 送出（approved）：譯文帶入產品描述；61 欄 #03 有覆寫值時提醒（與舊版相同）
#[tauri::command]
pub fn review_submit(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    has_override_body: bool,
) -> Value {
    if rerender_running(&state) {
        return json!({ "ignored": true });
    }
    let key = normalize_amazon_url(&url);
    let result = open_db(Path::new(DB_PATH))
        .map_err(|e| format!("{:#}", e))
        .and_then(|c| review::submit(&c, &key));
    match result {
        Ok(markdown) => {
            let override_note = if has_override_body {
                "　⚠️ 61 欄 #03（內文）有覆寫值，填 Shopify 會用覆寫值；要用譯文請按該欄「還原」"
            } else {
                ""
            };
            let status = format!("✅ 已送出，譯文已帶入「新增 / 編輯上架」的產品描述{}", override_note);
            let review = load_data(&url, &image_urls).map(|d| review_json(&d)).unwrap_or(Value::Null);
            json!({ "ok": true, "markdown": markdown, "status": status, "review": review })
        }
        Err(e) => json!({ "ok": false, "status": format!("❌ 送出失敗：{}", e) }),
    }
}

/// 載入時：每段譯文都已送出就回傳要帶入產品描述的說明（沒有就 null）
#[tauri::command]
pub fn approved_description(url: String) -> Value {
    let key = normalize_amazon_url(&url);
    match open_db(Path::new(DB_PATH)).map_err(|e| format!("{:#}", e)).and_then(|c| review::approved_description(&c, &key)) {
        Ok(Some(markdown)) => json!({ "ok": true, "markdown": markdown }),
        Ok(None) => json!({ "ok": true, "markdown": null }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// 「🖼 重畫這張圖」：背景執行，做完 emit `rerender-done`（image_id、note）
#[tauri::command]
pub fn review_rerender(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    image_id: i64,
) -> Value {
    if rerender_running(&state) {
        return json!({ "ignored": true });
    }
    let data = match load_data(&url, &image_urls) {
        Ok(d) => d,
        Err(e) => return json!({ "ok": false, "note": e }),
    };
    let idx = data.images.iter().find(|i| i.image.id == image_id).map(|i| i.image.idx);
    let job = spawn_rerender(data, image_id, || {});
    if let Ok(mut slot) = state.rerender.lock() {
        *slot = Some(job);
    }
    // 監看執行緒：做完取走工作、算訊息、通知前端（與舊版 poll_rerender 相同結果）
    let handle = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let state = handle.state::<AppState>();
        let done = {
            let Ok(mut slot) = state.rerender.lock() else { return };
            match slot.as_ref().and_then(|job| job.poll().map(|res| (res, job.elapsed_secs(), job.image_id))) {
                Some((res, secs, done_id)) => {
                    *slot = None;
                    Some((done_note(&res, secs), done_id))
                }
                None => None,
            }
        };
        if let Some((note, done_id)) = done {
            let _ = handle.emit("rerender-done", json!({ "image_id": done_id, "note": note }));
            return;
        }
    });
    json!({ "ok": true, "idx": idx })
}

/// 右鍵「📋 複製圖片」：把本機圖檔放到系統剪貼簿（裁示 43）
#[tauri::command]
pub fn copy_image(path: String) -> Value {
    let note = match copy_image_file(Path::new(&path)) {
        Ok(()) => "📋 圖片已複製，可以直接貼上".to_owned(),
        Err(e) => format!("❌ 複製圖片失敗：{:#}", e),
    };
    json!({ "note": note })
}
