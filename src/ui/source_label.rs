//! 商品來源標籤（translation-spec P6）：在商品標題正上方顯示 DB 的 `source_site`；None 時什麼都不畫（不留空白）。

use eframe::egui;

const CHIP_FILL: egui::Color32 = egui::Color32::from_rgb(255, 237, 213);
const CHIP_TEXT: egui::Color32 = egui::Color32::from_rgb(154, 52, 18);

pub(super) fn show(ui: &mut egui::Ui, label: Option<&str>) {
    let Some(label) = label else { return };
    egui::Frame::none()
        .fill(CHIP_FILL)
        .rounding(egui::Rounding::same(4.0))
        .inner_margin(egui::Margin::symmetric(8.0, 2.0))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(label).size(crate::ui::MIN_FONT_SIZE).strong().color(CHIP_TEXT));
        });
}
