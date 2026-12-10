//! 狀態列：仿 uv 的標示（2026-12-03 使用者要求）——綠 `done`、黃 `warning`、紅 `error`，
//! 進行中顯示轉圈＋`running`；訊息開頭的表情符號（⏳✅⚠️❌🧹）拿掉，不顯示漏斗。

use super::ShopifyListerApp;
use eframe::egui;

const STATUS_FONT_SIZE: f32 = 22.0;
const GREEN: egui::Color32 = egui::Color32::from_rgb(46, 160, 67);
const YELLOW: egui::Color32 = egui::Color32::from_rgb(200, 150, 0);
const RED: egui::Color32 = egui::Color32::from_rgb(218, 54, 51);
const GRAY: egui::Color32 = egui::Color32::from_rgb(90, 100, 115);
const TEXT: egui::Color32 = egui::Color32::from_rgb(40, 45, 55);
const LEADING_ICONS: &[&str] = &["⏳", "✅", "⚠️", "⚠", "❌", "🧹", "🔄", "\u{fe0f}", " ", "　"];
const ERROR_WORDS: &[&str] = &["失敗", "未連線", "無法", "錯誤"];

const BAR_DIM: egui::Color32 = egui::Color32::from_rgb(222, 225, 230);
/// 100% 時的格數（2026-12-03 使用者要求 25 格）
const BAR_CELLS: usize = 25;
const CELL_W: f32 = 14.0;
const CELL_H: f32 = 20.0;
const CELL_GAP: f32 = 2.0;
/// 色帶（使用者提供的參考圖）：紫 → 藍 → 青 → 綠 → 黃 → 橘 → 紅 → 暗紅
const BAR_STOPS: [(u8, u8, u8); 8] = [
    (75, 25, 170),
    (20, 70, 210),
    (0, 175, 200),
    (0, 150, 30),
    (240, 235, 0),
    (245, 140, 20),
    (215, 10, 10),
    (140, 0, 0),
];

/// 亮幾格（無條件捨去；完成才滿 25 格）
pub(super) fn filled_cells(done: usize, total: usize, cells: usize) -> usize {
    (done.min(total) * cells).checked_div(total).unwrap_or(0)
}

/// 第 i 格（0 起算）在色帶上的顏色
pub(super) fn cell_color(i: usize, cells: usize) -> egui::Color32 {
    let t = if cells <= 1 { 0.0 } else { i.min(cells - 1) as f32 / (cells - 1) as f32 };
    let pos = t * (BAR_STOPS.len() - 1) as f32;
    let k = (pos.floor() as usize).min(BAR_STOPS.len() - 2);
    let f = pos - k as f32;
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
    let (a, b) = (BAR_STOPS[k], BAR_STOPS[k + 1]);
    egui::Color32::from_rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// 畫 25 格進度方塊：亮的格子依位置取色帶顏色，其餘灰色
fn paint_cells(ui: &mut egui::Ui, filled: usize) {
    let width = BAR_CELLS as f32 * (CELL_W + CELL_GAP) - CELL_GAP;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, CELL_H), egui::Sense::hover());
    let painter = ui.painter();
    for i in 0..BAR_CELLS {
        let x = rect.left() + i as f32 * (CELL_W + CELL_GAP);
        let cell = egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(CELL_W, CELL_H));
        let color = if i < filled { cell_color(i, BAR_CELLS) } else { BAR_DIM };
        painter.rect_filled(cell, 2.0, color);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Level {
    Running,
    Done,
    Warning,
    Error,
}

/// 依訊息判斷狀態（訊息仍由各處以文字設定，這裡集中判斷，不必改每個呼叫點）
pub(super) fn classify(text: &str) -> Level {
    let t = text.trim_start();
    if t.starts_with('⏳') || t.starts_with("正在") {
        Level::Running
    } else if t.starts_with('❌') {
        Level::Error
    } else if t.contains('⚠') {
        Level::Warning
    } else if ERROR_WORDS.iter().any(|w| t.contains(w)) {
        Level::Error
    } else {
        Level::Done
    }
}

/// 顯示用文字：去掉開頭表情符號，句中的「⚠️」換成分號
pub(super) fn display_text(text: &str) -> String {
    let mut t = text.trim_start();
    while let Some(rest) = LEADING_ICONS.iter().find_map(|i| t.strip_prefix(i)) {
        t = rest;
    }
    t.replace("　⚠️ ", "；").replace("⚠️ ", "").replace("⚠️", "")
}

/// 審閱分頁只顯示警告與錯誤（例如 Chrome 未連線），其他分頁都顯示
pub(super) fn show_on_tab(reviewing: bool, level: Level) -> bool {
    !reviewing || matches!(level, Level::Warning | Level::Error)
}

