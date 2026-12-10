//! 審閱頁「排版預覽」：把商品說明 Markdown 畫成上架後的樣子（標題、清單、段落、粗體）。
//! 只支援 `desc_format` 與 `models::markdown_to_shopify_html` 用到的語法。

use crate::desc_format::CONTINUATION;
use eframe::egui;

const BODY_SIZE: f32 = crate::ui::MIN_FONT_SIZE;
/// 一～三級標題字級：與編輯頁預覽同級距（裁示 46：都不小於 20、標題大於內文）
const HEADING_SIZES: [f32; 3] = [26.0, 23.0, 21.0];
/// 清單縮排（px）
const INDENT: f32 = 18.0;

pub(super) fn show(ui: &mut egui::Ui, md: &str) {
    for raw in md.lines() {
        let line = raw.trim();
        if line.is_empty() {
            ui.add_space(6.0);
        } else if let Some((level, text)) = heading(line) {
            let size = HEADING_SIZES[level.min(3) - 1];
            ui.add_space(4.0);
            ui.label(egui::RichText::new(text).strong().size(size));
        } else if let Some(item) = line.strip_prefix("- ") {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(INDENT / 2.0);
                ui.label("•");
                inline(ui, item);
            });
        } else if raw.starts_with(CONTINUATION) {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(INDENT);
                inline(ui, line);
            });
        } else {
            inline(ui, line);
        }
    }
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.chars().take_while(|c| *c == '#').count();
    let text = line[level..].strip_prefix(' ')?;
    (1..=3).contains(&level).then_some((level, text.trim()))
}

/// 一行文字，`**粗體**` 用強調色
fn inline(ui: &mut egui::Ui, text: &str) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    let normal = egui::TextFormat::simple(egui::FontId::proportional(BODY_SIZE), ui.visuals().text_color());
    let strong = egui::TextFormat::simple(egui::FontId::proportional(BODY_SIZE), ui.visuals().strong_text_color());
    for (i, part) in text.split("**").enumerate() {
        let format = if i % 2 == 1 { strong.clone() } else { normal.clone() };
        job.append(part, 0.0, format);
    }
    ui.add(egui::Label::new(job).wrap());
}

#[cfg(test)]
mod size_tests {
    use super::{BODY_SIZE, HEADING_SIZES};

    #[test]
    fn headings_are_bigger_than_body_and_body_is_min_size() {
        assert_eq!(BODY_SIZE, crate::ui::MIN_FONT_SIZE);
        assert!(HEADING_SIZES.iter().all(|h| *h > BODY_SIZE), "{:?}", HEADING_SIZES);
        assert!(HEADING_SIZES.windows(2).all(|w| w[0] > w[1]), "一級最大");
    }
}
