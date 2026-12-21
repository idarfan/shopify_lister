//! Threads 網頁版發文框選擇器：Threads 改版時只改這裡。
//! 2026-12-11 P0 實測（偵察去開了使用者 Windows Chrome 的 threads.com，未登入牆、未發文）：
//! - 已登入，帳號 yita.fan；左側導覽「新串文」或首頁「有什麼新鮮事？」開同一發文對話框（標題「新串文」）。
//! - 發文框在無障礙樹是 role=textbox，第 1 則佔位文字「有什麼新鮮事？」，第 2 則起「傳達更多想法……」。
//! - 「新增到串文」在目前最後一則空白時 disabled，有字才啟用；實測已加到第 3 則，每則發文框相同，
//!   以對話框內第 1／2／3 個 textbox 區分。
//! - 網上既有做法（Playwright）寫第一則是 `div[contenteditable="true"]`，第二則起會出現多個，
//!   要選最後一個；本檔沿用此寫法，但程式會先試 contenteditable，找不到才退到 textarea／role=textbox，
//!   讀回時也按元素 tag 決定用 `value` 還是 `innerText`。
//!
//! 已驗證（2026-12-11 使用者 Console 實測）：
//! - 發文框是 `<div contenteditable="true">`（回傳 `DIV:true`），對話框內只有 1 個；
//!   程式仍保留 textarea／role=textbox 當備援，Threads 改版時才用得上。
//! - 對話框內 `input[type="file"]` 有 1 個，附圖欄位存在。
//!
//! 縮圖 `img[src^="blob:"]` 計數：
//! - 成功路徑已驗證（2026-12-18 使用者用 v0.15.13 實際發文，圖有附上、程式沒有誤判停下）。
//! - 失敗路徑未驗證（附不上圖時靠縮圖計數不足停下回報、保留分頁、不假裝附圖成功；
//!   還沒在實機觸發過，目前只有程式邏輯）。
//!
//! 本檔刻意沒有發佈鍵的選擇器：程式絕不點「發佈」，只點「新增到串文」（加一則，不是發佈）。

/// 發文頁（自開分頁直接開首頁，再點「新串文」開對話框；Threads 沒有像 X 那樣的 /compose 直連）
pub const COMPOSE_URL: &str = "https://www.threads.com/";
/// 開對話框的入口名稱（2026-12-11 實機回報後確認：左下角是只有「＋」圖示、沒有可見文字的
/// 圖示按鈕，名稱只在 aria-label；找入口時要比對 aria-label，不能只找可見文字）
pub const COMPOSE_ENTRY_TEXT: &str = "新串文";
/// 發文框候選 selector，依序試（第一個有命中的才用）
pub const EDITOR_SELECTORS: [&str; 3] = [
    r#"div[contenteditable="true"]"#,
    "textarea",
    r#"[role="textbox"]"#,
];
/// 加一則串文的按鈕文字（不是發佈鍵）
pub const ADD_TO_THREAD_TEXT: &str = "新增到串文";
/// 附圖用的檔案欄位（`multiple`）；用 `DOM.setFileInputFiles` 傳 Windows 路徑
/// （2026-12-11 使用者 Console 實測：對話框內有 1 個）
pub const FILE_INPUT: &str = r#"input[type="file"]"#;
/// 附圖上傳完成後出現的縮圖（沿用 X 版的寫法；成功路徑 2026-12-18 實際發文已驗證，失敗路徑未驗證）
pub const ATTACHMENT_IMAGES: &str = r#"img[src^="blob:"]"#;
/// 網址出現這些路徑就判定未登入（不嘗試登入）
pub const LOGIN_PATHS: [&str; 2] = ["/login", "/i/flow/login"];
/// 開頁後等「新串文」入口與發文框出現的秒數；超過就回報找不到入口（不等於未登入）
pub const COMPOSE_WAIT_SECS: u64 = 15;
