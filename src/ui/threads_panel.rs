//! 「填入 Threads 發文」按鍵與預覽視窗（threads-post-spec T1／T2＋第二階段自動填入）。
//! 與 X 版共用同一份商品資料、同一份 `PostInput`／範本、同一套啟用條件（全部譯文 approved＋有翻譯好的圖）。
//! 差別只有呈現：X 是一篇長文，Threads 是把同一份渲染結果切成每則 500 字的串文。
//! 自動填入（2026-12-11 偵察後實作）：開自己的 Threads 分頁，逐則填入、第一則附圖，填完就停；
//! 程式絕不發佈；使用者在 Threads 分頁自己按發佈。圖片只放第一則，最多 20 張。
//! 每則複製鍵仍保留：自動填入失敗時可改走複製＋手動發佈。

use super::{xpost_panel::dispatch_fill, ShopifyListerApp, WorkerCmd};
use crate::db::image_text_store::{list_images, load_blocks};
use crate::db::translation_store::{load_sections, SectionRow};
use crate::db::{open_db, DB_PATH};
use crate::models::normalize_amazon_url;
use crate::xpost::config::XPostConfig;
use crate::xpost::gate::{button_gate, candidate_images, Candidates, PostImage};
use crate::xpost::template::{render, PostInput};
use crate::xpost::threads::{split_threads, threads_len, THREADS_LIMIT, THREADS_MAX_IMAGES, THREADS_MAX_LINKS};
use eframe::egui;
use std::path::{Path, PathBuf};

const RED: egui::Color32 = egui::Color32::from_rgb(200, 40, 40);
const GREEN: egui::Color32 = egui::Color32::from_rgb(20, 130, 60);
const AMBER: egui::Color32 = egui::Color32::from_rgb(180, 110, 0);

/// 預覽視窗的狀態
pub(super) struct ThreadsPostState {
    pub product_key: String,
    pub input: PostInput,
    pub config: XPostConfig,
    pub chunks: Vec<String>,
    pub images: Vec<PostImage>,
    pub copied: Option<usize>,
    /// 按了「填入 Threads 分頁」、等使用者在確認框按確定
    pub pending: Option<PendingFill>,
}

/// 確認框送出的內容：按下「填入 Threads 分頁」當下的快照，確認框開著時預覽不能改
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PendingFill {
    pub chunks: Vec<String>,
    pub images: Vec<String>,
}

