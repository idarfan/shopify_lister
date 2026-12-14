//! 字框計算（P18，裁示 55）：翻譯時和重畫時走同一套。
//! 翻譯時：Claude 回的區塊（數值補回後）＋OCR → 各區塊字框，連同位置來源一起存。
//! 重畫時：讀回存好的位置來源，用現行程式重算字框，所以之後修正字框計算，按「重畫」就會套用，不必重翻。
//! 舊翻譯沒存位置來源：不重算，沿用舊框（重畫完成訊息會註明）。

use super::image_retext::resolve;
use super::schema::ImageBlock;
use crate::db::image_text_store as store;
use crate::retext::ocr::OcrLine;
use crate::retext::files::BlockStyle;
use anyhow::{Context, Result};
use rusqlite::Connection;

/// 重畫前重算字框的結果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Positions {
    /// 已用現行程式重算；`mismatched`＝位置對不上、列為未換字的段數（不能靜靜丟掉）；
    /// `ocr_failed`＝裁切重跑 OCR 失敗、先用大約範圍的段數（裁示 58，審查 P21 r1）
    Recomputed { mismatched: usize, ocr_failed: usize },
    /// 舊翻譯沒存位置來源，沿用舊框
    NoSource,
}

/// 各區塊的字框；位置對不上的區塊回 None（列為未換字），原因交給 `on_mismatch`
pub fn styles_for(raw: &[ImageBlock], lines: &[OcrLine], mut on_mismatch: impl FnMut(&ImageBlock, String)) -> Vec<Option<BlockStyle>> {
    let styles = raw
        .iter()
        .map(|b| {
            resolve(b, lines).unwrap_or_else(|why| {
                on_mismatch(b, why);
                None
            })
        })
        .collect();
    // 裁示 51：同一行依顏色拆段的標題合成一行排
    super::image_runs::link(raw, styles, lines)
}

/// 位置來源轉成要存的 JSON（OCR、各區塊）
pub fn source_json(raw: &[ImageBlock], lines: &[OcrLine]) -> Result<(String, Vec<String>)> {
    let ocr = serde_json::to_string(lines).context("OCR 結果轉 JSON 失敗")?;
    let blocks = raw.iter().map(serde_json::to_string).collect::<serde_json::Result<Vec<_>>>().context("區塊轉 JSON 失敗")?;
    Ok((ocr, blocks))
}

/// 重畫前：有位置來源就用現行程式重算字框並寫回；使用者的譯文修改、確認、取消、勾選在別的欄位，不動
pub fn recompute(conn: &Connection, image_id: i64) -> Result<Positions> {
    let Some((ocr, rows)) = store::load_sources(conn, image_id)? else {
        return Ok(Positions::NoSource);
    };
    let lines: Vec<OcrLine> = serde_json::from_str(&ocr).context("存的 OCR 結果讀不出來")?;
    let raw = rows
        .iter()
        .map(|(_, s)| serde_json::from_str::<ImageBlock>(s))
        .collect::<serde_json::Result<Vec<_>>>()
        .context("存的區塊位置來源讀不出來")?;
    let mut mismatched = 0;
    let styles = styles_for(&raw, &lines, |_, _| mismatched += 1);
    let tx = conn.unchecked_transaction()?;
    for ((id, _), style) in rows.iter().zip(&styles) {
        store::set_block_position(&tx, *id, style.as_ref())?;
    }
    tx.commit().context("寫回重算的字框失敗")?;
    Ok(Positions::Recomputed { mismatched, ocr_failed: 0 })
}

#[cfg(test)]
#[path = "image_positions_tests.rs"]
mod tests;
