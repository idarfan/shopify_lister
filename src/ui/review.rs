//! 「🌐 翻譯審閱」分頁（translation-spec P6）：文字左右對照、圖片逐張並列（左原圖、右可編輯譯文）。
//! 修改隨時存回 DB（D4）；有 error 的不能送出，並逐條列出問題在哪、怎麼修（P6 實測後使用者裁示）；
//! 送出後譯文帶入「新增／編輯上架」的產品描述。

use super::ShopifyListerApp;
use crate::db::{open_db, DB_PATH};
use crate::models::normalize_amazon_url;
use crate::review::{self, section_title, Issue, IssueAt, ReviewData};
use eframe::egui;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(super) const RED: egui::Color32 = egui::Color32::from_rgb(200, 30, 30);
pub(super) const AMBER: egui::Color32 = egui::Color32::from_rgb(170, 110, 0);
pub(super) const GREEN: egui::Color32 = egui::Color32::from_rgb(20, 130, 60);
const ISSUE_BG: egui::Color32 = egui::Color32::from_rgb(254, 242, 242);
const OVERRIDE_BODY: usize = 3;

/// 審閱的子分頁
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ReviewView {
    Text,
    Images,
    /// 裁示 47：問題與提醒獨立成分頁，不佔住圖片、文字分頁的版面
    Problems,
}

/// 審閱畫面的狀態；資料每次修改後從 DB 重讀，輸入框內容跟 DB 一致
pub(super) struct ReviewState {
    url: String,
    urls: Vec<String>,
    pub(super) data: Result<ReviewData, String>,
    text_buf: Vec<String>,
    pub(super) block_buf: HashMap<i64, String>,
    /// 拖放翻譯圖的目標（圖片 id）
    pub(super) selected_image: Option<i64>,
    pub(super) note: Option<String>,
    view: ReviewView,
    /// 按了「跳到」、下一次畫面要捲過去的目標（捲到後清掉）
    pub(super) scroll_to: Option<JumpTo>,
    /// 最後跳到的目標（畫面上標「👉」）
    pub(super) focus: Option<JumpTo>,
    /// 「跳到」圖片時已校正捲動幾次（版面在跳的那一刻還會變，要連續確認圖的上緣到了頂端）
    pub(super) scroll_tries: u8,
    /// 開著的大圖視窗（裁示 52）
    pub(super) viewer: Option<super::image_viewer::Viewer>,
    /// 這張圖最近一次重畫／重翻的結果（圖片 id, 訊息）：顯示在那張圖上方，不只在頂端狀態列（裁示 55）
    pub(super) image_note: Option<(i64, String)>,
    /// 翻譯或重畫中（每次畫面更新時設定；「🔁 重翻這張」不能按）
    pub(super) busy: bool,
}

/// 「跳到」的目標：文字段落（索引）或圖片區塊（image_text_blocks.id）
#[derive(Clone, Copy, PartialEq)]
pub(super) enum JumpTo {
    Text(usize),
    Block(i64),
}

fn jump_target(issue: &Issue) -> Option<JumpTo> {
    match (&issue.at, issue.block) {
        (_, Some(block)) => Some(JumpTo::Block(block)),
        (IssueAt::Text(i), None) => Some(JumpTo::Text(*i)),
        (IssueAt::Image(_), None) => None,
    }
}

/// 不改資料的操作：重畫中也允許，也不用重讀翻譯鍵三態的進度
fn is_read_only(action: &Action) -> bool {
    matches!(action, Action::View(_) | Action::Jump(_) | Action::Select(_) | Action::Unselect | Action::CopyImage(_) | Action::OpenImage(_))
}

/// 選取鍵雙態（裁示 41）：按「選取」選這張，按「✔ 已選取」取消；其他操作不變
fn next_selection(current: Option<i64>, action: &Action) -> Option<i64> {
    match action {
        Action::Select(id) => Some(*id),
        Action::Unselect => None,
        _ => current,
    }
}

