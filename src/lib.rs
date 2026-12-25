//! Shopify 單品上架助手核心邏輯（v0.9.0 起介面改 Tauri 2，在 `src-tauri`）。
//!
//! 這裡只有邏輯，沒有介面：抓取、翻譯、圖片換字、Shopify／X／Threads 網頁填寫、
//! 資料庫，以及介面與背景工作之間的橋接（`bridge`）和介面用的純邏輯（`ui_logic`：
//! 按鍵三態、狀態列分類、確認框文案等，換介面時原樣搬過來繼續測）。

pub mod amazon;
pub mod analytics;
pub mod barcode;
pub mod bridge;
pub mod category;
pub mod cdp;
pub mod db;
pub mod desc_format;
pub mod image_replace;
pub mod image_store;
pub mod image_upright;
pub mod listing_sync;
#[cfg(test)]
mod listing_sync_fixture;
pub mod models;
pub mod presend;
pub mod retext;
pub mod review;
pub mod shopify;
pub mod source_scrub;
pub mod source_site;
#[cfg(test)]
mod test_dirs;
#[cfg(test)]
mod test_http;
pub mod translate;
pub mod ui_logic;
pub mod vendor;
pub mod worker_scrape;
pub mod worker_threads;
pub mod worker_translate;
pub mod worker_web_fill;
pub mod worker_xpost;
pub mod xpost;
