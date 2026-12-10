//! 「全部抓取圖片清單」：每張圖右側顯示預覽縮圖，可移除抓錯的圖、一鍵還原（2026-12-03 使用者要求）。
//! 移除只影響這次要上傳／匯出的清單（`image_urls`），不改抓取快取；「還原全部圖片」回到抓取時的清單。

use super::ShopifyListerApp;
use eframe::egui;

const THUMB_SIZE: f32 = 110.0;
const LIST_COLOR: egui::Color32 = egui::Color32::from_rgb(20, 60, 120);
const URL_COLOR: egui::Color32 = egui::Color32::from_rgb(30, 65, 115);

/// 移除第 `idx` 張後的新清單（不改原清單）
pub(super) fn without_image(urls: &[String], idx: usize) -> Vec<String> {
    urls.iter()
        .enumerate()
        .filter(|(i, _)| *i != idx)
        .map(|(_, u)| u.clone())
        .collect()
}

impl ShopifyListerApp {
    pub(super) fn render_image_list(&mut self, ui: &mut egui::Ui) {
        if self.image_urls.is_empty() && self.original_image_urls.is_empty() {
            return;
        }
        ui.add_space(10.0);
        ui.separator();
        let removed = self.original_image_urls.len().saturating_sub(self.image_urls.len());
        ui.horizontal(|ui| {
            let head = if removed > 0 {
                format!("🖼 全部抓取圖片清單（上傳 {} 張，已移除 {} 張）：", self.image_urls.len(), removed)
            } else {
                format!("🖼 全部抓取圖片清單（共 {} 張）：", self.image_urls.len())
            };
            ui.label(egui::RichText::new(head).strong().color(LIST_COLOR));
            if removed > 0 && ui.button("↩ 還原全部圖片").clicked() {
                self.image_urls = self.original_image_urls.clone();
            }
        });

        let mut remove_idx = None;
        for (idx, url) in self.image_urls.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.add(
                    egui::Image::new(url.as_str())
                        .fit_to_exact_size(egui::vec2(THUMB_SIZE, THUMB_SIZE))
                        .maintain_aspect_ratio(true),
                );
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(format!("圖 {:02}", idx + 1)).strong().size(crate::ui::MIN_FONT_SIZE));
                    if ui.button("🗑 移除這張").clicked() {
                        remove_idx = Some(idx);
                    }
                    ui.label(egui::RichText::new(url).size(crate::ui::MIN_FONT_SIZE).color(URL_COLOR));
                });
            });
        }
        if let Some(idx) = remove_idx {
            self.image_urls = without_image(&self.image_urls, idx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::without_image;

    #[test]
    fn removing_keeps_order_and_original() {
        let urls: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(without_image(&urls, 1), ["a", "c"]);
        assert_eq!(without_image(&urls, 9), urls, "超出範圍不動");
        assert_eq!(urls.len(), 3, "原清單不變");
    }
}
