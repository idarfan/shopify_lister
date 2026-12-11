//! 網址列下方的翻譯按鈕列與確認視窗（translation-spec P4／P5／P6）。
//! 使用者裁示：文字有修改時重翻先確認；圖片全部翻過時，「翻譯圖片」先確認再整批重翻（不做單張重翻）。

use super::review::RED;
use super::translate_state::{image_look, running_hint, text_look, ImageProgress, TranslateJob, REVIEW_RGB};
use super::{ActiveTab, ShopifyListerApp, WorkerCmd};
use crate::db::image_text_store::list_images;
use crate::db::translation_store::{has_text_edits, text_translation_done};
use crate::db::{open_db, DB_PATH};
use crate::models::normalize_amazon_url;
use eframe::egui;
use std::path::Path;

fn colored_button(text: &str, rgb: (u8, u8, u8), width: f32) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_owned()).strong().color(egui::Color32::WHITE))
        .fill(egui::Color32::from_rgb(rgb.0, rgb.1, rgb.2))
        .min_size(egui::vec2(width, 40.0))
}

/// 按鈕三態用的翻譯進度；`url`／`urls` 是讀的時候的網址與圖片清單，變了就重讀
#[derive(Debug, Clone)]
pub(super) struct TranslateProgress {
    url: String,
    urls: Vec<String>,
    text_done: bool,
    images: ImageProgress,
}

/// 讀 DB 的翻譯進度；讀不到當作未翻譯（按鈕仍可按，按了照常翻）
fn read_progress(url: &str, urls: &[String]) -> TranslateProgress {
    let key = normalize_amazon_url(url);
    let conn = open_db(Path::new(DB_PATH)).ok();
    let text_done = conn.as_ref().and_then(|c| text_translation_done(c, &key).ok()).unwrap_or(false);
    let images = conn
        .as_ref()
        .and_then(|c| list_images(c, &key, urls).ok())
        .map(|list| ImageProgress { stored: list.len(), translated: list.iter().filter(|i| i.text_translated).count() })
        .unwrap_or_default();
    TranslateProgress { url: url.to_owned(), urls: urls.to_vec(), text_done, images }
}

/// 兩個按鈕的確認視窗；回傳 Some(true)＝確認、Some(false)＝取消
pub(super) fn confirm_window(ctx: &egui::Context, title: &str, lines: &[&str], yes: &str, no: &str) -> Option<bool> {
    let mut decision = None;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            for line in lines {
                ui.label(*line);
            }
            ui.horizontal(|ui| {
                if ui.button(egui::RichText::new(yes).color(RED)).clicked() {
                    decision = Some(true);
                }
                if ui.button(no).clicked() {
                    decision = Some(false);
                }
            });
        });
    decision
}

/// 畫面上沒有商品資料時說明為什麼不能按
const NO_PRODUCT_HINT: &str = "畫面上沒有商品資料：先貼上網址按 Enter 抓到商品";

/// 抓取暫停時說明為什麼不能按（P8c r1 質詢 1：暫停時舊資料已清掉，不再說「上一件商品」）
const PAUSED_HINT: &str = "抓取暫停中：先「再等一下」抓完或「放棄」";

/// 網址欄已改成別的網址、還沒按 Enter 時說明為什麼不能按（使用者裁示 30）
const URL_CHANGED_HINT: &str = super::scrape_guard::URL_CHANGED_NOTE;

const NO_URL_HINT: &str = "先輸入商品網址";

fn with_hint(resp: egui::Response, reason: Option<&str>) -> egui::Response {
    match reason {
        Some(r) => resp.on_disabled_hover_text(r),
        None => resp,
    }
}

