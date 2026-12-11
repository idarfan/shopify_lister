//! 翻譯審閱：圖片逐張並列（使用者裁示）。上排左邊是上架會用的圖（換字圖／上傳圖／原圖），右邊是原圖（裁示 42：直接顯示不收合）；
//! 兩張圖底下是原文與譯文對照（可修改）；
//! 不需要翻譯或處理不好的按「取消（用原圖）」。翻得不好就上傳翻譯好的圖片：選檔視窗（Windows，rfd）或拖放（套用到選取的圖）。

use super::review::{show_warnings, status_badge, warning_messages, Action, JumpTo, ReviewState, AMBER, GREEN, RED};
use crate::db::{open_db, DB_PATH};
use crate::review::{self, ImageReview};
use crate::translate::schema::KIND_PHOTO;
use crate::translate::validate::validate_text;
use eframe::egui;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 預覽圖高度上限＝視窗高度的這個比例（使用者裁示 45：圖太大，只縮圖、字不動）
const PREVIEW_HEIGHT_RATIO: f32 = 0.5;
/// 視窗很矮時至少這麼高，圖才看得清楚
const MIN_PREVIEW_HEIGHT: f32 = 200.0;
/// 圖上方「換字後／原圖」標籤一行留的高度（點，字級 20＋間距）
const LABEL_ROOM: f32 = 40.0;
/// 選取鍵與選取框：綠；未選取：灰（使用者要求雙態）
const SELECTED: egui::Color32 = egui::Color32::from_rgb(22, 130, 60);
const UNSELECTED: egui::Color32 = egui::Color32::from_rgb(140, 140, 140);
const JUDGE: egui::Color32 = egui::Color32::from_rgb(30, 90, 170);

/// 本機圖片路徑（相對於安裝目錄）→ egui 檔案載入器的 URI
pub(super) fn file_uri(path: &str) -> String {
    let abs = std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| PathBuf::from(path));
    format!("file://{}", abs.display())
}

/// 預覽框：寬不超過欄寬；高不超過視窗高度的一半，也不超過圖片捲動區可見高度扣掉圖上那一行標籤（字級 20 後上方標題列變高，捲動區可能比視窗一半還矮）
fn preview_box(column_width: f32, window_height: f32, viewport_height: f32) -> egui::Vec2 {
    let fit = (window_height * PREVIEW_HEIGHT_RATIO).min(viewport_height - LABEL_ROOM);
    egui::vec2(column_width, fit.max(MIN_PREVIEW_HEIGHT))
}

/// 依欄寬、視窗與捲動區高度顯示整張圖（保持比例）
fn preview_sensed(ui: &mut egui::Ui, path: &str, sense: egui::Sense) -> egui::Response {
    let size = preview_box(ui.available_width(), ui.ctx().screen_rect().height(), ui.clip_rect().height());
    let image = egui::Image::new(file_uri(path)).fit_to_exact_size(size).maintain_aspect_ratio(true);
    // 裁示 47：在自己那半邊置中，左右兩張一樣高、各佔一半
    ui.vertical_centered(|ui| ui.add(image.sense(sense))).inner
}

/// 跳到的那張圖上緣離捲動區頂端在 0～JUMP_TOLERANCE 點內就算到了；最多校正 MAX_JUMP_TRIES 次（圖在最底下捲不上去時不會一直重試）
const JUMP_TOLERANCE: f32 = 24.0;
const MAX_JUMP_TRIES: u8 = 10;
fn jump_settled(gap: f32, tries: u8) -> bool {
    (0.0..=JUMP_TOLERANCE).contains(&gap) || tries >= MAX_JUMP_TRIES
}

/// 圖上方那一行（標籤＋按鍵）固定高度，左右兩張圖的上緣才會對齊
fn header_row(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), LABEL_ROOM), egui::Layout::left_to_right(egui::Align::Center), add);
}

#[cfg(windows)]
pub(super) fn pick_file() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("選擇翻譯好的圖片")
        .add_filter("圖片（JPG／PNG／WebP）", &["jpg", "jpeg", "png", "webp"])
        .pick_file()
}

