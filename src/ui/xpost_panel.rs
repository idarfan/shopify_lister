//! 「填入 X 發文」按鍵與預覽視窗（x-post-spec P2）。
//! - 按鍵在「前往翻譯審閱」右邊；文字段沒全部 approved、或沒有翻譯好的圖時停用，滑鼠移上去顯示原因。
//! - 預覽視窗：品名、售價由使用者手填（使用者裁示：之後再說；輸入框只放灰色提示，不放預設值）；
//!   預覽可直接修改，即時顯示加權字數（以 X 發文框為準）與禁止事項；附圖只列翻譯好的圖，預設勾前 20 張。
//! - 「填入 X 分頁」由 P3 實作（CDP 自開分頁填入，絕不點發佈）。

use super::{ShopifyListerApp, WorkerCmd};
use crate::db::image_text_store::{list_images, load_blocks};
use crate::db::translation_store::{load_sections, SectionRow};
use crate::db::x_posts_store::{duplicate_notice, prior_fills, PriorFills};
use crate::db::{open_db, DB_PATH};
use std::sync::mpsc::Sender;
use crate::models::normalize_amazon_url;
use crate::xpost::config::XPostConfig;
use crate::xpost::gate::{button_gate, candidate_images, default_selection, fill_blockers, toggle, Candidates, PostImage};
use crate::xpost::template::{evaluate, finalize, render, PostInput};
use super::xpost_options::render_options;
use eframe::egui;
use std::path::{Path, PathBuf};

const THUMB: f32 = 140.0;
/// 預覽框高度上限（點）
const PREVIEW_HEIGHT: f32 = 320.0;
const RED: egui::Color32 = egui::Color32::from_rgb(200, 40, 40);
const AMBER: egui::Color32 = egui::Color32::from_rgb(180, 110, 0);
const GREEN: egui::Color32 = egui::Color32::from_rgb(20, 130, 60);

/// 按鍵啟用條件的快取：網址、圖片清單、狀態列文字沒變就不重查 DB
pub(super) struct GateCache {
    key: (String, Vec<String>, String),
    result: Result<(), String>,
}

/// 預覽視窗的狀態
pub(super) struct XPostState {
    /// 這個預覽屬於哪件商品（P2 r1 質詢 1：換商品就關閉；填入與紀錄都以這個為準）
    product_key: String,
    config: XPostConfig,
    input: PostInput,
    preview: String,
    /// 使用者直接改過預覽：欄位變動時不自動覆蓋，改顯示「依欄位重新產生」
    preview_edited: bool,
    images: Vec<PostImage>,
    /// 因圖上還是舊譯文被排除的圖（使用者裁示：排除並提醒）
    stale_notes: Vec<String>,
    selected: Vec<bool>,
    notice: Option<String>,
    /// x_posts 已有紀錄時的重複提醒（P4）
    prior: Option<PriorFills>,
    /// 預覽手改過後又按了選項按鍵：選擇還沒套用到預覽
    options_pending: bool,
    /// 按了「填入 X 分頁」、等使用者在確認框按確定（P4 使用者裁示：加確認框）
    pending: Option<PendingFill>,
}

/// 確認框送出的內容：按下「填入 X 分頁」當下的快照，確認框開著時預覽不能改
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PendingFill {
    pub text: String,
    pub images: Vec<String>,
}

/// 確認框的說明文字
pub(super) fn confirm_message(p: &PendingFill, prior: Option<&PriorFills>) -> String {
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

/// 送出填入指令；送不出去（背景工作已結束）就不進入「填入中」，避免按鍵一直停用（P3 r1 質詢 3）
pub(super) fn dispatch_fill(tx: &Sender<WorkerCmd>, cmd: WorkerCmd) -> (bool, String) {
    match tx.send(cmd) {
        Ok(()) => (true, "⏳ 正在開 X 分頁並逐字填入團購文（不會自動發佈）...".to_owned()),
        Err(_) => (false, "❌ 背景工作已停止，無法填入 X；請重開本程式".to_owned()),
    }
}

fn db_dir() -> PathBuf {
    Path::new(DB_PATH).parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."))
}

/// 從 DB 讀這件商品的譯文段落與翻譯好的圖
fn load_product(url: &str, image_urls: &[String]) -> anyhow::Result<(Vec<SectionRow>, Candidates)> {
    let conn = open_db(Path::new(DB_PATH))?;
    let key = normalize_amazon_url(url);
    let sections = load_sections(&conn, &key)?;
    let stored = list_images(&conn, &key, image_urls)?;
    let blocks = load_blocks(&conn, &stored)?;
    Ok((sections, candidate_images(&stored, &blocks)))
}

fn load_prior(product_key: &str) -> Result<Option<PriorFills>, String> {
    open_db(Path::new(DB_PATH))
        .and_then(|conn| prior_fills(&conn, product_key))
        .map_err(|e| format!("讀取 X 填入紀錄失敗：{e:#}"))
}

fn section_text(sections: &[SectionRow], name: &str) -> String {
    sections.iter().find(|s| s.section == name).map(|s| s.effective().to_owned()).unwrap_or_default()
}

fn file_uri(path: &str) -> String {
    let abs = std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| PathBuf::from(path));
    format!("file://{}", abs.display())
}