fn confirm_message(p: &PendingFill) -> String {
    format!(
        "要開一個新的 Threads 分頁，逐則填入這串團購文（共 {} 則、{} 張圖，第一則附圖）嗎？\n程式填好就停，不會發佈；發佈請你自己到 Threads 分頁按「發佈」。",
        p.chunks.len(),
        p.images.len()
    )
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

fn db_dir() -> PathBuf {
    Path::new(DB_PATH)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn load_product(url: &str, image_urls: &[String]) -> anyhow::Result<(Vec<SectionRow>, Candidates)> {
    let conn = open_db(Path::new(DB_PATH))?;
    let key = normalize_amazon_url(url);
    let sections = load_sections(&conn, &key)?;
    let stored = list_images(&conn, &key, image_urls)?;
    let blocks = load_blocks(&conn, &stored)?;
    Ok((sections, candidate_images(&stored, &blocks)))
}

fn section_text(sections: &[SectionRow], name: &str) -> String {
    sections
        .iter()
        .find(|s| s.section == name)
        .map(|s| s.effective().to_owned())
        .unwrap_or_default()
}

impl ThreadsPostState {
    fn open(url: &str, image_urls: &[String]) -> Result<Self, String> {
        let config = XPostConfig::load_or_create(&db_dir())
            .map_err(|e| format!("讀取 X 發文設定檔失敗：{e:#}"))?;
        let (sections, candidates) =
            load_product(url, image_urls).map_err(|e| format!("讀取商品資料失敗：{e:#}"))?;
        button_gate(&sections, &candidates)?;
        let images: Vec<PostImage> = candidates.images.into_iter().take(THREADS_MAX_IMAGES).collect();
        let input = PostInput {
            emoji: config.default_emoji.clone(),
            features: section_text(&sections, "features"),
            specs: section_text(&sections, "specs"),
            image_text: section_text(&sections, "image_text"),
            ..PostInput::default()
        };
        let chunks = split_threads(&render(&input, &config));
        let product_key = normalize_amazon_url(url);
        Ok(Self { product_key, input, config, chunks, images, copied: None, pending: None })
    }

    fn regenerate(&mut self) {
        self.chunks = split_threads(&render(&self.input, &self.config));
        self.copied = None;
    }
}

fn field(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str, width: f32) -> bool {
    ui.label(label);
    ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(width))
        .changed()
}

impl ShopifyListerApp {
    /// 「填入 Threads 發文」按鍵（放在「填入 X 發文」右邊）；啟用條件與 X 相同
    pub(super) fn render_threads_button(&mut self, ui: &mut egui::Ui, url: &str, blocked: Option<&str>) {
        let gate = match blocked {
            Some(reason) => Err(reason.to_owned()),
            None => self.x_post_gate(url),
        };
        let button = egui::Button::new(
            egui::RichText::new("🧵 填入 Threads 發文")
                .strong()
                .color(egui::Color32::WHITE),
        )
        .fill(egui::Color32::from_rgb(20, 20, 20))
        .min_size(egui::vec2(170.0, 40.0));
        let enabled = gate.is_ok() && !self.is_busy && !self.is_translating;
        let response = ui.add_enabled(enabled, button);
        let response = match &gate {
            Err(reason) => response.on_disabled_hover_text(reason),
            Ok(()) => response.on_hover_text(
                "把同一份團購文切成每則 500 字的 Threads 串文預覽，確認後填入 Threads 分頁（不會自動發佈）",
            ),
        };
        // 與 X 按鍵相同：不能按的原因直接顯示在旁邊，不只放 hover 提示
        if let Err(reason) = &gate {
            let first = reason.lines().next().unwrap_or(reason.as_str());
            ui.label(egui::RichText::new(format!("⛔ {first}")).small().color(RED));
        }
        if response.clicked() {
            match ThreadsPostState::open(url, &self.image_urls) {
                Ok(state) => self.threads_post = Some(state),
                Err(e) => self.status_text = format!("❌ {e}"),
            }
        }
    }

    /// 預覽視窗（每個畫面呼叫一次）
    pub(super) fn render_threads_window(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.threads_post.take() else { return };
        if normalize_amazon_url(self.amazon_url.trim()) != state.product_key {
            self.status_text = "ℹ️ 已換商品，關閉了上一件商品的 Threads 發文預覽".to_owned();
            return;
        }
        let mut open = true;
        let mut fill = false;
        let filling = self.threads_filling;
        let confirming = state.pending.is_some();
        egui::Window::new("🧵 填入 Threads 發文（串文預覽）")
            .open(&mut open)
            .default_size([900.0, 700.0])
            .vscroll(true)
            .show(ctx, |ui| {
                ui.add_enabled_ui(!confirming, |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Threads 限制：每則 {} 字，emoji 按 UTF-8 位元組計（常見 emoji 佔 4）；一則最多 {} 張圖／影片，圖片 JPEG/PNG 上限 8MB；一則最多 {} 個連結、1 個主題標籤。",
                        THREADS_LIMIT, THREADS_MAX_IMAGES, THREADS_MAX_LINKS
                    ))
                    .small(),
                );
                ui.label(
                    egui::RichText::new(
                        "按下方「🧵 填入 Threads 分頁」會開新分頁逐則填入、第一則附圖，填完就停，發佈請自己按。附圖欄位與縮圖計數是偵察未驗證的寫法：附不上圖時程式會停下回報，文字已填好、圖片請手動附上。每則也可按「📋 複製這則」改走手動發佈。",
                    )
                    .small()
                    .color(AMBER),
                );
                ui.label(
                    egui::RichText::new(
                        "團購帳號請設公開，否則陌生人看不到團購文；不公開也能發，但觸及不到新客人。",
                    )
                    .small(),
                );
                ui.separator();
                let mut changed = false;
                egui::Grid::new("threads_fields")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        changed |= field(ui, "emoji", &mut state.input.emoji, "🎉", 80.0);
                        ui.end_row();
                        changed |= field(
                            ui,
                            "品名規格（標題行）",
                            &mut state.input.title_spec,
                            "例：可果美 蔬菜湯 160g×16袋（必填）",
                            500.0,
                        );
                        ui.end_row();
                        changed |= field(ui, "品名", &mut state.input.name, "例：可果美 蔬菜湯（必填）", 500.0);
                        ui.end_row();
                        changed |= field(
                            ui,
                            "台幣售價",
                            &mut state.input.price_twd,
                            "選填；只填數字，例：2397",
                            160.0,
                        );
                        ui.end_row();
                        changed |= field(ui, "適用情境", &mut state.input.scenario, "選填；沒填就不會出現這一行", 500.0);
                        ui.end_row();
                    });
                if changed {
                    state.regenerate();
                }
                ui.separator();
                ui.label(egui::RichText::new(format!("串文共 {} 則（圖片只放第 1 則，共 {} 張，上限 20 張）", state.chunks.len(), state.images.len())).strong());
                let total = state.chunks.len();
                let images_len = state.images.len();
                let mut copied = state.copied;
                for (i, chunk0) in state.chunks.clone().into_iter().enumerate() {
                    let mut chunk = chunk0;
                    ui.separator();
                    let len = threads_len(&chunk);
                    let color = if len > THREADS_LIMIT { RED } else { GREEN };
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("第 {} 則（共 {} 則）", i + 1, total)).strong());
                        ui.label(egui::RichText::new(format!("Threads 計數 {} / {}", len, THREADS_LIMIT)).color(color));
                        if i == 0 && images_len > 0 {
                            ui.label(egui::RichText::new(format!("📷 附圖 {} 張（第一則）", images_len)).small());
                        }
                        if len > THREADS_LIMIT {
                            ui.label(egui::RichText::new("❌ 超過 500 字，請縮短後再複製").color(RED));
                        }
                        if ui.button("📋 複製這則").clicked() {
                            ctx.copy_text(chunk.clone());
                            copied = Some(i);
                        }
                        if copied == Some(i) {
                            ui.label(egui::RichText::new("已複製").color(GREEN).small());
                        }
                    });
                    egui::ScrollArea::vertical()
                        .id_salt(format!("threads_chunk_{i}"))
                        .max_height(160.0)
                        .show(ui, |ui| {
                            ui.add(egui::TextEdit::multiline(&mut chunk).desired_rows(6).desired_width(f32::INFINITY));
                        });
                    state.chunks[i] = chunk;
                }
                state.copied = copied;
                if state.chunks.is_empty() {
                    ui.label(egui::RichText::new("沒有可發的內容：請先確認譯文已送出、品名規格已填。").color(RED));
                }
                // 填入鍵：任一則超標就擋下（切分器已保證在限內，手改預覽後可能超標）
                let over = crate::xpost::threads_fill::over_limit(&state.chunks);
                if let Some(i) = over {
                    ui.label(egui::RichText::new(format!("❌ 第 {} 則超過 500 字，請縮短後再填入", i + 1)).color(RED));
                }
                ui.add_space(6.0);
                let button = egui::Button::new(egui::RichText::new("🧵 填入 Threads 分頁（開新分頁逐則填好就停，發佈請自己按）").strong().color(egui::Color32::WHITE))
                    .fill(egui::Color32::from_rgb(20, 20, 20))
                    .min_size(egui::vec2(360.0, 40.0));
                fill = ui.push_id("threads_fill_button", |ui| {
                    ui.add_enabled(over.is_none() && !state.chunks.is_empty() && !filling, button).clicked()
                }).inner;
                });
            });
        if fill && state.pending.is_none() {
            let images = state.images.iter().map(|i| i.path.clone()).collect();
            state.pending = Some(PendingFill { chunks: state.chunks.clone(), images });
        }
        if state.pending.is_some() && self.render_threads_confirm(ctx, &mut state) {
            self.send_threads_fill(&mut state);
        }
        if open {
            self.threads_post = Some(state);
        }
    }

    /// 確認框；回傳 true＝使用者按了「確定填入」
    fn render_threads_confirm(&mut self, ctx: &egui::Context, state: &mut ThreadsPostState) -> bool {
        let Some(pending) = &state.pending else { return false };
        let msg = confirm_message(pending);
        let (mut ok, mut cancel) = (false, false);
        egui::Window::new("確認填入 Threads")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(msg);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ok = ui.push_id("threads_confirm_ok", |ui| ui.add_enabled(!self.threads_filling, egui::Button::new("✅ 確定填入"))).inner.clicked();
                    cancel = ui.push_id("threads_confirm_cancel", |ui| ui.button("取消")).inner.clicked();
                });
            });
        if cancel {
            state.pending = None;
        }
        ok
    }

    /// 防重複觸發：填入中不再送出；一次確定只送一次
    fn send_threads_fill(&mut self, state: &mut ThreadsPostState) {
        let Some(p) = state.pending.take() else { return };
        if self.threads_filling {
            return;
        }
        let cmd = WorkerCmd::FillThreadsPost { product_key: state.product_key.clone(), chunks: p.chunks, images: p.images, max_image_bytes: state.config.x_image_max_bytes };
        let (filling, status) = dispatch_fill(&self.cmd_tx, cmd);
        self.threads_filling = filling;
        self.status_text = status.replace("X 發文", "Threads 串文").replace("X 分頁", "Threads 分頁");
    }
}