/// 畫面上的操作，畫完再一次套用（避免同時借用 self）
pub(super) enum Action {
    EditText(usize, String),
    EditBlock(i64, String),
    Include(i64, bool),
    PickUpload(i64),
    Upload(i64, PathBuf),
    CancelUpload(i64),
    /// P6b：改了譯文後重畫這張圖
    Rerender(i64),
    /// 裁示 55：只重翻這一張（圖片 id），先跳確認
    RetranslateImage(i64),
    Select(i64),
    /// 「✔ 已選取」再按一次取消選取（裁示 40 之後的使用者要求：選取鍵雙態）
    Unselect,
    /// 整張改用原圖（原圖拖到左邊）或改回（圖片 id, 開／關）（裁示 43）
    UseOriginal(i64, bool),
    /// 右鍵「複製圖片」：把這個檔案的圖放到剪貼簿（裁示 43）
    CopyImage(String),
    /// 左鍵點左邊上架用的圖：開大圖視窗（裁示 52）
    OpenImage(super::image_viewer::Viewer),
    /// 區塊「取消（用原圖）」或恢復（區塊 id）
    KeepOriginal(i64, bool),
    /// 區塊「確認」接受譯文或取消確認（區塊 id）
    Accept(i64, bool),
    View(ReviewView),
    /// 問題清單的「跳到」
    Jump(JumpTo),
    Submit,
    Reload,
}

fn load_state(url: &str, urls: &[String]) -> ReviewState {
    let data = open_db(Path::new(DB_PATH))
        .and_then(|conn| review::load(&conn, &normalize_amazon_url(url), urls))
        .map_err(|e| format!("❌ 讀取翻譯資料失敗：{:#}", e));
    let (text_buf, block_buf) = match &data {
        Ok(d) => (
            d.sections.iter().map(|s| s.effective().to_owned()).collect(),
            d.images.iter().flat_map(|i| i.blocks.iter()).map(|b| (b.id, b.zh.clone())).collect(),
        ),
        Err(_) => (Vec::new(), HashMap::new()),
    };
    ReviewState {
        url: url.to_owned(),
        urls: urls.to_vec(),
        data,
        text_buf,
        block_buf,
        selected_image: None,
        note: None,
        view: ReviewView::Text,
        scroll_to: None,
        focus: None,
        scroll_tries: 0,
        viewer: None,
        image_note: None,
        busy: false,
    }
}

/// 重讀資料，保留目前的子分頁與選取
/// 單張重翻做完（裁示 55）：留在圖片分頁，結果標在那張圖上方
pub(super) fn reload_images(state: &ReviewState, image_id: i64, note: &str) -> ReviewState {
    ReviewState { view: ReviewView::Images, image_note: Some((image_id, note.to_owned())), ..reload(state, Some(note.to_owned())) }
}

fn reload(state: &ReviewState, note: Option<String>) -> ReviewState {
    ReviewState {
        selected_image: state.selected_image,
        view: state.view,
        focus: state.focus,
        image_note: state.image_note.clone(),
        note,
        ..load_state(&state.url, &state.urls)
    }
}

pub(super) fn status_badge(status: &str) -> (&'static str, egui::Color32) {
    match status {
        "approved" => ("✅ 已送出", GREEN),
        "failed" => ("❌ 有問題，不能送出", RED),
        "pending" => ("⏸ 尚未翻譯", egui::Color32::GRAY),
        _ => ("📝 待審", AMBER),
    }
}

/// warnings_json 裡的訊息
pub(super) fn warning_messages(json: Option<&str>) -> Vec<String> {
    let parsed: Vec<serde_json::Value> = json.and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default();
    parsed.iter().filter_map(|v| v.get("message")?.as_str().map(str::to_owned)).collect()
}

pub(super) fn show_warnings(ui: &mut egui::Ui, warnings: &[String]) {
    for w in warnings {
        ui.colored_label(AMBER, format!("⚠️ {}", w));
    }
}

/// 不能送出時：逐條列出在哪、什麼內容、哪裡不符、怎麼修
fn render_issues(ui: &mut egui::Ui, issues: &[Issue], actions: &mut Vec<Action>) {
    let title = format!("❌ 還不能送出：共 {} 個問題，逐一修正（或對那段按「✔ 確認」接受譯文、「✖ 取消（用原圖）」）後就能送出", issues.len());
    render_list(ui, (&title, RED, ISSUE_BG), issues, actions);
}

