//! 裁示 52：審閱頁左邊上架用的圖，左鍵點一下開獨立視窗看大圖（版面小看不清楚）。
//! 圖依視窗大小等比例縮放；視窗可拉大、可關。平台不支援多視窗時改在主視窗內開浮動視窗。
//! 用 deferred viewport：大圖視窗自己重繪（immediate viewport 實測在 Windows 上只建出 1×1、看不到的視窗）。

use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Viewer {
    pub path: String,
    pub title: String,
    /// 使用者按了關閉（大圖視窗的 callback 設定，主畫面讀）
    closed: Arc<AtomicBool>,
}

impl PartialEq for Viewer {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path && self.title == other.title
    }
}

impl Viewer {
    pub fn new(path: &str, idx: i64) -> Self {
        Self { path: path.to_owned(), title: format!("圖 {}（上架用的圖）", idx), closed: Arc::new(AtomicBool::new(false)) }
    }
}

/// 第一次開的視窗大小與位置（點；之後使用者可拉、可移）。1920×1080、125% 縮放下 700 點＝875 像素，從上方 40 點開始放得進工作區
const INITIAL_SIZE: [f32; 2] = [700.0, 700.0];
const INITIAL_POS: [f32; 2] = [60.0, 40.0];

fn picture(ui: &mut egui::Ui, uri: &str) {
    let size = ui.available_size();
    ui.centered_and_justified(|ui| {
        ui.add(egui::Image::new(uri.to_owned()).fit_to_exact_size(size).maintain_aspect_ratio(true));
    });
}

/// 畫大圖視窗；使用者關掉回 false
pub fn show(ctx: &egui::Context, viewer: &Viewer) -> bool {
    if viewer.closed.load(Ordering::Relaxed) {
        return false;
    }
    let uri = super::review_images::file_uri(&viewer.path);
    let title = viewer.title.clone();
    let closed = viewer.closed.clone();
    // 換一張圖就換一個視窗 id，標題與大小重新設定
    let id = egui::ViewportId::from_hash_of(("review_image_viewer", &viewer.path));
    ctx.show_viewport_deferred(id, egui::ViewportBuilder::default().with_title(&title).with_inner_size(INITIAL_SIZE).with_position(INITIAL_POS), move |ctx, class| {
        if class == egui::ViewportClass::Embedded {
            let mut open = true;
            egui::Window::new(&title).open(&mut open).default_size(INITIAL_SIZE).show(ctx, |ui| picture(ui, &uri));
            if !open {
                closed.store(true, Ordering::Relaxed);
            }
            return;
        }
        egui::CentralPanel::default().show(ctx, |ui| picture(ui, &uri));
        if ctx.input(|i| i.viewport().close_requested()) {
            closed.store(true, Ordering::Relaxed);
        }
    });
    true
}
