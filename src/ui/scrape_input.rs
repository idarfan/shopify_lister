//! 網址欄與抓取暫停（規格裁示 22、23，2026-12-08）：
//! - 網址欄改成「貼上完整網址並按 Enter 才抓」：逐字輸入時半截網址不會被當成別的商品去讀 Amazon。
//! - 抓取暫停（沒進度滿 90 秒或遇到驗證碼）時，分頁保留，給「⏳ 再等一下」與「放棄」兩個鍵。

use super::{ShopifyListerApp, WorkerCmd};
use crate::models::asin_from_url;
use eframe::egui;

const ASIN_LEN: usize = 10;
/// 放棄抓取後的狀態列文字（黃色提醒，不是錯誤；使用者裁示 27）
pub const ABANDONED_STATUS: &str = "⚠ 已放棄抓取，保留的分頁已關閉";
/// 清掉商品資料時的重量預設值（和「清空表單」一樣）
const DEFAULT_WEIGHT_KG: f64 = 0.5;
const PAUSE_BG: egui::Color32 = egui::Color32::from_rgb(255, 248, 225);
const PAUSE_FG: egui::Color32 = egui::Color32::from_rgb(170, 110, 0);

/// 抓取中的提示（P8g r1 質詢 1，使用者：「必須出現抓取中的提示」，裁示 32）
/// 開頭用「⏳」：目前字型沒有「🔒」，會顯示成看不清的小圖（P8h r1 質詢 2，使用者：「換」）
pub const SCRAPING_LOCK_NOTE: &str = "⏳ 抓取中：網址欄與商品欄位已鎖定，抓完、暫停或放棄後才能修改";
const LOCK_BG: egui::Color32 = egui::Color32::from_rgb(225, 225, 225);
const LOCK_TEXT: egui::Color32 = egui::Color32::from_rgb(110, 110, 110);
const URL_BG: egui::Color32 = egui::Color32::from_rgb(255, 250, 240);
const LOCK_NOTE_COLOR: egui::Color32 = egui::Color32::from_rgb(170, 110, 0);

/// 網址欄底色：抓取中灰底
pub fn url_field_bg(scraping: bool) -> egui::Color32 {
    if scraping { LOCK_BG } else { URL_BG }
}

/// 網址欄文字色：抓取中變灰
pub fn url_field_text(scraping: bool) -> egui::Color32 {
    if scraping { LOCK_TEXT } else { egui::Color32::BLACK }
}

/// 網址列下方的抓取中提示（不抓取時不佔位置）
pub fn render_scraping_lock_note(ui: &mut egui::Ui, scraping: bool) {
    if scraping {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(SCRAPING_LOCK_NOTE).strong().size(crate::ui::MIN_FONT_SIZE).color(LOCK_NOTE_COLOR));
    }
}

/// 按 Enter 時檢查網址：要是完整的 Amazon 商品頁網址（含 ASIN）或 amzn 短網址
pub fn url_submit_check(url: &str) -> Result<(), String> {
    let u = url.trim();
    if u.is_empty() {
        return Err("請先貼上 Amazon 商品網址再按 Enter".to_owned());
    }
    let http = u.starts_with("http://") || u.starts_with("https://");
    let short = http && (u.contains("amzn.to/") || u.contains("amzn.asia/"));
    // ASIN 是 10 碼英數字；半截網址（例如 9 碼）不算
    let full_asin = asin_from_url(u).is_some_and(|a| a.len() == ASIN_LEN && a.chars().all(|c| c.is_ascii_alphanumeric()));
    if short || (http && u.contains("amazon.co.jp") && full_asin) {
        Ok(())
    } else {
        Err("網址不完整：要貼上完整的 Amazon 商品頁網址（含 /dp/ 商品編號），再按 Enter".to_owned())
    }
}