/// 開發用的 Linux 版沒有選檔視窗，只能拖放
#[cfg(not(windows))]
pub(super) fn pick_file() -> Option<PathBuf> {
    None
}

/// 檢查並複製上傳檔，記到 DB；原圖不動
pub(super) fn upload(state: &mut ReviewState, image_id: i64, src: &Path) -> Result<Option<String>, String> {
    let data = state.data.as_ref().map_err(|e| e.clone())?;
    let target = data.images.iter().find(|i| i.image.id == image_id).ok_or("圖片不存在")?;
    let dest = crate::image_replace::accept_upload(src, &target.image.local_path, target.image.idx)?;
    let conn = open_db(Path::new(DB_PATH)).map_err(|e| format!("{:#}", e))?;
    let old = target.image.replacement_path.clone();
    review::set_replacement(&conn, data, image_id, Some(&dest)).map_err(|e| format!("{:#}", e))?;
    if let Some(old) = old.filter(|o| *o != dest) {
        crate::image_replace::remove_copy(&old);
    }
    Ok(Some(format!("✅ 圖 {} 已換成上傳的翻譯圖（上架時取代原圖，這張的譯文不併入說明）", target.image.idx)))
}

/// 拖進視窗的檔案套用到目前選取的圖（Windows 拖放期間收不到滑鼠位置，所以用選取）
pub(super) fn collect_dropped_file(ctx: &egui::Context, state: &mut ReviewState, actions: &mut Vec<Action>) {
    let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
    let Some(path) = dropped.into_iter().next() else { return };
    match state.selected_image {
        Some(id) => actions.push(Action::Upload(id, path)),
        None => state.note = Some("⚠️ 請先點選要換的那張圖，再把檔案拖進來。".to_owned()),
    }
}

/// 這張圖有沒有擋住送出的問題（與「不能送出」清單同一套規則）
fn has_problem(image: &ImageReview) -> bool {
    !review::image_issues(image).is_empty()
}

pub(super) fn render_images(ui: &mut egui::Ui, state: &mut ReviewState, actions: &mut Vec<Action>) {
    let Ok(data) = &state.data else { return };
    let data = data.clone();
    ui.heading("圖片（左：上架用的圖　右：原圖；原文 ↔ 譯文對照在兩張圖下方，可直接修改）");
    if let Some(row) = &data.image_section {
        let (badge, color) = status_badge(&row.status);
        ui.horizontal(|ui| {
            ui.label("圖片說明整體：");
            ui.colored_label(color, badge);
        });
        show_warnings(ui, &warning_messages(row.warnings_json.as_deref()));
    }
    if data.images.is_empty() {
        ui.label("沒有已存到本機的商品圖。");
        return;
    }
    ui.label("圖片下方的原文 ↔ 譯文對照，哪一段處理得不好或不需要翻譯，就對那段按「✖ 取消（用原圖）」：圖上那段保留原本的字，其他段照常換字。整張翻得太差就把右邊的原圖拖到左邊＝整張改用原圖。也可以上傳自己翻譯好的圖（按「📤 上傳翻譯圖…」，或先點選那張圖再把檔案拖進視窗；JPG／PNG／WebP，20MB 以內）。");
    for image in &data.images {
        ui.add_space(12.0);
        let selected = state.selected_image == Some(image.image.id);
        let stroke = match (has_problem(image), selected) {
            (true, _) => egui::Stroke::new(3.0_f32, RED),
            (false, true) => egui::Stroke::new(3.0_f32, SELECTED),
            _ => egui::Stroke::new(1.0_f32, egui::Color32::LIGHT_GRAY),
        };
        let frame = egui::Frame::group(ui.style()).stroke(stroke).inner_margin(egui::Margin::same(10.0));
        // 裁示 48：「跳到」捲到那張圖的上緣（先看到圖，出問題的段落用紅框標在圖下方）
        let jumping_here = state.scroll_to.is_some_and(|t| image.blocks.iter().any(|b| t == JumpTo::Block(b.id)));
        let mut jump = Jump { scroll_to: &mut state.scroll_to, focus: state.focus };
        let note = state.image_note.as_ref().filter(|(id, _)| *id == image.image.id).map(|(_, n)| n.as_str());
        let hdr = Header { selected, busy: state.busy, note };
        let shown = frame.show(ui, |ui| render_one(ui, image, &mut state.block_buf, (hdr, &mut jump), actions));
        if jumping_here {
            let gap = shown.response.rect.top() - ui.clip_rect().top();
            state.scroll_tries += 1;
            if jump_settled(gap, state.scroll_tries) {
                state.scroll_to = None;
            } else {
                shown.response.scroll_to_me_animation(Some(egui::Align::TOP), egui::style::ScrollAnimation::none());
                ui.ctx().request_repaint();
            }
        }
    }
}

