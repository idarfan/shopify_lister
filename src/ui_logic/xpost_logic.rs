//! 「填入 X 發文」／「填入 Threads 發文」的確認文案與送出邏輯
//! （v0.9.0 換 Tauri 時從 egui 預覽視窗搬出，文字與行為不變）：
//! 確認框送出的是按下填入鍵當下的快照；填完就停、絕不發佈。

use crate::bridge::WorkerCmd;
use crate::db::x_posts_store::{duplicate_notice, PriorFills};
use crate::models::normalize_amazon_url;
use std::sync::mpsc::Sender;

/// X 確認框送出的內容：按下「填入 X 分頁」當下的快照，確認框開著時預覽不能改
#[derive(Debug, Clone, PartialEq)]
pub struct PendingFill {
    pub text: String,
    pub images: Vec<String>,
}

/// X 確認框的說明文字
pub fn confirm_message(p: &PendingFill, prior: Option<&PriorFills>) -> String {
    let mut msg = format!(
        "要開一個新的 X 分頁，逐字填入這篇團購文（{} 字、{} 張圖）嗎？\n程式填好就停，不會發佈；發佈請你自己到 X 分頁按 Post。",
        p.text.chars().count(),
        p.images.len()
    );
    if let Some(prior) = prior {
        msg.push_str("\n\n⚠ ");
        msg.push_str(&duplicate_notice(prior));
    }
    msg
}

/// Threads 確認框送出的內容：按下「填入 Threads 分頁」當下的快照，確認框開著時預覽不能改
#[derive(Debug, Clone, PartialEq)]
pub struct ThreadsPendingFill {
    pub chunks: Vec<String>,
    pub images: Vec<String>,
}

/// Threads 確認框的說明文字
pub fn threads_confirm_message(p: &ThreadsPendingFill) -> String {
    format!(
        "要開一個新的 Threads 分頁，逐則填入這串團購文（共 {} 則、{} 張圖，第一則附圖）嗎？\n程式填好就停，不會發佈；發佈請你自己到 Threads 分頁按「發佈」。",
        p.chunks.len(),
        p.images.len()
    )
}

/// 送出填入指令；送不出去（背景工作已結束）就不進入「填入中」，避免按鍵一直停用（P3 r1 質詢 3）
pub fn dispatch_fill(tx: &Sender<WorkerCmd>, cmd: WorkerCmd) -> (bool, String) {
    match tx.send(cmd) {
        Ok(()) => (true, "⏳ 正在開 X 分頁並逐字填入團購文（不會自動發佈）...".to_owned()),
        Err(_) => (false, "❌ 背景工作已停止，無法填入 X；請重開本程式".to_owned()),
    }
}

/// Threads 版送出：狀態文字把 X 換成 Threads（與舊版相同的做法）
pub fn dispatch_threads_fill(tx: &Sender<WorkerCmd>, cmd: WorkerCmd) -> (bool, String) {
    let (filling, status) = dispatch_fill(tx, cmd);
    (filling, status.replace("X 發文", "Threads 串文").replace("X 分頁", "Threads 分頁"))
}

/// 填入結束的狀態列文字：結果若不是目前編輯器的商品（填入途中換了商品），註明是哪件
pub fn filled_status(product_key: &str, res: Result<String, String>, current_url: &str) -> String {
    let text = res.unwrap_or_else(|e| format!("❌ {e}"));
    if normalize_amazon_url(current_url) == product_key {
        text
    } else {
        format!("{text}（這是先前那件商品的填入結果：{product_key}）")
    }
}

/// 移除第 `idx` 張後的新清單（不改原清單）；圖片清單「移除這張」用
pub fn without_image(urls: &[String], idx: usize) -> Vec<String> {
    urls.iter()
        .enumerate()
        .filter(|(i, _)| *i != idx)
        .map(|(_, u)| u.clone())
        .collect()
}

#[cfg(test)]
#[path = "xpost_logic_tests.rs"]
mod tests;

#[cfg(test)]
mod image_list_tests {
    use super::without_image;

    #[test]
    fn removing_keeps_order_and_original() {
        let urls: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(without_image(&urls, 1), ["a", "c"]);
        assert_eq!(without_image(&urls, 9), urls, "超出範圍不動");
        assert_eq!(urls.len(), 3, "原清單不變");
    }
}