impl XPostState {
    fn open(url: &str, image_urls: &[String]) -> Result<Self, String> {
        let config = XPostConfig::load_or_create(&db_dir()).map_err(|e| format!("讀取 X 發文設定檔失敗：{e:#}"))?;
        let (sections, candidates) = load_product(url, image_urls).map_err(|e| format!("讀取商品資料失敗：{e:#}"))?;
        button_gate(&sections, &candidates)?;
        let Candidates { images, stale_notes } = candidates;
        let input = PostInput {
            emoji: config.default_emoji.clone(),
            features: section_text(&sections, "features"),
            specs: section_text(&sections, "specs"),
            image_text: section_text(&sections, "image_text"),
            ..PostInput::default()
        };
        let preview = render(&input, &config);
        let selected = default_selection(images.len(), config.x_max_images);
        let product_key = normalize_amazon_url(url);
        let prior = load_prior(&product_key)?;
        Ok(Self { product_key, config, stale_notes, input, preview, preview_edited: false, images, selected, notice: None, prior, pending: None, options_pending: false })
    }

    fn regenerate(&mut self) {
        self.preview = render(&self.input, &self.config);
        self.preview_edited = false;
        self.options_pending = false;
    }

    fn selected_images(&self) -> Vec<PostImage> {
        self.images.iter().zip(&self.selected).filter(|(_, s)| **s).map(|(i, _)| i.clone()).collect()
    }
}

/// 欄位輸入框：只放灰色提示，不放預設值（P1 r1 質詢 3：提示文字不能被當成已填）
fn field(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str, width: f32) -> bool {
    ui.label(label);
    ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(width)).changed()
}

impl ShopifyListerApp {
    /// 「填入 X 發文」按鍵（放在「前往翻譯審閱」右邊）
    /// blocked：畫面與網址不一致等不能按的原因（使用者裁示 27、30）；None 才檢查譯文與附圖
    pub(super) fn render_x_post_button(&mut self, ui: &mut egui::Ui, url: &str, blocked: Option<&str>) {
        let gate = match blocked {
            Some(reason) => Err(reason.to_owned()),
            None => self.x_post_gate(url),
        };
        let button = egui::Button::new(egui::RichText::new("🐦 填入 X 發文").strong().color(egui::Color32::WHITE))
            .fill(egui::Color32::from_rgb(15, 20, 25))
            .min_size(egui::vec2(150.0, 40.0));
        let enabled = gate.is_ok() && !self.is_busy && !self.is_translating;
        let response = ui.add_enabled(enabled, button);
        let response = match &gate {
            Err(reason) => response.on_disabled_hover_text(reason),
            Ok(()) => response.on_hover_text("產生團購文預覽，確認後填入 X（不會自動發佈）"),
        };
        // 2026-12-11：不能按的原因只放在 hover 提示裡，使用者看不到才以為按鍵壞了。
        // 改成直接顯示在按鈕旁邊（只顯示第一行，完整原因仍留在 hover 提示裡）。
        if let Err(reason) = &gate {
            let first = reason.lines().next().unwrap_or(reason.as_str());
            ui.label(egui::RichText::new(format!("⛔ {first}")).small().color(RED));
        }
        if response.clicked() {
            match XPostState::open(url, &self.image_urls) {
                Ok(state) => self.x_post = Some(state),
                Err(e) => self.status_text = format!("❌ {e}"),
            }
        }
    }

    pub(super) fn x_post_gate(&mut self, url: &str) -> Result<(), String> {
        let key = (url.to_owned(), self.image_urls.clone(), self.status_text.clone());
        if let Some(cache) = self.x_post_gate.as_ref().filter(|c| c.key == key) {
            return cache.result.clone();
        }
        let result = load_product(url, &self.image_urls)
            .map_err(|e| format!("讀取商品資料失敗：{e:#}"))
            .and_then(|(sections, candidates)| button_gate(&sections, &candidates));
        self.x_post_gate = Some(GateCache { key, result: result.clone() });
        result
    }