/// 圖片標題列要的狀態：選取、翻譯或重畫中（不能按重翻）、這張圖最近一次重畫／重翻的結果（裁示 55）
#[derive(Clone, Copy)]
struct Header<'a> {
    selected: bool,
    busy: bool,
    note: Option<&'a str>,
}

fn render_header(ui: &mut egui::Ui, image: &ImageReview, hdr: Header, actions: &mut Vec<Action>) {
    let img = &image.image;
    let selected = hdr.selected;
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(format!("圖 {}", img.idx)).strong().size(crate::ui::MIN_FONT_SIZE));
        if has_problem(image) {
            ui.colored_label(RED, "❌ 有問題（見圖片下方紅字）");
        }
        // 雙態：選取＝綠底、未選取＝灰底；再按一次切換
        let (label, fill) = if selected { ("✔ 已選取", SELECTED) } else { ("選取", UNSELECTED) };
        let button = egui::Button::new(egui::RichText::new(label).strong().color(egui::Color32::WHITE)).fill(fill);
        if ui.add(button).clicked() {
            actions.push(if selected { Action::Unselect } else { Action::Select(img.id) });
        }
        if selected {
            ui.colored_label(SELECTED, "拖放的檔案會套用到這張");
        }
        if ui.button("📤 上傳翻譯圖…").clicked() {
            actions.push(Action::Select(img.id));
            actions.push(Action::PickUpload(img.id));
        }
        if cfg!(not(windows)) {
            ui.weak("（此版本只能拖放）");
        }
        // 裁示 55：只重翻這一張（呼叫 Claude 一次），按下先確認
        let retranslate = ui
            .add_enabled(!hdr.busy, egui::Button::new("🔁 重翻這張"))
            .on_hover_text("只重翻這一張圖（呼叫 Claude 一次）；這張的譯文修改與勾選會被覆蓋，其他圖不動")
            .on_disabled_hover_text("翻譯或重畫中，完成後才能重翻");
        if retranslate.clicked() {
            actions.push(Action::RetranslateImage(img.id));
        }
    });
    if let Some(note) = hdr.note {
        let color = if note.starts_with('❌') { RED } else if note.contains("⚠️") { AMBER } else { GREEN };
        ui.colored_label(color, egui::RichText::new(note).strong());
    }
    if let Some(judgement) = &img.text_judgement {
        ui.colored_label(JUDGE, format!("🤖 Claude 判斷：{}", judgement));
    }
}

/// 「跳到」：要捲過去的目標（捲到後清掉）與要標「👉」的目標
struct Jump<'a> {
    scroll_to: &'a mut Option<JumpTo>,
    focus: Option<JumpTo>,
}

type Selection<'a, 'b, 'c> = (Header<'c>, &'a mut Jump<'b>);

fn render_one(ui: &mut egui::Ui, image: &ImageReview, buf: &mut HashMap<i64, String>, sel: Selection, actions: &mut Vec<Action>) {
    let (hdr, jump) = sel;
    render_header(ui, image, hdr, actions);
    // 使用者要求的版面（裁示 42）：上排左邊上架用的圖、右邊原圖（直接顯示不收合）；文字對照放兩張圖底下
    ui.columns(2, |cols| {
        // 裁示 43：原圖拖到左邊＝整張改用原圖。不用 dnd_drop_zone（它整欄一直塗灰底，左右看起來不是 50:50，裁示 47）；
        // 只有拖著原圖經過左邊時才畫綠框
        let left = cols[0].scope(|ui| render_picture(ui, image, actions)).response;
        if left.dnd_hover_payload::<OriginalDrag>().is_some_and(|d| d.0 == image.image.id) {
            cols[0].painter().rect_stroke(left.rect, 6.0, egui::Stroke::new(3.0_f32, SELECTED));
        }
        if left.dnd_release_payload::<OriginalDrag>().is_some_and(|d| d.0 == image.image.id) && can_use_original(image) {
            actions.push(Action::UseOriginal(image.image.id, true));
        }
        render_right(&mut cols[1], image, actions);
    });
    ui.add_space(8.0);
    render_blocks(ui, image, buf, jump, actions);
}

