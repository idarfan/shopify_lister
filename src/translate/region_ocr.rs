//! 裁示 58：只有大約範圍（region）的區塊，裁切那一列重跑 Windows OCR（本機、不花錢）。
//! 整張圖辨識時規格表常被讀成直的一欄一欄（B0HFJBNHFL 圖 3「全長：約220mm」），區塊沒有行可對，
//! 只能整列一個字級、數字也不會放大；單獨一列重跑通常讀得出橫的整行，找到就補進 OCR 結果並指給區塊，
//! 之後重畫跟一般區塊一樣有每個字的框。只採用大小字混排的列（字一樣大的不需要）。結果存進資料庫，重跑過的不再重跑（沒找到也記著）

use super::image_retext::{region_rect, unrelated};
use super::schema::{ImageBlock, LineSpan};
use crate::db::image_text_store as store;
use crate::retext::mask::Rect;
use crate::retext::mixed::{self, GlyphBox};
use crate::retext::ocr::{self, OcrLine};
use anyhow::{Context, Result};
use rusqlite::Connection;
use std::path::Path;

/// 等著裁切重跑的區塊與要裁的範圍（還沒跑過、不是表格）：
/// 沒有行的用大約範圍；裁示 59：指到的 OCR 字跟原文完全不同的，裁指到的那幾整行（原文的字通常在同一行別處）
fn waiting(b: &ImageBlock, lines: &[OcrLine]) -> Option<Rect> {
    if b.region_ocr || !b.cells.is_empty() {
        return None;
    }
    if b.lines.is_empty() {
        return region_rect(&b.region);
    }
    if !unrelated(b, lines) {
        return None;
    }
    b.lines
        .iter()
        .filter_map(|s| lines.iter().find(|l| l.id == s.line).and_then(|l| l.span_rect(0, l.words.len().checked_sub(1)?)))
        .reduce(|a, r| Rect { x0: a.x0.min(r.x0), y0: a.y0.min(r.y0), x1: a.x1.max(r.x1), y1: a.y1.max(r.y1) })
}

