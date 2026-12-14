//! 裁示 44：升到有「直書放圖下白底區」的版本後第一次啟動，把含直書區塊的舊換字圖從原圖整套重做一次。
//! 不呼叫 Claude、不跑 OCR；上傳的圖、改用原圖、手改的譯文、「取消（用原圖）」都在別的欄位，不受影響。只做一次（記在 app_kv_cache）。

use super::image_retext::build_image;
use crate::db::image_text_store::{self as store, StoredImage};
use crate::retext::files::is_vertical;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

pub const DONE_KEY: &str = "retext_vertical_band_v1";

/// 重畫結果
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub redrawn: usize,
    pub failed: Vec<String>,
    /// 重畫成功但要提醒的事（裁示 60：照片大字 AI 修補失敗，已改用一般修補）
    pub warnings: Vec<String>,
}

fn already_done(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row("SELECT 1 FROM app_kv_cache WHERE k = ?1", params![DONE_KEY], |_| Ok(())).optional()?.is_some())
}

fn mark_done(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT INTO app_kv_cache (k, v, updated_at) VALUES (?1, '1', datetime('now'))
         ON CONFLICT(k) DO UPDATE SET v = excluded.v, updated_at = excluded.updated_at",
        params![DONE_KEY],
    )?;
    Ok(())
}

/// 有直書區塊（且沒被「取消（用原圖）」）的換字圖
pub fn affected(conn: &Connection) -> Result<Vec<StoredImage>> {
    let images = store::list_retexted(conn)?;
    let mut out = Vec::new();
    for image in images {
        let blocks = store::load_blocks(conn, std::slice::from_ref(&image))?;
        if blocks.iter().any(|b| !b.keep_original && b.retext.as_ref().is_some_and(is_vertical)) {
            out.push(image);
        }
    }
    Ok(out)
}

/// 做過就回 None；有任何一張失敗就不記完成（下次啟動再試）
pub fn run_once(conn: &Connection, progress: impl Fn(usize, usize)) -> Result<Option<Outcome>> {
    if already_done(conn)? {
        return Ok(None);
    }
    let images = affected(conn)?;
    let mut failed = Vec::new();
    let mut warnings = Vec::new();
    for (i, image) in images.iter().enumerate() {
        progress(i + 1, images.len());
        let old: Vec<String> = [image.retext_path.clone(), image.retext_bg_path.clone()].into_iter().flatten().collect();
        match build_image(conn, image, &old) {
            Ok(rebuilt) => warnings.extend(rebuilt.warnings.iter().map(|w| format!("圖 {}：{}", image.idx, w))),
            Err(e) => failed.push(format!("圖 {}（{}）：{:#}", image.idx, image.local_path, e)),
        }
    }
    if failed.is_empty() {
        mark_done(conn)?;
    }
    Ok(Some(Outcome { redrawn: images.len() - failed.len(), failed, warnings }))
}

/// 狀態列文字
pub fn summary(outcome: &Outcome) -> String {
    let base = base_summary(outcome);
    match outcome.warnings.first() {
        Some(first) => format!("{base}。⚠️ {} 張提醒：{first}", outcome.warnings.len()),
        None => base,
    }
}

fn base_summary(outcome: &Outcome) -> String {
    match (outcome.redrawn, outcome.failed.first()) {
        (0, None) => "✅ 沒有含日文直書的舊換字圖，不用重畫".to_owned(),
        (n, None) => format!("✅ 已把 {} 張含日文直書的換字圖重畫（譯文改放圖下白底區），請到翻譯審閱檢查", n),
        (n, Some(first)) => format!("⚠️ 直書換字圖重畫 {} 張，{} 張失敗（下次啟動再試）：{}", n, outcome.failed.len(), first),
    }
}

#[cfg(test)]
#[path = "vertical_redraw_tests.rs"]
mod tests;