impl ShopifyListerApp {
    /// `tail`：接在狀態後面同一行的內容（裁示 50：匯率、待清理併進狀態列那一行）
    pub(super) fn render_status_bar(&self, ui: &mut egui::Ui, tail: impl FnOnce(&mut egui::Ui)) {
        let level = classify(&self.status_text);
        ui.horizontal_wrapped(|ui| {
            let (tag, color) = match level {
                Level::Running => {
                    ui.add(egui::Spinner::new().size(STATUS_FONT_SIZE).color(GRAY));
                    ("running", GRAY)
                }
                Level::Done => ("done", GREEN),
                Level::Warning => ("warning", YELLOW),
                Level::Error => ("error", RED),
            };
            ui.label(egui::RichText::new(tag).size(STATUS_FONT_SIZE).strong().monospace().color(color));
            ui.label(
                egui::RichText::new(display_text(&self.status_text))
                    .size(STATUS_FONT_SIZE)
                    .color(TEXT),
            );
            // 進度方塊：100% 為 25 格，亮格依色帶上色，後面接「k/N」；跑完保留不清（使用者要求）
            if let Some(p) = self.fill_progress.as_ref().filter(|p| p.total > 0) {
                ui.label(egui::RichText::new("圖片").size(STATUS_FONT_SIZE).color(TEXT));
                paint_cells(ui, filled_cells(p.done, p.total, BAR_CELLS));
                ui.label(
                    egui::RichText::new(format!("{}/{}", p.done, p.total))
                        .size(STATUS_FONT_SIZE)
                        .monospace()
                        .color(TEXT),
                );
            }
            tail(ui);
        });
        if level == Level::Running {
            ui.ctx().request_repaint(); // 轉圈要持續重畫
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_like_uv() {
        assert_eq!(classify("⏳ 正在查詢本機快取"), Level::Running);
        assert_eq!(classify("正在連接 127.0.0.1:9222 Chrome..."), Level::Running);
        assert_eq!(classify("✅ 已填好 6 欄，請到 Chrome 分頁檢查後按儲存"), Level::Done);
        assert_eq!(classify("⚠️ 已填好 5 欄；失敗 1 欄：廠商（找不到廠商欄位）"), Level::Warning);
        assert_eq!(classify("❌ 抓取失敗：逾時"), Level::Error);
        assert_eq!(classify("CDP 未連線，請確認 Windows 端 Chrome…"), Level::Error);
        assert_eq!(classify("已從 SQLite 資料庫移除該筆紀錄。"), Level::Done);
    }

    #[test]
    fn cells_fill_to_25_at_100_percent() {
        assert_eq!(filled_cells(0, 15, 25), 0);
        assert_eq!(filled_cells(7, 15, 25), 11);
        assert_eq!(filled_cells(14, 15, 25), 23, "沒完成不會滿格");
        assert_eq!(filled_cells(15, 15, 25), 25);
        assert_eq!(filled_cells(20, 15, 25), 25, "超過總數不爆");
        assert_eq!(filled_cells(3, 0, 25), 0);
    }

    #[test]
    fn colors_follow_rainbow_from_purple_to_dark_red() {
        assert_eq!(cell_color(0, 25), egui::Color32::from_rgb(75, 25, 170), "第一格紫");
        assert_eq!(cell_color(24, 25), egui::Color32::from_rgb(140, 0, 0), "最後一格暗紅");
        let mid = cell_color(12, 25);
        assert!(mid.g() > mid.r() && mid.g() > mid.b(), "中間偏綠／黃綠：{:?}", mid);
    }

    #[test]
    fn strips_icons_no_hourglass() {
        assert_eq!(display_text("⏳ 正在填寫"), "正在填寫");
        assert_eq!(display_text("✅ 抓取完成　⚠️ 重量未知"), "抓取完成；重量未知");
        assert_eq!(display_text("⚠️ 已填好 5 欄"), "已填好 5 欄");
        assert!(!display_text("🧹 已清除 3 筆").contains('🧹'));
    }
}

#[cfg(test)]
mod tab_tests {
    use super::{show_on_tab, Level};

    #[test]
    fn review_tab_shows_only_warning_and_error() {
        assert!(!show_on_tab(true, Level::Done));
        assert!(!show_on_tab(true, Level::Running));
        assert!(show_on_tab(true, Level::Warning));
        assert!(show_on_tab(true, Level::Error));
        assert!(show_on_tab(false, Level::Done));
        assert!(show_on_tab(false, Level::Running));
    }
}