fn compact(text: &str) -> Vec<char> {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// 在重跑出的各行中挑跟原文最像的一行，頭尾不在原文裡的字（隔壁欄位）去掉；回傳（行, 第幾～第幾個字）
pub(crate) fn pick(found: &[OcrLine], ja: &str, need_mixed: bool) -> Option<(OcrLine, usize, usize)> {
    let ja = compact(ja);
    let in_ja = |t: &str| compact(t).iter().all(|c| ja.contains(c));
    let best = found
        .iter()
        .filter_map(|l| {
            let from = l.words.iter().position(|w| in_ja(&w.t))?;
            let to = l.words.iter().rposition(|w| in_ja(&w.t))?;
            let hit: usize = l.words[from..=to].iter().filter(|w| in_ja(&w.t)).map(|w| compact(&w.t).len()).sum();
            Some((hit, l, from, to))
        })
        .max_by_key(|(hit, ..)| *hit)?;
    let (_, line, from, to) = best;
    // 原文的字（標點、符號除外）一個都不能少：少讀一個字（「10万本」只讀到「0万本」）框就會漏擦那個字
    let got: String = line.words[from..=to].iter().map(|w| w.t.as_str()).collect();
    let mut left: Vec<char> = compact(&got);
    let complete = ja.iter().filter(|c| c.is_alphanumeric()).all(|c| match left.iter().position(|x| x == c) {
        Some(k) => {
            left.remove(k);
            true
        }
        None => false,
    });
    // 只為了大小字混排才需要每個字的框；字一樣大的（標題、照片上的大字）照舊用大約範圍，
    // 改用 OCR 字框會讓框往旁邊圖示擴（B0HFJBNHFL 圖 13「緊急時の」擴到盾牌上）
    let glyphs: Vec<GlyphBox> = (from..=to).filter_map(|i| Some(GlyphBox { t: line.words[i].t.clone(), rect: line.span_rect(i, i)? })).collect();
    (complete && (!need_mixed || mixed::is_mixed(&mixed::join_ascii(&glyphs)))).then(|| (line.clone(), from, to))
}

/// 把每個等著的區塊的重跑結果補進去：找到的行用新行號加進 OCR 結果，區塊指向它；全部標成已重跑
pub(crate) fn attach(lines: &[OcrLine], raw: &[ImageBlock], rerun: &[(usize, Vec<OcrLine>)]) -> (Vec<OcrLine>, Vec<ImageBlock>) {
    let mut out_lines = lines.to_vec();
    let mut out_raw = raw.to_vec();
    for (i, found) in rerun {
        let Some(block) = out_raw.get(*i).cloned() else { continue };
        // 原本就有行（指錯位置）的不限大小字混排：字一樣大也要換到正確位置；沒找到就維持原本的行（保留日文）
        let picked = pick(found, &block.ja, block.lines.is_empty());
        let next_id = out_lines.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        let spans = match picked {
            Some((line, from, to)) => {
                out_lines.push(OcrLine { id: next_id, ..line });
                vec![LineSpan { line: next_id, from, to }]
            }
            None => block.lines.clone(),
        };
        out_raw[*i] = ImageBlock { lines: spans, region_ocr: true, ..block };
    }
    (out_lines, out_raw)
}

/// 裁切重跑的結果：補到行的區塊數、OCR 失敗的區塊（審查 P21 r1：失敗只是警告，照舊用大約範圍）
#[derive(Debug, Default, PartialEq)]
pub struct Filled {
    pub found: usize,
    pub failed: Vec<String>,
}

/// 這張圖有等著的區塊就裁切重跑、存回資料庫。Linux 開發版沒有 OCR，不動資料
pub fn fill(conn: &Connection, image_id: i64, original: &Path) -> Result<Filled> {
    if !cfg!(windows) {
        return Ok(Filled::default());
    }
    fill_with(conn, image_id, |r| ocr::run_region(original, r))
}

/// `rerun`：裁切一塊重跑 OCR（測試可換成假的）。
/// 單一區塊 OCR 失敗不標成已跑過（下次重畫再試）、也不往外回報錯誤，只列進 `failed`；只有資料庫讀寫失敗才回錯誤
pub(crate) fn fill_with(conn: &Connection, image_id: i64, rerun: impl Fn(&Rect) -> Result<Vec<OcrLine>>) -> Result<Filled> {
    let Some((ocr_json, rows)) = store::load_sources(conn, image_id)? else { return Ok(Filled::default()) };
    let lines: Vec<OcrLine> = serde_json::from_str(&ocr_json).context("存的 OCR 結果讀不出來")?;
    let raw = rows
        .iter()
        .map(|(_, s)| serde_json::from_str::<ImageBlock>(s))
        .collect::<serde_json::Result<Vec<_>>>()
        .context("存的區塊位置來源讀不出來")?;
    let mut rerun_ok = Vec::new();
    let mut failed = Vec::new();
    for (i, b) in raw.iter().enumerate() {
        let Some(r) = waiting(b, &lines) else { continue };
        match rerun(&r) {
            Ok(found) => rerun_ok.push((i, found)),
            Err(e) => failed.push(format!("「{}」裁切重跑 OCR 失敗，先用大約範圍（{:#}）", b.ja.chars().take(15).collect::<String>(), e)),
        }
    }
    if rerun_ok.is_empty() {
        return Ok(Filled { found: 0, failed });
    }
    let (lines, raw) = attach(&lines, &raw, &rerun_ok);
    let found = rerun_ok.iter().filter(|(i, _)| !raw[*i].lines.is_empty() && !unrelated(&raw[*i], &lines)).count();
    let sources = raw.iter().map(serde_json::to_string).collect::<serde_json::Result<Vec<_>>>()?;
    store::save_sources(conn, image_id, &serde_json::to_string(&lines)?, &sources)?;
    Ok(Filled { found, failed })
}

#[cfg(test)]
#[path = "region_ocr_tests.rs"]
mod tests;