/// P6b：未換字提醒（不擋送出，使用者裁示「列出提醒，由我手動處理」）
fn render_reminders(ui: &mut egui::Ui, reminders: &[Issue], actions: &mut Vec<Action>) {
    let title = format!("⚠️ 提醒：{} 段圖中文字沒找到位置，沒換成中文（可以送出；要處理就上傳自己修好的圖）", reminders.len());
    render_list(ui, (&title, AMBER, REMINDER_BG), reminders, actions);
}

const REMINDER_BG: egui::Color32 = egui::Color32::from_rgb(255, 248, 225);

/// 逐條列出（標題、顏色、底色）；放在可捲動的內容裡，不佔住上方畫面
fn render_list(ui: &mut egui::Ui, style: (&str, egui::Color32, egui::Color32), issues: &[Issue], actions: &mut Vec<Action>) {
    let (title, color, bg) = style;
    egui::Frame::none()
        .fill(bg)
        .stroke(egui::Stroke::new(1.5_f32, color))
        .rounding(6.0)
        .inner_margin(egui::Margin::same(10.0))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(title).strong().color(color));
            for (n, issue) in issues.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    if let Some(target) = jump_target(issue) {
                        if ui.small_button("👉 跳到").on_hover_text("捲到這段，方便查看").clicked() {
                            actions.push(Action::Jump(target));
                        }
                    }
                    ui.label(egui::RichText::new(format!("{}. {}", n + 1, issue.place)).strong());
                    ui.label(&issue.detail);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(24.0);
                    ui.colored_label(GREEN, format!("怎麼修：{}", issue.fix));
                });
            }
        });
    ui.add_space(6.0);
}

/// 「❌ 問題」分頁：問題與提醒清單；按「👉 跳到」切到那段所在的分頁
fn render_problem_lists(ui: &mut egui::Ui, state: &ReviewState, actions: &mut Vec<Action>) {
    let Ok(data) = &state.data else { return };
    let issues = review::issues(data);
    if !issues.is_empty() {
        render_issues(ui, &issues, actions);
    }
    let reminders = review::reminders(data);
    if !reminders.is_empty() {
        render_reminders(ui, &reminders, actions);
    }
    if issues.is_empty() && reminders.is_empty() {
        ui.colored_label(GREEN, "✅ 沒有問題，也沒有提醒");
    }
}

/// 沒有問題、只有提醒時，送出鍵旁的提示；有問題時已有「見「❌ 問題」分頁」，不重複
fn reminder_note(issues: usize, reminders: usize) -> Option<String> {
    (issues == 0 && reminders > 0).then(|| format!("⚠️ 有 {} 則提醒（不擋送出），見「⚠️ 提醒」分頁", reminders))
}

/// 問題分頁的標籤：有問題標 ❌、只有提醒標 ⚠️
fn problems_tab_label(issues: usize, reminders: usize) -> String {
    match (issues, reminders) {
        (0, 0) => "✅ 問題（0）".to_owned(),
        (0, r) => format!("⚠️ 提醒（{}）", r),
        (n, 0) => format!("❌ 問題（{}）", n),
        (n, r) => format!("❌ 問題（{}）　⚠️ 提醒 {}", n, r),
    }
}