impl ShopifyListerApp {
    /// 網址列下方的翻譯按鈕列：翻譯文字（P4）、翻譯圖片（P5）、前往審閱（P6）
    pub(super) fn render_translate_buttons(&mut self, ui: &mut egui::Ui, url: String, valid_url: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("🌐 翻譯：").strong().size(20.0));
            // 審閱頁重畫中也停用（P7 r1 質詢 1，使用者裁示：全部分頁都停用）
            // 抓取暫停中也停用：畫面還是上一件商品的資料，配新網址會寫出錯配的翻譯（P8 r1 質詢 2，使用者裁示 26）
            // 畫面上沒有商品資料（抓取暫停／失敗／放棄後已清掉）也停用（使用者裁示 27）
            // 網址欄改了還沒按 Enter 也停用（使用者裁示 30）
            let blocked = self.product_block_reason(valid_url);
            let can_translate = !self.is_busy && !self.is_translating && self.rerender_job.is_none() && blocked.is_none();
            // 鎖住的原因：商品狀態優先，其次是另一顆在翻
            let lock_hint = blocked.or(running_hint(self.translate_job));
            let progress = self.progress_for(&url);
            // 裁示 40：三態（未翻譯／翻譯中／已翻譯）各一種底色；已翻譯仍可按（重翻）
            let look = text_look(self.translate_job, progress.text_done);
            let resp = ui.add_enabled(can_translate, colored_button(&look.label, look.rgb, 200.0));
            if with_hint(resp, lock_hint).clicked() {
                self.request_retranslate(url.clone());
            }
            // P5：圖片文字翻譯由使用者觸發（每張圖一次 Claude 呼叫）；先移除不需要的圖就不會翻
            let can_images = can_translate && !self.image_urls.is_empty();
            let look = image_look(self.translate_job, progress.images, self.image_urls.len());
            let resp = ui.add_enabled(can_images, colored_button(&look.label, look.rgb, 220.0));
            if with_hint(resp, lock_hint).clicked() {
                let urls = self.image_urls.clone();
                if progress.images.all_done() {
                    self.confirm_image_retranslate = Some((url.clone(), urls));
                } else {
                    self.start_image_translate(url.clone(), urls, false);
                }
            }
            let resp = ui.add_enabled(blocked.is_none(), colored_button("📝 前往翻譯審閱", REVIEW_RGB, 160.0));
            if with_hint(resp, blocked).clicked() {
                self.active_tab = ActiveTab::Review;
            }
            // x-post-spec P2：放在「前往翻譯審閱」右邊
            self.render_x_post_button(ui, &url, blocked);
            // threads-post-spec T2：放在「填入 X 發文」右邊，啟用條件與 X 相同
            self.render_threads_button(ui, &url, blocked);
        });
    }

    /// 目前網址與圖片清單的翻譯進度；網址或清單變了才重讀 DB（不是每格畫面都讀）
    fn progress_for(&mut self, url: &str) -> TranslateProgress {
        let fresh = self.translate_progress.as_ref().filter(|p| p.url == url && p.urls == self.image_urls);
        let progress = fresh.cloned().unwrap_or_else(|| read_progress(url, &self.image_urls));
        self.translate_progress = Some(progress.clone());
        progress
    }

    /// 這 4 個鍵（翻譯文字、翻譯圖片、前往翻譯審閱、填入 X 發文）不能按的原因；None＝可以按
    fn product_block_reason(&self, valid_url: bool) -> Option<&'static str> {
        if self.scrape_paused.is_some() {
            Some(PAUSED_HINT)
        } else if !self.has_product_data() {
            Some(NO_PRODUCT_HINT)
        } else if self.url_changed_since_load() {
            Some(URL_CHANGED_HINT)
        } else if !valid_url {
            Some(NO_URL_HINT)
        } else {
            None
        }
    }

    fn start_image_translate(&mut self, url: String, image_urls: Vec<String>, force: bool) {
        self.is_translating = true;
        self.translate_job = Some(TranslateJob::Images);
        self.status_text = if force { "⏳ 正在準備整批重翻圖片文字..." } else { "⏳ 正在準備翻譯圖片文字..." }.to_owned();
        let _ = self.cmd_tx.send(WorkerCmd::TranslateImages { url, image_urls, force, only: None });
    }

    /// 「🌐 翻譯文字」／「✅ 文字已翻譯（重翻）」：文字有使用者修改時先確認（會覆蓋修改，使用者裁示）
    pub(super) fn request_retranslate(&mut self, url: String) {
        let edited = open_db(Path::new(DB_PATH))
            .and_then(|c| has_text_edits(&c, &normalize_amazon_url(&url)))
            .unwrap_or(false);
        if edited {
            self.confirm_retranslate = Some(url);
        } else {
            self.start_retranslate(url);
        }
    }

    fn start_retranslate(&mut self, url: String) {
        self.is_translating = true;
        self.translate_job = Some(TranslateJob::Text);
        self.status_text = "⏳ 正在準備重翻商品文字...".to_owned();
        let _ = self.cmd_tx.send(WorkerCmd::Retranslate { url });
    }

    pub(super) fn render_translate_confirms(&mut self, ctx: &egui::Context) {
        if let Some(url) = self.confirm_retranslate.clone() {
            let lines = ["你在「翻譯審閱」改過的文字譯文，重翻後會被新的機器譯文覆蓋。", "確定要重翻嗎？"];
            match confirm_window(ctx, "確認重翻文字", &lines, "覆蓋並重翻", "取消（保留我的修改）") {
                Some(true) => {
                    self.confirm_retranslate = None;
                    self.start_retranslate(url);
                }
                Some(false) => {
                    self.confirm_retranslate = None;
                    self.status_text = "已取消重翻，你的修改保留。".to_owned();
                }
                None => {}
            }
        }
        if let Some((url, urls)) = self.confirm_image_retranslate.clone() {
            let count = format!("這 {} 張圖都已翻過。要整批重翻嗎？（每張約 12 秒，會用到 Claude 額度）", urls.len());
            let lines = [count.as_str(), "重翻會覆蓋你對圖片譯文的修改與「併入說明」勾選；已上傳的翻譯圖保留。"];
            match confirm_window(ctx, "確認整批重翻圖片", &lines, "整批重翻", "取消") {
                Some(true) => {
                    self.confirm_image_retranslate = None;
                    self.start_image_translate(url, urls, true);
                }
                Some(false) => {
                    self.confirm_image_retranslate = None;
                    self.status_text = "已取消重翻圖片。".to_owned();
                }
                None => {}
            }
        }
    }
}