    /// 預覽視窗（每個畫面呼叫一次）
    pub(super) fn render_x_post_window(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.x_post.take() else { return };
        // 換了商品：關閉預覽，避免把舊商品的貼文填到 X 或記到新商品上（P2 r1 質詢 1）
        if normalize_amazon_url(self.amazon_url.trim()) != state.product_key {
            self.status_text = "ℹ️ 已換商品，關閉了上一件商品的 X 發文預覽".to_owned();
            return;
        }
        let mut open = true;
        let mut fill = false;
        let filling = self.x_filling;
        let confirming = state.pending.is_some();
        egui::Window::new("🐦 填入 X 發文（預覽）")
            .open(&mut open)
            .default_size([900.0, 700.0])
            .vscroll(true)
            .show(ctx, |ui| {
                // 確認框開著時預覽整個停用，確保送出的就是確認框裡說的內容
                ui.add_enabled_ui(!confirming, |ui| fill = render_body(ui, &mut state, filling));
            });
        if fill && state.pending.is_none() {
            let images = state.selected_images().iter().map(|i| i.path.clone()).collect();
            state.pending = Some(PendingFill { text: finalize(&state.preview), images });
        }
        if state.pending.is_some() && self.render_confirm(ctx, &mut state) {
            self.send_fill(&mut state);
        }
        if open {
            self.x_post = Some(state);
        }
    }

    /// 確認框；回傳 true＝使用者按了「確定填入」
    fn render_confirm(&mut self, ctx: &egui::Context, state: &mut XPostState) -> bool {
        let Some(pending) = &state.pending else { return false };
        let msg = confirm_message(pending, state.prior.as_ref());
        let (mut ok, mut cancel) = (false, false);
        egui::Window::new("確認填入 X")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(msg);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ok = ui.push_id("xpost_confirm_ok", |ui| ui.add_enabled(!self.x_filling, egui::Button::new("✅ 確定填入"))).inner.clicked();
                    cancel = ui.push_id("xpost_confirm_cancel", |ui| ui.button("取消")).inner.clicked();
                });
            });
        if cancel {
            state.pending = None;
        }
        ok
    }

    /// 防重複觸發（P2 r1 質詢 2）：填入中不再送出；一次確定只送一次
    fn send_fill(&mut self, state: &mut XPostState) {
        let Some(p) = state.pending.take() else { return };
        if self.x_filling {
            return;
        }
        let cmd = WorkerCmd::FillXPost { product_key: state.product_key.clone(), text: p.text, images: p.images, max_image_bytes: state.config.x_image_max_bytes };
        let (filling, status) = dispatch_fill(&self.cmd_tx, cmd);
        self.x_filling = filling;
        self.status_text = status;
    }

    /// 填入成功後重讀紀錄，預覽還開著時立刻出現重複提醒
    pub(super) fn refresh_x_prior(&mut self, product_key: &str) {
        if let Some(state) = self.x_post.as_mut().filter(|s| s.product_key == product_key) {
            match load_prior(product_key) {
                Ok(prior) => state.prior = prior,
                Err(e) => state.notice = Some(e),
            }
        }
    }
}