/// 拖動中的原圖（圖片 id）
struct OriginalDrag(i64);

/// 這張圖有翻譯好的圖（換字圖或上傳圖）、而且還沒整張改用原圖
fn can_use_original(image: &ImageReview) -> bool {
    !image.image.use_original && (image.image.replacement_path.is_some() || image.image.retext_path.is_some())
}

/// 翻譯好的圖：上傳的優先，其次換字圖
fn translated_path(image: &ImageReview) -> Option<&str> {
    image.image.replacement_path.as_deref().or(image.image.retext_path.as_deref())
}

/// 圖片加上右鍵選單「📋 複製圖片」（裁示 43：左右兩張都可以）
fn with_copy_menu(resp: egui::Response, path: &str, actions: &mut Vec<Action>) -> egui::Response {
    resp.context_menu(|ui| {
        if ui.button("📋 複製圖片").clicked() {
            actions.push(Action::CopyImage(path.to_owned()));
            ui.close_menu();
        }
    });
    resp
}

/// 可右鍵複製的圖
fn copyable(ui: &mut egui::Ui, path: &str, actions: &mut Vec<Action>) {
    let resp = preview_sensed(ui, path, egui::Sense::click());
    with_copy_menu(resp, path, actions);
}

/// 左邊上架用的圖：左鍵點開大圖視窗（裁示 52），右鍵照舊複製
fn openable(ui: &mut egui::Ui, path: &str, idx: i64, actions: &mut Vec<Action>) {
    let resp = preview_sensed(ui, path, egui::Sense::click()).on_hover_cursor(egui::CursorIcon::ZoomIn).on_hover_text("點一下開大圖視窗");
    if resp.clicked() {
        actions.push(Action::OpenImage(super::image_viewer::Viewer::new(path, idx)));
    }
    with_copy_menu(resp, path, actions);
}

/// 右欄：平常是原圖（可拖到左邊）；整張改用原圖後改放沒採用的翻譯圖。上架就用原圖時左邊已經是原圖，右邊不重複
fn render_right(ui: &mut egui::Ui, image: &ImageReview, actions: &mut Vec<Action>) {
    let img = &image.image;
    let Some(translated) = translated_path(image) else { return };
    if img.use_original {
        header_row(ui, |ui| {
            ui.weak("翻譯好的圖（目前沒採用）");
        });
        copyable(ui, translated, actions);
        return;
    }
    header_row(ui, |ui| {
        ui.label("原圖（翻得太差就把這張拖到左邊＝整張改用原圖）");
    });
    let resp = preview_sensed(ui, &img.local_path, egui::Sense::click_and_drag());
    resp.dnd_set_drag_payload(OriginalDrag(img.id));
    if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    with_copy_menu(resp, &img.local_path, actions);
}

