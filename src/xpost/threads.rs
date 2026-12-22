//! Threads 團購文切分（threads-post-spec T1）。
//! 沿用 X 版 `template::render` 的同一份長文，再按行切成多則 Threads 串文。
//! 硬限制（2026-12-11 查到，2026-12-11 再次以 Meta 開發者文件核對）：
//! - 每則 500 字元；emoji 按 UTF-8 位元組計（常見 emoji 佔 4，愛心佔 6，家族 emoji 佔 25），
//!   中文一個字算 1。切分時同時算字元數與 emoji 位元組，取嚴者；中文計數最終以 App 實測為準。
//! - 一則最多 20 張圖片／影片（2024-09 起由 10 張放寬到 20 張），單張圖片 JPEG/PNG 上限 8MB、
//!   寬 320–1440px；影片 MP4/MOV 上限 5 分鐘、1GB。
//! - 一則最多 5 個不同連結；2025-12-22 起超過 5 個連結的貼文會被拒絕。
//! - 一則最多 1 個主題標籤（1–50 字元）；圖片／影片替代文字上限 1000 字元。
//! - API 發文上限 250 則／24 小時，回覆 1000 則／24 小時（App 手動發文不在此限，僅供參考）。
//! - 圖片不佔字數；圖片只放第一則（串文其餘各則不帶圖）。
//!
//! 本模組只做切分與計數，不做瀏覽器自動填入：Threads 網頁版發文框選擇器尚未實測，
//! 且一次要連發多則、每則回覆上一則，自動填入待使用者裁示後再做（spec T2 只做預覽＋複製）。

/// 每則上限（字元，emoji 按 UTF-8 位元組計）
pub const THREADS_LIMIT: usize = 500;
/// 每則最多圖片／影片數
pub const THREADS_MAX_IMAGES: usize = 20;
/// 每則最多不同連結數
pub const THREADS_MAX_LINKS: usize = 5;

/// Threads 計數：一般字算 1，emoji 算 UTF-8 位元組數。
/// 與 X 的加權不同：X 的中日韓算 2，Threads 的中文算 1（公開資料說法一致的部分；
/// 若 App 實測發現中文另有算法，再改這裡，不要改切分邏輯）。
pub fn threads_len(text: &str) -> usize {
    let mut total = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if is_emoji(c) {
            total += c.len_utf8();
            absorb_emoji_tail(&mut chars);
        } else {
            total += 1;
        }
    }
    total
}

/// 開場白檢查（P50）也用這個判斷 emoji
pub(crate) fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF
        | 0x2600..=0x27BF
        | 0x2B00..=0x2BFF
        | 0x1FC00..=0x1FFFF)
}

fn absorb_emoji_tail(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    while let Some(&n) = chars.peek() {
        if matches!(n as u32, 0x1F3FB..=0x1F3FF | 0xFE0F) {
            chars.next();
        } else if n == '\u{200D}' {
            chars.next();
            if chars.peek().is_some_and(|&e| is_emoji(e)) {
                chars.next();
            }
        } else {
            break;
        }
    }
}

/// 把 X 版渲染好的長文切成 Threads 串文。
/// - 切分單位是「行」：一行放不下才在句號／逗號／空白處斷開，絕不在詞中間硬切；
///   單行本身超過上限才允許斷句，仍超標時最後才按字元硬切（emoji 不拆散）。
/// - 空行去掉；空段整段拿掉（與 X 版 render_list 的做法一致）。
/// - 每則結尾加 `（1/n）` 編號，編號長度先預留，所以切分時每則上限用 500 - 8。
/// - 回傳的每一則都不含編號以外的多餘空白；輸入為空時回傳空 Vec。
pub fn split_threads(rendered: &str) -> Vec<String> {
    number_chunks(split_unnumbered(rendered))
}

/// 「（12/34）」這類編號預留後，每則可用的字數
pub(crate) const CHUNK_LIMIT: usize = THREADS_LIMIT - 8;

/// 每則結尾加 `（i/n）` 編號
pub(crate) fn number_chunks(chunks: Vec<String>) -> Vec<String> {
    let total = chunks.len();
    chunks
        .into_iter()
        .enumerate()
        .map(|(i, c)| format!("{}（{}/{}）", c, i + 1, total))
        .collect()
}