/// 視窗內容；回傳 true＝使用者按了「填入 X 分頁」
fn render_body(ui: &mut egui::Ui, s: &mut XPostState, filling: bool) -> bool {
    if let Some(prior) = &s.prior {
        ui.label(egui::RichText::new(format!("⚠ {}", duplicate_notice(prior))).color(AMBER).strong());
        ui.separator();
    }
    let mut changed = false;
    egui::Grid::new("xpost_fields").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
        changed |= field(ui, "emoji", &mut s.input.emoji, "🎉", 80.0);
        ui.end_row();
        changed |= field(ui, "品名規格（標題行）", &mut s.input.title_spec, "例：可果美 蔬菜湯 160g×16袋（必填）", 500.0);
        ui.end_row();
        changed |= field(ui, "品名", &mut s.input.name, "例：可果美 蔬菜湯（必填）", 500.0);
        ui.end_row();
        changed |= field(ui, "台幣售價", &mut s.input.price_twd, "選填；只填數字，例：2397。私訊告知價格的商品留空", 160.0);
        ui.end_row();
        changed |= field(ui, "適用情境", &mut s.input.scenario, "選填；沒填就不會出現這一行", 500.0);
        ui.end_row();
    });
    if changed && !s.preview_edited {
        s.regenerate();
    }
    if s.preview_edited && ui.button("🔄 依上方欄位重新產生預覽（會蓋掉你在預覽裡的修改）").clicked() {
        s.regenerate();
    }
    ui.separator();
    ui.label(egui::RichText::new("預覽（可直接修改；送出時沒填的適用情境提示行會自動刪掉）").strong());
    // 預覽框固定高度、自己捲動，字數與附圖才不會被擠出視窗
    egui::ScrollArea::vertical().id_salt("xpost_preview").max_height(PREVIEW_HEIGHT).show(ui, |ui| {
        let edit = egui::TextEdit::multiline(&mut s.preview).desired_rows(14).desired_width(f32::INFINITY);
        if ui.add(edit).changed() {
            s.preview_edited = true;
        }
    });
    let final_text = finalize(&s.preview);
    let eval = evaluate(&final_text, &s.input, &s.config);
    let color = if eval.over_limit() { RED } else { GREEN };
    ui.label(egui::RichText::new(format!("加權字數 {} / {}（中文、emoji 算 2，網址算 23；以 X 發文框為準）", eval.weighted, eval.limit)).color(color));
    // 6 個選項按鍵（使用者裁示 14、15）：預覽沒手改過就立刻重新產生；手改過則保留修改，靠上方「依欄位重新產生」套用
    if render_options(ui, &mut s.input) {
        if s.preview_edited {
            s.options_pending = true;
        } else {
            s.regenerate();
        }
    }
    if s.options_pending {
        ui.label(egui::RichText::new("⚠ 你改過預覽，按鍵的選擇還沒套用：請按上方「🔄 依上方欄位重新產生預覽」").color(AMBER));
    }
    for n in &eval.notes {
        ui.label(egui::RichText::new(format!("⚠ {n}")).color(AMBER));
    }
    // 問題清單＋填入鍵放在附圖上方（P4 實測：放在附圖下方時，1920×991 的畫面一打開看不到，要自己往下捲）
    let blockers = fill_blockers(&eval, s.selected.iter().filter(|x| **x).count());
    for b in &blockers {
        ui.label(egui::RichText::new(format!("❌ {b}")).color(RED));
    }
    ui.add_space(6.0);
    let button = egui::Button::new(egui::RichText::new("🐦 填入 X 分頁（開新分頁填好就停，發佈請自己按）").strong().color(egui::Color32::WHITE))
        .fill(egui::Color32::from_rgb(15, 20, 25))
        .min_size(egui::vec2(360.0, 40.0));
    // 固定 id：上方的問題清單行數會變，自動 id 會跟著位移；填入鍵用固定 id，避免別的控制項的點擊落到它身上
    let fill = ui.push_id("xpost_fill_button", |ui| ui.add_enabled(blockers.is_empty() && !filling, button).clicked()).inner;
    ui.separator();
    render_images(ui, s);
    fill
}

fn render_images(ui: &mut egui::Ui, s: &mut XPostState) {
    let count = s.selected.iter().filter(|x| **x).count();
    ui.label(egui::RichText::new(format!("附圖（只列翻譯好的圖；已勾 {} / 最多 {} 張）", count, s.config.x_max_images)).strong());
    for note in &s.stale_notes {
        ui.label(egui::RichText::new(format!("⚠ {note}")).color(AMBER));
    }
    if let Some(n) = &s.notice {
        ui.label(egui::RichText::new(format!("⚠ {n}")).color(RED));
    }
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        for (i, img) in s.images.iter().enumerate() {
            // 每張圖用圖號當固定 id（勾選狀態改變不影響別的控制項的 id）
            ui.push_id(("xpost_image", img.idx), |ui| ui.vertical(|ui| {
                ui.add(egui::Image::new(file_uri(&img.path)).fit_to_exact_size(egui::vec2(THUMB, THUMB)).maintain_aspect_ratio(true));
                let tag = if img.uploaded { "上傳的翻譯圖" } else { "換字圖" };
                let mut on = s.selected[i];
                if ui.checkbox(&mut on, format!("圖 {}（{}）", img.idx, tag)).changed() {
                    clicked = Some(i);
                }
            }));
        }
    });
    if let Some(i) = clicked {
        match toggle(&s.selected, i, s.config.x_max_images) {
            Ok(next) => {
                s.selected = next;
                s.notice = None;
            }
            Err(e) => s.notice = Some(e),
        }
    }
}

/// 填入結束的狀態列文字：結果若不是目前編輯器的商品（填入途中換了商品），註明是哪件
pub(super) fn filled_status(product_key: &str, res: Result<String, String>, current_url: &str) -> String {
    let text = res.unwrap_or_else(|e| format!("❌ {e}"));
    if normalize_amazon_url(current_url) == product_key {
        text
    } else {
        format!("{text}（這是先前那件商品的填入結果：{product_key}）")
    }
}

#[cfg(test)]
#[path = "xpost_panel_tests.rs"]
mod tests;