/// 左欄：上架會用的那張圖（原圖／上傳的翻譯圖／換字圖）
fn render_picture(ui: &mut egui::Ui, image: &ImageReview, actions: &mut Vec<Action>) {
    let img = &image.image;
    if img.use_original {
        header_row(ui, |ui| {
            ui.colored_label(GREEN, "↩ 採用原圖（上架用原圖）");
            let back = if img.replacement_path.is_some() { "↩ 改回上傳的圖" } else { "↩ 改回換字圖" };
            if ui.button(back).clicked() {
                actions.push(Action::UseOriginal(img.id, false));
            }
        });
        openable(ui, &img.local_path, img.idx, actions);
    } else if let Some(rep) = &img.replacement_path {
        header_row(ui, |ui| {
            ui.colored_label(GREEN, "✅ 上傳的翻譯圖（上架用這張）");
        });
        openable(ui, rep, img.idx, actions);
        if ui.button("取消上傳").clicked() {
            actions.push(Action::CancelUpload(img.id));
        }
    } else if let Some(retext) = &img.retext_path {
        header_row(ui, |ui| {
            ui.colored_label(GREEN, "🖼 換字後（上架用這張）");
            let stale = image.blocks.iter().any(|b| b.retext_stale());
            let label = if stale { "🖼 重畫這張圖（譯文已改）" } else { "🖼 重畫這張圖" };
            if ui.add(egui::Button::new(label).fill(if stale { AMBER } else { egui::Color32::TRANSPARENT })).clicked() {
                actions.push(Action::Rerender(img.id));
            }
        });
        openable(ui, retext, img.idx, actions);
    } else {
        header_row(ui, |ui| {
            ui.label("原圖");
        });
        openable(ui, &img.local_path, img.idx, actions);
    }
}

/// 兩張圖底下：每段原文與譯文對照
fn render_blocks(ui: &mut egui::Ui, image: &ImageReview, buf: &mut HashMap<i64, String>, jump: &mut Jump, actions: &mut Vec<Action>) {
    let replaced = image.image.effective_replacement().is_some();
    let retexted = review::uses_retext(image);
    if image.blocks.is_empty() {
        let photo = image.image.text_judgement.as_deref().is_some_and(|j| j.starts_with(KIND_PHOTO));
        ui.label(match (image.image.text_translated, photo) {
            (true, true) => "以圖為主，不需翻譯。",
            (true, false) => "圖中沒有要翻譯的說明文字。",
            _ => "尚未翻譯（在「新增 / 編輯上架」按「🖼 翻譯圖片」）。",
        });
        return;
    }
    // 裁示 43：可收合；沒問題預設收起，有問題預設展開；「跳到」這張的區塊時強制展開
    let problems = problem_block_count(image);
    let jumping_here = jump.scroll_to.is_some_and(|t| image.blocks.iter().any(|b| t == JumpTo::Block(b.id)));
    let mut header = egui::CollapsingHeader::new(egui::RichText::new(blocks_title(image.blocks.len(), problems)).strong())
        .id_salt(("blocks", image.image.id))
        .default_open(problems > 0);
    if jumping_here {
        header = header.open(Some(true));
    }
    header.show(ui, |ui| render_block_rows(ui, image, buf, jump, actions, (replaced, retexted)));
}

/// 收合標題：段數與狀態
fn blocks_title(count: usize, problems: usize) -> String {
    if problems == 0 {
        format!("原文 ↔ 譯文對照（{} 段，全部沒問題）", count)
    } else {
        format!("原文 ↔ 譯文對照（{} 段，❌ {} 段有問題）", count, problems)
    }
}

/// 有擋住送出問題的區塊數（同一段多個問題算一段）
fn problem_block_count(image: &ImageReview) -> usize {
    let mut ids: Vec<i64> = review::image_issues(image).into_iter().filter_map(|i| i.block).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.len()
}

