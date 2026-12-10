//! 預覽視窗的 7 個選項按鍵（使用者裁示 14、15、20）：放在字數與「填入 X 分頁」之間。
//! 狀態要一眼看出來（使用者要求明顯色差）：
//! - 價格鍵：未選＝淺灰底黑字；含＝綠底白字「✔」；不含＝紅底白字「✖」。
//! - 寄送鍵：未加入＝淺灰底黑字「＋」；已加入＝藍底白字「✔」。

use crate::xpost::extras::{cycle_price, price_button_label, shipping_disabled_reason, shipping_enabled, toggle_shipping, Term, SHIPPING_ITEMS};
use crate::xpost::template::PostInput;
use eframe::egui;

const OFF_BG: egui::Color32 = egui::Color32::from_rgb(225, 225, 225);
const OFF_FG: egui::Color32 = egui::Color32::from_rgb(40, 40, 40);
const INCLUDE_BG: egui::Color32 = egui::Color32::from_rgb(30, 140, 60);
const EXCLUDE_BG: egui::Color32 = egui::Color32::from_rgb(200, 50, 40);
const SHIP_ON_BG: egui::Color32 = egui::Color32::from_rgb(30, 100, 200);
const BUTTON_SIZE: egui::Vec2 = egui::vec2(190.0, 30.0);
const BORDER_WIDTH: f32 = 2.0;
const BORDER_DARKEN: f32 = 0.6;

/// （底色, 字色）
pub fn price_colors(term: Term) -> (egui::Color32, egui::Color32) {
    match term {
        Term::Unset => (OFF_BG, OFF_FG),
        Term::Include => (INCLUDE_BG, egui::Color32::WHITE),
        Term::Exclude => (EXCLUDE_BG, egui::Color32::WHITE),
    }
}

pub fn shipping_colors(on: bool) -> (egui::Color32, egui::Color32) {
    if on {
        (SHIP_ON_BG, egui::Color32::WHITE)
    } else {
        (OFF_BG, OFF_FG)
    }
}

/// 邊框：底色的同色系深色（使用者要求），各通道乘 0.6
pub fn border_color(bg: egui::Color32) -> egui::Color32 {
    let dark = |c: u8| (f32::from(c) * BORDER_DARKEN) as u8;
    egui::Color32::from_rgb(dark(bg.r()), dark(bg.g()), dark(bg.b()))
}

fn colored(ui: &mut egui::Ui, id: (&str, usize), text: String, (bg, fg): (egui::Color32, egui::Color32)) -> bool {
    let button = egui::Button::new(egui::RichText::new(text).color(fg).strong())
        .fill(bg)
        .stroke(egui::Stroke::new(BORDER_WIDTH, border_color(bg)))
        .min_size(BUTTON_SIZE);
    // 固定 id：別的控制項行數變動時，點擊不會落到別的按鍵
    ui.push_id(id, |ui| ui.add(button).clicked()).inner
}

fn colored_enabled(ui: &mut egui::Ui, id: (&str, usize), text: String, (bg, fg): (egui::Color32, egui::Color32), enabled: bool, reason: &str) -> bool {
    let button = egui::Button::new(egui::RichText::new(text).color(fg).strong())
        .fill(bg)
        .stroke(egui::Stroke::new(BORDER_WIDTH, border_color(bg)))
        .min_size(BUTTON_SIZE);
    ui.push_id(id, |ui| ui.add_enabled(enabled, button).on_disabled_hover_text(reason).clicked()).inner
}

/// 畫 7 個按鍵；有任何一個被按就回傳 true（呼叫端重新產生預覽）
pub fn render_options(ui: &mut egui::Ui, input: &mut PostInput) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label("價格說明（按一下切換：未選 → 含 → 不含）：");
        for i in 0..input.price_terms.len() {
            let term = input.price_terms[i];
            if colored(ui, ("xpost_price", i), price_button_label(i, term), price_colors(term)) {
                (input.price_terms, input.shipping) = cycle_price(&input.price_terms, &input.shipping, i);
                changed = true;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("寄送方式（按一下加入，再按移除）：");
        let enabled = shipping_enabled(&input.shipping, &input.price_terms);
        for (i, (name, _)) in SHIPPING_ITEMS.iter().enumerate() {
            let on = input.shipping[i];
            let text = if on { format!("✔ {name}") } else { format!("＋ {name}") };
            if colored_enabled(ui, ("xpost_ship", i), text, shipping_colors(on), enabled[i], shipping_disabled_reason(i, &input.price_terms)) {
                input.shipping = toggle_shipping(&input.shipping, &input.price_terms, i);
                changed = true;
            }
        }
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 使用者要求：狀態要有明顯色差
    #[test]
    fn every_state_has_its_own_background() {
        let bgs = [price_colors(Term::Unset).0, price_colors(Term::Include).0, price_colors(Term::Exclude).0, shipping_colors(true).0];
        for (i, a) in bgs.iter().enumerate() {
            for b in &bgs[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert_eq!(shipping_colors(false), price_colors(Term::Unset), "未選／未加入用同一種淺灰");
    }

    #[test]
    fn border_is_darker_same_hue() {
        let bg = price_colors(Term::Include).0;
        let b = border_color(bg);
        assert!(b.r() < bg.r() && b.g() < bg.g() && b.b() < bg.b());
        assert!(b.g() > b.r() && b.g() > b.b(), "綠底的框仍是綠色系");
    }
}
