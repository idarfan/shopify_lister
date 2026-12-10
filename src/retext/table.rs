//! 表格換字（使用者裁示 2026-12-07：營養成分表由程式重畫中文名稱欄）。
//! 表格字小、字距拉開，OCR 常漏掉名稱欄的字（「脂　質」整格、「炭水化物」的「炭」），逐字換做不好；
//! 但右邊的數字欄（67kcal、2.3g…）OCR 都抓得到。所以用數字欄定出每一列，名稱欄整格擦掉重畫，數字保留原圖。
//! 表頭（例：「栄養成分表示」「(1袋/160g当たり)」）取數字欄上方、表格範圍內的 OCR 行。

use super::mask::Rect;
use super::ocr::OcrLine;

/// 數字欄右緣對齊的容許差（像素）
const ALIGN_TOLERANCE: i32 = 16;
/// 一張表至少要有幾列數字才算表格
const MIN_ROWS: usize = 3;
/// 名稱欄右緣離數字欄左緣留的空隙（像素）
const COLUMN_GAP: i32 = 4;

/// 表格的一格：位置與是否為表頭
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    pub rect: Rect,
    pub header: bool,
}

fn rect_of(l: &OcrLine) -> Rect {
    l.span_rect(0, l.words.len().saturating_sub(1)).unwrap_or(Rect { x0: 0, y0: 0, x1: 0, y1: 0 })
}

fn center_in(r: &Rect, area: &Rect) -> bool {
    let (cx, cy) = ((r.x0 + r.x1) / 2, (r.y0 + r.y1) / 2);
    cx >= area.x0 && cx < area.x1 && cy >= area.y0 && cy < area.y1
}

fn widen(r: &Rect, ratio: f32) -> Rect {
    let (mx, my) = ((r.width() as f32 * ratio) as i32, (r.height() as f32 * ratio) as i32);
    Rect { x0: r.x0 - mx, y0: r.y0 - my, x1: r.x1 + mx, y1: r.y1 + my }
}

/// 數字欄：範圍右半邊含數字的行（表頭「(1袋/160g当たり)」在左半邊開始，不算），右緣對齊（差 ALIGN_TOLERANCE 內）最多的那一群，由上到下。
/// OCR 偶爾把數字讀錯（「67kcal」讀成「67k(」），右緣會內縮，容許差要夠大
fn value_column(rects: &[(Rect, bool)], area: &Rect) -> Vec<Rect> {
    let mid = (area.x0 + area.x1) / 2;
    let numeric: Vec<Rect> = rects.iter().filter(|(r, digit)| *digit && r.x0 >= mid).map(|(r, _)| *r).collect();
    let best = numeric
        .iter()
        .map(|a| numeric.iter().filter(|b| (a.x1 - b.x1).abs() <= ALIGN_TOLERANCE).copied().collect::<Vec<_>>())
        .max_by_key(Vec::len)
        .unwrap_or_default();
    let mut rows = best;
    rows.sort_by_key(|r| r.y0);
    rows
}

/// OCR 漏讀或讀錯的數字列（實例：菇類湯 8 列只讀到 5 列）用列距補：最小列間距估列距，
/// 再用頭尾距離修正；每個讀到的列放進最近的格位，補齊 `count` 列。格位超出 `count` 回 None
fn fill_rows(found: &[Rect], count: usize) -> Option<Vec<Rect>> {
    if found.len() == count {
        return Some(found.to_vec());
    }
    let first = found.first()?;
    let last = found.last()?;
    let min_gap = found.windows(2).map(|w| w[1].y0 - w[0].y0).filter(|d| *d > 0).min()? as f32;
    let span = (last.y0 - first.y0) as f32;
    let pitch = span / (span / min_gap).round().max(1.0);
    let slot = |r: &Rect| ((r.y0 - first.y0) as f32 / pitch).round() as usize;
    if found.iter().any(|r| slot(r) >= count) {
        return None;
    }
    let h = found.iter().map(Rect::height).max()?;
    let (x0, x1) = (found.iter().map(|r| r.x0).min()?, found.iter().map(|r| r.x1).max()?);
    Some(
        (0..count)
            .map(|i| {
                found.iter().find(|r| slot(r) == i).copied().unwrap_or_else(|| {
                    let y0 = first.y0 + (i as f32 * pitch).round() as i32;
                    Rect { x0, y0, x1, y1: y0 + h }
                })
            })
            .collect(),
    )
}

/// 依 Claude 列出的格數（表頭＋名稱）找出每一格的位置；找不到表格或格數對不上回 None
pub fn locate(lines: &[OcrLine], region: &Rect, cells: usize) -> Option<Vec<Cell>> {
    let area = widen(region, 0.1);
    let rects: Vec<(Rect, bool)> = lines
        .iter()
        .map(|l| (rect_of(l), l.text().chars().any(|c| c.is_ascii_digit())))
        .filter(|(r, _)| center_in(r, &area))
        .collect();
    let found = value_column(&rects, &area);
    if found.len() < MIN_ROWS || found.len() > cells {
        return None;
    }
    let top = found[0].y0;
    let col_x0 = found.iter().map(|r| r.x0).min()?;
    let in_rows = |r: &Rect| found.iter().any(|v| r.y1.min(v.y1) - r.y0.max(v.y0) > 0) && r.x1 <= col_x0;
    let left = rects.iter().filter(|(r, _)| in_rows(r)).map(|(r, _)| r.x0).min().unwrap_or(area.x0.max(0));
    let mut headers: Vec<Rect> = rects.iter().map(|(r, _)| *r).filter(|r| r.y1 <= top && r.x1 > left && r.x0 < found[0].x1).collect();
    headers.sort_by_key(|r| r.y0);
    let rows = fill_rows(&found, cells.checked_sub(headers.len())?)?;
    let body = rows.iter().map(|v| Cell { rect: Rect { x0: left, y0: v.y0, x1: col_x0 - COLUMN_GAP, y1: v.y1 }, header: false });
    Some(headers.into_iter().map(|rect| Cell { rect, header: true }).chain(body).collect())
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;