impl ShopifyListerApp {
    pub(super) fn render_review_tab(&mut self, ui: &mut egui::Ui) {
        // 網址改了還沒按 Enter：不載入審閱資料，避免新網址配舊商品的圖（P8f r1 質詢 1，裁示 31）
        if self.url_changed_since_load() {
            ui.label(egui::RichText::new(super::scrape_guard::URL_CHANGED_NOTE).size(crate::ui::MIN_FONT_SIZE).color(egui::Color32::from_rgb(170, 110, 0)));
            return;
        }
        let url = self.amazon_url.trim().to_owned();
        if url.is_empty() {
            ui.label("請先在「📦 新增 / 編輯上架」貼上網址抓取商品；抓取後會自動翻譯文字。");
            return;
        }
        let stale = self.review.as_ref().is_none_or(|r| r.url != url || r.urls != self.image_urls);
        if stale {
            self.review = Some(load_state(&url, &self.image_urls));
        }
        let mut actions = Vec::new();
        self.render_review_header(ui, &mut actions);
        ui.separator();
        // 翻譯中或重畫中都不能修改（重畫在背景寫 DB，避免同時改到同一張圖）
        let translating = self.is_translating || self.rerender_job.is_some();
        if let Some(state) = self.review.as_mut() {
            state.busy = translating;
            egui::ScrollArea::vertical().id_salt("review_body").auto_shrink([false, false]).show(ui, |ui| {
                ui.add_enabled_ui(!translating, |ui| match state.view {
                    ReviewView::Text => render_text_sections(ui, state, &mut actions),
                    ReviewView::Images => super::review_images::render_images(ui, state, &mut actions),
                    ReviewView::Problems => render_problem_lists(ui, state, &mut actions),
                });
            });
            super::review_images::collect_dropped_file(ui.ctx(), state, &mut actions);
            if let Some(viewer) = &state.viewer {
                if !super::image_viewer::show(ui.ctx(), viewer) {
                    state.viewer = None;
                }
            }
        }
        for action in actions {
            self.apply_review_action(action);
        }
    }