fn render_block_rows(
    ui: &mut egui::Ui,
    image: &ImageReview,
    buf: &mut HashMap<i64, String>,
    jump: &mut Jump,
    actions: &mut Vec<Action>,
    (replaced, retexted): (bool, bool),
) {
    for block in &image.blocks {
        ui.separator();
        let target = JumpTo::Block(block.id);
        ui.horizontal_wrapped(|ui| {
            if jump.focus == Some(target) {
                ui.colored_label(RED, egui::RichText::new("👉").size(crate::ui::MIN_FONT_SIZE));
            }
            ui.label(egui::RichText::new(format!("[{}]", block.role)).strong());
            if block.keep_original {
                ui.colored_label(GREEN, "↩ 已取消：圖上保留原本的字");
                if ui.small_button("恢復").clicked() {
                    actions.push(Action::KeepOriginal(block.id, false));
                }
            } else {
                if retexted {
                    retext_badge(ui, block);
                }
                if block.accepted {
                    ui.colored_label(GREEN, "✔ 已確認");
                    if ui.small_button("取消確認").clicked() {
                        actions.push(Action::Accept(block.id, false));
                    }
                } else if ui.small_button("✔ 確認").on_hover_text("接受這段譯文；驗證提出的問題不再擋送出（改了譯文要再確認）").clicked() {
                    actions.push(Action::Accept(block.id, true));
                }
                if ui.small_button("✖ 取消（用原圖）").clicked() {
                    actions.push(Action::KeepOriginal(block.id, true));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.weak("原文");
            ui.add(egui::Label::new(&block.ja).selectable(true));
        });
        if block.keep_original {
            ui.horizontal_wrapped(|ui| {
                ui.weak("譯文");
                ui.weak(&block.zh);
            });
            continue;
        }
        let text = buf.entry(block.id).or_insert_with(|| block.zh.clone());
        ui.horizontal(|ui| {
            ui.weak("譯文");
            if ui.add(egui::TextEdit::multiline(text).desired_width(f32::INFINITY).desired_rows(1)).changed() {
                actions.push(Action::EditBlock(block.id, text.clone()));
            }
        });
        ui.horizontal(|ui| {
            if !replaced {
                let mut include = block.included;
                let label = if block.duplicate_of_text { "併入說明（與文字說明重複）" } else { "併入說明" };
                if ui.checkbox(&mut include, label).changed() {
                    actions.push(Action::Include(block.id, include));
                }
            }
            if block.edited {
                ui.colored_label(AMBER, "（已修改）");
                if ui.small_button("↩ 還原").clicked() {
                    actions.push(Action::EditBlock(block.id, block.zh_raw.clone()));
                }
            }
        });
        if !block.accepted && (block.included || (retexted && block.retext.is_some())) {
            for f in validate_text(&block.ja, &block.zh).errors {
                ui.colored_label(RED, format!("❌ {}　→ 修改上面的譯文；或按「✔ 確認」接受；或對這段按「✖ 取消（用原圖）」；或上傳翻譯圖。", f.message));
            }
        }
    }
}

/// P6b：區塊在圖上的狀態
fn retext_badge(ui: &mut egui::Ui, block: &crate::db::image_text_store::StoredBlock) {
    match &block.retext {
        None => ui.colored_label(AMBER, "⚠️ 未換字（沒找到位置）"),
        Some(_) if block.retext_stale() => ui.colored_label(AMBER, "⚠️ 圖上還是舊譯文，請按「重畫」"),
        Some(s) if s.overflow => ui.colored_label(RED, "❌ 太長，沒畫上去"),
        Some(_) => ui.colored_label(GREEN, "✅ 已換到圖上"),
    };
}

#[cfg(test)]
mod tests {
    use super::{blocks_title, preview_box};

    #[test]
    fn jump_settles_near_top_or_after_max_tries() {
        assert!(super::jump_settled(10.0, 1));
        assert!(super::jump_settled(0.0, 1));
        assert!(!super::jump_settled(-60.0, 1));
        assert!(!super::jump_settled(300.0, 9));
        assert!(super::jump_settled(300.0, super::MAX_JUMP_TRIES));
    }

    #[test]
    fn preview_is_at_most_half_the_window_height() {
        // 1920×1080 螢幕全螢幕：欄寬約 940、視窗約 990 高 → 圖最高 495（原本 900）
        assert_eq!(preview_box(940.0, 990.0, 900.0), eframe::egui::vec2(940.0, 495.0), "捲動區夠高：視窗一半");
        assert_eq!(preview_box(940.0, 990.0, 400.0).y, 360.0, "捲動區比視窗一半矮：扣掉標籤一行，整張圖看得到");
        assert_eq!(preview_box(600.0, 300.0, 200.0).y, 200.0, "很矮時至少 200");
    }

    #[test]
    fn collapsed_title_shows_count_and_problems() {
        assert_eq!(blocks_title(3, 0), "原文 ↔ 譯文對照（3 段，全部沒問題）");
        assert_eq!(blocks_title(3, 1), "原文 ↔ 譯文對照（3 段，❌ 1 段有問題）");
    }
}