/// 網址欄這一幀按了 Enter（egui 單行輸入框按 Enter 會失去焦點）
pub fn enter_pressed(ui: &egui::Ui, resp: &egui::Response) -> bool {
    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

impl ShopifyListerApp {
    /// 抓取暫停／失敗／放棄時清掉畫面上的商品資料（使用者裁示 27）：
    /// 不然網址欄是新網址、畫面卻是上一件商品，按翻譯／審閱／填入 X 會錯配。
    /// 網址欄與台幣計價設定（匯率、倍率、運費）保留。
    pub(super) fn clear_product_data(&mut self) {
        self.edited_title.clear();
        self.description_text.clear();
        self.price_jpy = 0.0;
        self.weight_kg = DEFAULT_WEIGHT_KG;
        self.image_urls.clear();
        self.original_image_urls.clear();
        self.shopify_field_overrides.clear();
        self.source_label = None;
        self.editing_id = None;
        self.original_title_for_delete = None;
        self.last_loaded_from_cache = false;
        self.review = None;
        self.forget_loaded_product();
    }

    /// 畫面上有商品資料（標題或圖片）
    pub(super) fn has_product_data(&self) -> bool {
        !self.edited_title.trim().is_empty() || !self.image_urls.is_empty()
    }

    /// 抓取暫停時顯示說明與兩個鍵
    pub(super) fn render_scrape_pause(&mut self, ui: &mut egui::Ui) {
        let Some(msg) = self.scrape_paused.clone() else { return };
        egui::Frame::none()
            .fill(PAUSE_BG)
            .stroke(egui::Stroke::new(1.5_f32, PAUSE_FG))
            .rounding(6.0)
            .inner_margin(egui::Margin::same(10.0))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(format!("⏸ {msg}")).strong().color(PAUSE_FG));
                ui.horizontal(|ui| {
                    if ui.button(egui::RichText::new("⏳ 再等一下").strong()).on_hover_text("在同一個分頁繼續等，不會重新向 Amazon 要求頁面").clicked() {
                        self.scrape_paused = None;
                        self.is_busy = true;
                        self.scraping = true;
                        self.status_text = "⏳ 繼續等同一個 Amazon 分頁...".to_owned();
                        let _ = self.cmd_tx.send(WorkerCmd::ScrapeResume);
                    }
                    if ui.button("放棄（關掉那個分頁）").clicked() {
                        self.scrape_paused = None;
                        let _ = self.cmd_tx.send(WorkerCmd::ScrapeAbandon);
                    }
                });
            });
        ui.add_space(6.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 裁示 27：放棄與暫停顯示黃色提醒，不是「done」也不是錯誤
    #[test]
    fn abandon_and_pause_show_as_warning() {
        use super::super::status_bar::{classify, Level};
        assert!(classify(ABANDONED_STATUS) == Level::Warning);
        assert!(!ABANDONED_STATUS.contains("失敗"));
        assert!(classify("⚠ 抓取暫停：頁面已 90 秒沒有新進度（分頁保留中）") == Level::Warning);
    }

    /// 裁示 32：抓取中網址欄外觀和平常不同，提示文字說明已鎖定
    #[test]
    fn scraping_lock_is_visible() {
        assert_ne!(url_field_bg(true), url_field_bg(false));
        assert_ne!(url_field_text(true), url_field_text(false));
        assert!(SCRAPING_LOCK_NOTE.contains("抓取中") && SCRAPING_LOCK_NOTE.contains("鎖定"));
        assert!(SCRAPING_LOCK_NOTE.starts_with('⏳'), "字型沒有 🔒，改用 ⏳");
    }

    /// 裁示 23：完整網址才抓
    #[test]
    fn only_complete_urls_are_accepted() {
        assert!(url_submit_check("https://www.amazon.co.jp/dp/B084DRZ4JQ").is_ok());
        assert!(url_submit_check(" https://www.amazon.co.jp/gp/product/B0G2HHNF2D/ref=sw_img_1?th=1 ").is_ok());
        assert!(url_submit_check("https://amzn.asia/d/abc123").is_ok());
        for bad in ["", "https://www.amazon.co.jp/", "https://www.amazon.co.jp/dp/", "www.amazon.co.jp/dp/B084DRZ4JQ", "https://example.com/dp/B084DRZ4JQ", "https://www.amazon.co.jp/dp/B084DRZ4J"] {
            assert!(url_submit_check(bad).is_err(), "{bad:?}");
        }
    }
}