    fn render_review_header(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(state) = self.review.as_ref() else { return };
        // 裁示 49：標題只留一行，過長截斷，滑鼠停留顯示全文；重新載入放同一行最前面
        ui.horizontal(|ui| {
            if ui.button("🔄 重新載入").clicked() {
                actions.push(Action::Reload);
            }
            let title = format!("審閱：{}", self.edited_title);
            ui.add(egui::Label::new(egui::RichText::new(&title).strong().size(crate::ui::MIN_FONT_SIZE)).truncate()).on_hover_text(&title);
        });
        if self.is_translating {
            ui.colored_label(AMBER, "⏳ 翻譯中：完成後自動重新載入，期間不能修改。");
        }
        if let Some(job) = &self.rerender_job {
            let idx = state.data.as_ref().ok().and_then(|d| d.images.iter().find(|i| i.image.id == job.image_id)).map(|i| i.image.idx);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.colored_label(AMBER, egui::RichText::new(super::review_rerender::running_note(idx, job.elapsed_secs())).strong());
            });
        }
        let data = match &state.data {
            Ok(d) => d,
            Err(e) => {
                ui.colored_label(RED, e);
                return;
            }
        };
        let issues = review::issues(data);
        let rows: Vec<_> = data.all_rows().collect();
        let check = review::can_submit(&rows);
        ui.horizontal(|ui| {
            let btn = egui::Button::new(egui::RichText::new("✅ 送出（譯文帶入產品描述）").strong().color(egui::Color32::WHITE))
                .fill(GREEN)
                .min_size(egui::vec2(260.0, 40.0));
            let busy = self.is_translating || self.rerender_job.is_some();
            if ui.add_enabled(check.is_ok() && issues.is_empty() && !busy, btn).clicked() {
                actions.push(Action::Submit);
            }
            match &check {
                Err(reason) if issues.is_empty() => {
                    ui.colored_label(RED, format!("不能送出：{}", reason));
                }
                Ok(()) if issues.is_empty() => {
                    ui.label("送出後狀態改為 approved；再修改會回到待審，要再送出。");
                }
                _ => {
                    ui.colored_label(RED, format!("❌ 還有 {} 個問題，見「❌ 問題」分頁", issues.len()));
                }
            }
            // 裁示 48：只有提醒時也在送出鍵旁提示，提醒不擋送出
            if let Some(note) = reminder_note(issues.len(), review::reminders(data).len()) {
                ui.colored_label(AMBER, note);
            }
        });
        if let Some(note) = &state.note {
            ui.label(note);
        }
        ui.add_space(6.0);
        let count = |pred: fn(&IssueAt) -> bool| issues.iter().filter(|i| pred(&i.at)).count();
        let tab = |label: String, n: usize| if n > 0 { format!("{}　❌ {}", label, n) } else { label };
        ui.horizontal(|ui| {
            let text_tab = tab(format!("📝 文字（{} 段）", data.sections.len()), count(|a| matches!(a, IssueAt::Text(_))));
            let image_tab = tab(format!("🖼 圖片（{} 張）", data.images.len()), count(|a| matches!(a, IssueAt::Image(_))));
            if ui.selectable_label(state.view == ReviewView::Text, egui::RichText::new(text_tab).size(crate::ui::MIN_FONT_SIZE)).clicked() {
                actions.push(Action::View(ReviewView::Text));
            }
            if ui.selectable_label(state.view == ReviewView::Images, egui::RichText::new(image_tab).size(crate::ui::MIN_FONT_SIZE)).clicked() {
                actions.push(Action::View(ReviewView::Images));
            }
            let problems_tab = problems_tab_label(issues.len(), review::reminders(data).len());
            if ui.selectable_label(state.view == ReviewView::Problems, egui::RichText::new(problems_tab).size(crate::ui::MIN_FONT_SIZE)).clicked() {
                actions.push(Action::View(ReviewView::Problems));
            }
        });
    }

    pub(super) fn apply_review_action(&mut self, action: Action) {
        // 重畫中只允許不改資料的操作（切換分頁、跳到、選取）
        let read_only = is_read_only(&action);
        if self.rerender_job.is_some() && !read_only {
            return;
        }
        // P10 r1 質詢 1：審閱頁補譯文（failed↔draft）、送出（approved）會改文字段狀態，翻譯鍵三態要重讀
        if !read_only {
            self.translate_progress = None;
        }
        let Some(state) = self.review.as_mut() else { return };
        let result = match action {
            Action::CopyImage(path) => {
                state.note = Some(match super::clipboard_image::copy_image_file(Path::new(&path)) {
                    Ok(()) => "📋 圖片已複製，可以直接貼上".to_owned(),
                    Err(e) => format!("❌ 複製圖片失敗：{:#}", e),
                });
                return;
            }
            Action::Rerender(image_id) => {
                match &state.data {
                    Ok(data) => self.rerender_job = Some(super::review_rerender::spawn(data.clone(), image_id, self.egui_ctx.clone())),
                    Err(e) => state.note = Some(e.clone()),
                }
                return;
            }
            Action::Reload => {
                *state = reload(state, None);
                return;
            }
            Action::RetranslateImage(image_id) => {
                let target = state.data.as_ref().ok().and_then(|d| d.images.iter().find(|i| i.image.id == image_id));
                if let Some(img) = target {
                    let (url, urls) = (state.url.clone(), state.urls.clone());
                    self.confirm_one_image = Some(super::review_retranslate::OneImage {
                        url,
                        urls,
                        image_url: img.image.url.clone(),
                        image_id,
                        idx: img.image.idx,
                    });
                }
                return;
            }
            Action::Select(_) | Action::Unselect => {
                state.selected_image = next_selection(state.selected_image, &action);
                return;
            }
            Action::View(view) => {
                state.view = view;
                return;
            }
            Action::OpenImage(viewer) => {
                state.viewer = Some(viewer);
                return;
            }
            Action::Jump(target) => {
                state.view = match target {
                    JumpTo::Text(_) => ReviewView::Text,
                    JumpTo::Block(_) => ReviewView::Images,
                };
                state.scroll_to = Some(target);
                state.scroll_tries = 0;
                state.focus = Some(target);
                return;
            }
            Action::Submit => return self.submit_review(),
            Action::PickUpload(image_id) => match super::review_images::pick_file() {
                Some(path) => super::review_images::upload(state, image_id, &path),
                None => return,
            },
            Action::Upload(image_id, path) => super::review_images::upload(state, image_id, &path),
            other => apply_edit(state, other),
        };
        let note = match result {
            Ok(note) => note,
            Err(e) => Some(format!("❌ {}", e)),
        };
        *state = reload(state, note);
    }

    /// 背景重畫做完：解除停用、重新載入並顯示結果；還在跑就定時重繪更新秒數
    pub(super) fn poll_rerender(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.rerender_job else { return };
        let Some(res) = job.poll() else {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return;
        };
        let note = super::review_rerender::done_note(&res, job.elapsed_secs());
        let image_id = job.image_id;
        self.rerender_job = None;
        self.status_text = note.clone();
        if let Some(state) = self.review.as_ref() {
            self.review = Some(ReviewState { image_note: Some((image_id, note.clone())), ..reload(state, Some(note)) });
        }
    }

    fn submit_review(&mut self) {
        let Some(state) = self.review.as_ref() else { return };
        let key = normalize_amazon_url(&state.url);
        let result = open_db(Path::new(DB_PATH)).map_err(|e| format!("{:#}", e)).and_then(|c| review::submit(&c, &key));
        match result {
            Ok(markdown) => {
                self.description_text = markdown;
                let override_note = if self.shopify_field_overrides.contains_key(&OVERRIDE_BODY) {
                    "　⚠️ 61 欄 #03（內文）有覆寫值，填 Shopify 會用覆寫值；要用譯文請按該欄「還原」"
                } else {
                    ""
                };
                self.status_text = format!("✅ 已送出，譯文已帶入「新增 / 編輯上架」的產品描述{}", override_note);
                // 審閱頁不顯示一般狀態列（裁示 49），送出結果也放進審閱頁的提示
                let fresh = reload(state, Some(self.status_text.clone()));
                self.review = Some(fresh);
                self.mark_description_saved();
            }
            Err(e) => self.status_text = format!("❌ 送出失敗：{}", e),
        }
    }
}

