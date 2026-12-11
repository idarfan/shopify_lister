//! 審閱頁「🔁 重翻這張」（裁示 55）：只重翻一張圖（呼叫 Claude 一次），其他圖不動。
//! 使用者：「沒有問題的為什麼要整批重翻?」——原本只有整批重翻。
//! 按下先確認；做完留在審閱頁圖片分頁，結果顯示在那張圖上方。

use super::review::ReviewState;
use super::translate_buttons::confirm_window;
use super::translate_state::TranslateJob;
use super::{ShopifyListerApp, WorkerCmd};
use eframe::egui;

/// 要重翻的那張圖
#[derive(Debug, Clone, PartialEq)]
pub(super) struct OneImage {
    /// 商品網址
    pub url: String,
    /// 整份圖片清單（image_text 依整份重建，其他圖的譯文不會被清掉）
    pub urls: Vec<String>,
    pub image_url: String,
    pub image_id: i64,
    pub idx: i64,
}

/// 確認視窗的說明
pub(super) fn confirm_lines(idx: i64) -> [String; 2] {
    [
        format!("只重翻圖 {idx}（呼叫 Claude 一次，約 12 秒，會用到 Claude 額度）；其他圖不動。"),
        "這張圖的譯文修改、確認、取消（用原圖）與「併入說明」勾選會被新的翻譯覆蓋；已上傳的翻譯圖保留。".to_owned(),
    ]
}

impl ShopifyListerApp {
    pub(super) fn render_one_image_confirm(&mut self, ctx: &egui::Context) {
        let Some(one) = self.confirm_one_image.clone() else { return };
        let lines = confirm_lines(one.idx);
        let refs = [lines[0].as_str(), lines[1].as_str()];
        match confirm_window(ctx, &format!("確認重翻圖 {}", one.idx), &refs, "重翻這張", "取消") {
            Some(true) => {
                self.confirm_one_image = None;
                self.is_translating = true;
                self.translate_job = Some(TranslateJob::Images);
                self.status_text = format!("⏳ 正在重翻圖 {}...", one.idx);
                self.retranslating_image = Some(one.image_id);
                let _ = self.cmd_tx.send(WorkerCmd::TranslateImages { url: one.url, image_urls: one.urls, force: true, only: Some(one.image_url) });
            }
            Some(false) => {
                self.confirm_one_image = None;
                self.status_text = format!("已取消重翻圖 {}。", one.idx);
            }
            None => {}
        }
    }

    /// 翻譯做完：單張重翻就留在圖片分頁、結果標在那張圖上方；其他翻譯照舊整頁重新載入
    pub(super) fn review_after_translate(&mut self, status: &str) -> Option<ReviewState> {
        let image_id = self.retranslating_image.take()?;
        let state = self.review.as_ref()?;
        Some(super::review::reload_images(state, image_id, status))
    }
}

#[cfg(test)]
#[path = "review_retranslate_tests.rs"]
mod tests;
