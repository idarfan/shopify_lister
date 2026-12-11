//! 狀態列分類：仿 uv 的標示（2026-12-03 使用者要求）——綠 `done`、黃 `warning`、紅 `error`，
//! 進行中顯示轉圈＋`running`；訊息開頭的表情符號（⏳✅⚠️❌🧹）拿掉，不顯示漏斗。
//! v0.9.0 換 Tauri：分類與進度格計算原樣搬出，畫面改由前端呈現。

const LEADING_ICONS: &[&str] = &["⏳", "✅", "⚠️", "⚠", "❌", "🧹", "🔄", "\u{fe0f}", " ", "　"];
const ERROR_WORDS: &[&str] = &["失敗", "未連線", "無法", "錯誤"];

/// 100% 時的格數（2026-12-03 使用者要求 25 格）
pub const BAR_CELLS: usize = 25;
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
pub fn filled_cells(done: usize, total: usize, cells: usize) -> usize {
    (done.min(total) * cells).checked_div(total).unwrap_or(0)
}

/// 第 i 格（0 起算）在色帶上的顏色（RGB）
pub fn cell_color(i: usize, cells: usize) -> (u8, u8, u8) {
    let t = if cells <= 1 { 0.0 } else { i.min(cells - 1) as f32 / (cells - 1) as f32 };
    let pos = t * (BAR_STOPS.len() - 1) as f32;
    let k = (pos.floor() as usize).min(BAR_STOPS.len() - 2);
    let f = pos - k as f32;
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
    let (a, b) = (BAR_STOPS[k], BAR_STOPS[k + 1]);
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Level {
    Running,
    Done,
    Warning,
    Error,
}

impl Level {
    /// 前端用的標籤與等級名
    pub fn tag(self) -> &'static str {
        match self {
            Level::Running => "running",
            Level::Done => "done",
            Level::Warning => "warning",
            Level::Error => "error",
        }
    }
}

/// 依訊息判斷狀態（訊息仍由各處以文字設定，這裡集中判斷，不必改每個呼叫點）
pub fn classify(text: &str) -> Level {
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
pub fn display_text(text: &str) -> String {
    let mut t = text.trim_start();
    while let Some(rest) = LEADING_ICONS.iter().find_map(|i| t.strip_prefix(i)) {
        t = rest;
    }
    t.replace("　⚠️ ", "；").replace("⚠️ ", "").replace("⚠️", "")
}

/// 審閱分頁只顯示警告與錯誤（例如 Chrome 未連線），其他分頁都顯示（裁示 49）
pub fn show_on_tab(reviewing: bool, level: Level) -> bool {
    !reviewing || matches!(level, Level::Warning | Level::Error)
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
        assert_eq!(cell_color(0, 25), (75, 25, 170), "第一格紫");
        assert_eq!(cell_color(24, 25), (140, 0, 0), "最後一格暗紅");
        let mid = cell_color(12, 25);
        assert!(mid.1 > mid.0 && mid.1 > mid.2, "中間偏綠／黃綠：{:?}", mid);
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