/// 文字修改、區塊修改、勾選、取消上傳：存 DB，回傳提示
fn apply_edit(state: &mut ReviewState, action: Action) -> Result<Option<String>, String> {
    let data = state.data.as_ref().map_err(|e| e.clone())?;
    let conn = open_db(Path::new(DB_PATH)).map_err(|e| format!("{:#}", e))?;
    let err = |e: anyhow::Error| format!("{:#}", e);
    match action {
        Action::EditText(i, text) => {
            let row = data.sections.get(i).ok_or("段落不存在")?;
            review::edit_text(&conn, &data.product_key, row, &text).map_err(err)?;
        }
        Action::EditBlock(id, zh) => {
            let block = data.images.iter().flat_map(|i| i.blocks.iter()).find(|b| b.id == id).ok_or("區塊不存在")?;
            review::edit_block(&conn, data, block, &zh).map_err(err)?;
        }
        Action::Include(id, include) => review::set_include(&conn, data, id, include).map_err(err)?,
        Action::CancelUpload(image_id) => {
            let old = data.images.iter().find(|i| i.image.id == image_id).and_then(|i| i.image.replacement_path.clone());
            review::set_replacement(&conn, data, image_id, None).map_err(err)?;
            if let Some(path) = old {
                crate::image_replace::remove_copy(&path);
            }
            let back = data.images.iter().find(|i| i.image.id == image_id).is_some_and(|i| i.image.retext_path.is_some());
            let to = if back { "換字圖" } else { "原圖" };
            return Ok(Some(format!("已取消上傳，上架改回用{}。", to)));
        }
        Action::Accept(block_id, accept) => review::set_block_accepted(&conn, data, block_id, accept).map_err(err)?,
        Action::KeepOriginal(block_id, keep) => {
            let idx = review::set_block_keep_original(&conn, data, block_id, keep).map_err(err)?;
            let note = if keep { "這段已取消，圖上保留原本的字" } else { "這段已恢復，重新換到圖上" };
            return Ok(Some(format!("✅ 圖 {}：{}", idx, note)));
        }
        Action::UseOriginal(image_id, on) => {
            let idx = review::set_use_original(&conn, data, image_id, on).map_err(err)?;
            let note = if on { "整張改用原圖，上架用原圖" } else { "已改回翻譯好的圖" };
            return Ok(Some(format!("✅ 圖 {}：{}", idx, note)));
        }
        _ => {}
    }
    Ok(None)
}

