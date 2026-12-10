//! X 頁面的元素選擇器：X 改版時只改這裡。
//! 2026-12-07 P0 實測：X 已改版，舊的 `tweetTextarea_0`、`fileInput`（data-testid）都不存在；
//! 使用者裁示改用發文對話框內的 textarea 與 file input。
//! 本檔刻意沒有任何發佈鍵的選擇器：程式絕不點發佈。

/// 發文頁（自開分頁直接開這個網址）
pub const COMPOSE_URL: &str = "https://x.com/compose/post";
/// 發文框（普通 textarea，讀回用 `value`）
pub const COMPOSE_TEXTAREA: &str = r#"[role="dialog"] textarea"#;
/// 附圖用的檔案欄位（`multiple`）；用 `DOM.setFileInputFiles` 傳 Windows 路徑
pub const FILE_INPUT: &str = r#"[role="dialog"] input[type="file"]"#;
/// 附圖上傳完成後對話框內出現的縮圖（P0 實測：blob: 預覽圖）
pub const ATTACHMENT_IMAGES: &str = r#"[role="dialog"] img[src^="blob:"], [role="dialog"] img[src*="media"]"#;
/// 網址出現這些路徑就判定未登入（不嘗試登入）
pub const LOGIN_PATHS: [&str; 2] = ["/login", "/i/flow/login"];
/// 開頁後等發文框出現的秒數，超過判定未登入
pub const LOGIN_WAIT_SECS: u64 = 10;