/// 切分但不加編號（每則上限 CHUNK_LIMIT）；附連結段（threads_link）要先切再插入、最後才編號
pub(crate) fn split_unnumbered(rendered: &str) -> Vec<String> {
    // 送出前整理與 X 版一致：{適用情境} 沒填時的提示行整行刪掉，不可填進 Threads
    // （2026-12-11 實機發文漏出提示行：Threads 路徑先前沒跑 finalize）。
    let rendered = &super::template::finalize(rendered);
    let limit = CHUNK_LIMIT;
    let mut chunks: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0usize;
    let push_line = |chunks: &mut Vec<String>, cur: &mut String, cur_len: &mut usize, line: &str| {
        let line_len = threads_len(line);
        if *cur_len > 0 && *cur_len + 1 + line_len > limit {
            chunks.push(std::mem::take(cur));
            *cur_len = 0;
        }
        if !cur.is_empty() {
            cur.push('\n');
            *cur_len += 1;
        }
        cur.push_str(line);
        *cur_len += line_len;
    };
    for raw_line in rendered.lines() {
        let line = raw_line.trim_end();
        if line.trim().is_empty() {
            continue;
        }
        if threads_len(line) <= limit {
            push_line(&mut chunks, &mut cur, &mut cur_len, line);
        } else {
            // 單行超長：先在句號／逗號／空白處斷開
            for piece in split_long_line(line, limit) {
                push_line(&mut chunks, &mut cur, &mut cur_len, &piece);
            }
        }
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }
    chunks
}

/// 單行超長時的斷句：優先在句號／逗號／空白後斷，斷不開才按字元硬切（不拆 emoji 組合）。
fn split_long_line(line: &str, limit: usize) -> Vec<String> {
    const BREAK_AFTER: [char; 10] = ['。', '！', '？', '；', '，', '、', ',', '!', '?', ' '];
    let mut pieces: Vec<String> = Vec::new();
    let mut cur_len = 0usize;
    // 按字元走，遇到可斷點就記住最後一個可斷位置
    let chars: Vec<char> = line.chars().collect();
    let mut start = 0usize;
    let mut last_break: Option<usize> = None; // chars 下標（斷點之後的位置）
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        let w = if is_emoji(c) { c.len_utf8() } else { 1 };
        // 先看這一字加進去會不會超標
        if cur_len + w > limit && cur_len > 0 {
            let cut = last_break.unwrap_or(i);
            let end = if cut > start { cut } else { i };
            pieces.push(chars[start..end].iter().collect());
            start = end;
            // 跳過斷點處的空白
            while start < chars.len() && chars[start] == ' ' {
                start += 1;
            }
            cur_len = 0;
            last_break = None;
            // 重新從 start 開始算這一字（不推進 i，讓迴圈重算）
            i = start;
            continue;
        }
        cur_len += w;
        if BREAK_AFTER.contains(&c) {
            last_break = Some(i + 1);
        }
        i += 1;
    }
    if start < chars.len() {
        pieces.push(chars[start..].iter().collect());
    }
    pieces.retain(|p| !p.trim().is_empty());
    pieces
}

/// 一則裡的不同連結數（P49，Threads 一則最多 [`THREADS_MAX_LINKS`] 個不同連結）。
/// 只認 `http://`／`https://` 開頭的網址：網址遇到空白或非 ASCII 字（全形標點、中文）就結束，
/// 結尾的半形標點 `.,;:!?)]}'"` 不算進網址；同一個網址出現多次只算一次。
/// 沒有 http 開頭的裸網域（例如 `example.com`）不算：Threads 是否把它當連結未實測。
pub fn link_count(text: &str) -> usize {
    let mut seen: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(start) = find_scheme(rest) {
        let tail = &rest[start..];
        let end = tail
            .find(|c: char| c.is_whitespace() || !c.is_ascii())
            .unwrap_or(tail.len());
        let url = tail[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"']);
        if !seen.contains(&url) {
            seen.push(url);
        }
        rest = &tail[end.max(1)..];
    }
    seen.len()
}

fn find_scheme(text: &str) -> Option<usize> {
    match (text.find("http://"), text.find("https://")) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
#[path = "threads_tests.rs"]
mod tests;
