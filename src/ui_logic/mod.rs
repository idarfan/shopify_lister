//! 介面用的純邏輯（v0.9.0 換 Tauri 時從 egui 介面層 `src/ui/` 搬出）：
//! 按鍵三態、狀態列分類、確認框文案、未存修改判斷、重畫背景工作等。
//! 這些不碰畫面，Tauri 前端透過 commands 取得結果來呈現，測試原樣保留。

pub mod chrome_link;
pub mod clipboard_image;
pub mod rerender;
pub mod review_notes;
pub mod scrape_guard;
pub mod scrape_input;
pub mod status_bar;
pub mod translate_state;
pub mod xpost_logic;