fn render_text_sections(ui: &mut egui::Ui, state: &mut ReviewState, actions: &mut Vec<Action>) {
    let Ok(data) = &state.data else { return };
    let data = data.clone();
    ui.heading("文字（左：日文原文　右：繁中譯文，可直接修改，自動存檔）");
    if data.sections.is_empty() {
        ui.label("還沒有文字譯文。抓取商品後會自動翻譯；也可以在「新增 / 編輯上架」按「🌐 翻譯文字」。");
    }
    for (i, row) in data.sections.iter().enumerate() {
        let (badge, color) = status_badge(&row.status);
        ui.add_space(10.0);
        let heading = ui.horizontal(|ui| {
            if state.focus == Some(JumpTo::Text(i)) {
                ui.colored_label(RED, egui::RichText::new("👉").size(crate::ui::MIN_FONT_SIZE));
            }
            ui.label(egui::RichText::new(section_title(&row.section)).strong().size(crate::ui::MIN_FONT_SIZE));
            ui.colored_label(color, badge);
            if row.edited_translation.is_some() {
                ui.colored_label(AMBER, "（已修改）");
                if ui.small_button("↩ 還原機器譯文").clicked() {
                    actions.push(Action::EditText(i, row.raw_translation.clone()));
                }
            }
        });
        if state.scroll_to == Some(JumpTo::Text(i)) {
            heading.response.scroll_to_me(Some(egui::Align::TOP));
            state.scroll_to = None;
        }
        ui.columns(2, |cols| {
            cols[0].add(egui::Label::new(&row.source_text).selectable(true));
            let buf = &mut state.text_buf[i];
            let rows = buf.lines().count().clamp(3, 30);
            let resp = cols[1].add(egui::TextEdit::multiline(buf).desired_width(f32::INFINITY).desired_rows(rows));
            if resp.changed() {
                actions.push(Action::EditText(i, buf.clone()));
            }
        });
        egui::CollapsingHeader::new("👁 排版預覽（上架到 Shopify 的樣子）")
            .id_salt(("md_preview", i))
            .default_open(true)
            .show(ui, |ui| super::md_preview::show(ui, &review::compose_description(&[row])));
        for f in review::check(row, row.effective()).errors {
            ui.colored_label(RED, format!("❌ {}　→ 直接修改右邊的譯文，改正後自動解除。", f.message));
        }
        show_warnings(ui, &warning_messages(row.warnings_json.as_deref()));
        ui.separator();
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    #[test]
    fn select_then_unselect_toggles_back() {
        let selected = next_selection(None, &Action::Select(7));
        assert_eq!(selected, Some(7));
        assert_eq!(next_selection(selected, &Action::Select(9)), Some(9), "選別張就換過去");
        assert_eq!(next_selection(selected, &Action::Unselect), None, "再按一次取消");
        assert_eq!(next_selection(selected, &Action::Reload), Some(7));
    }

    #[test]
    fn data_changing_actions_are_not_read_only() {
        assert!(is_read_only(&Action::Unselect) && is_read_only(&Action::CopyImage("a.png".into())));
        assert!(!is_read_only(&Action::Submit), "送出會改成 approved，要重讀三態");
        assert!(!is_read_only(&Action::EditText(0, "x".into())), "補譯文會改 failed／draft");
        assert!(!is_read_only(&Action::UseOriginal(1, true)));
    }
}

#[cfg(test)]
mod problems_tab_tests {
    use super::problems_tab_label;

    #[test]
    fn problems_tab_label_shows_counts() {
        assert_eq!(problems_tab_label(0, 0), "✅ 問題（0）");
        assert_eq!(problems_tab_label(8, 0), "❌ 問題（8）");
        assert_eq!(problems_tab_label(0, 3), "⚠️ 提醒（3）");
        assert_eq!(problems_tab_label(8, 3), "❌ 問題（8）　⚠️ 提醒 3");
    }

    #[test]
    fn reminder_note_only_when_reminders_without_issues() {
        use super::reminder_note;
        assert_eq!(reminder_note(0, 2).as_deref(), Some("⚠️ 有 2 則提醒（不擋送出），見「⚠️ 提醒」分頁"));
        assert_eq!(reminder_note(3, 2), None);
        assert_eq!(reminder_note(0, 0), None);
    }
}
