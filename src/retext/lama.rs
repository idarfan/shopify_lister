//! 裁示 60：照片上的大字（框高 ≥ 大字門檻、框周圍是照片紋理）擦掉後，改用 LaMa 模型在本機修補。
//! 舊的修補（周圍顏色由外往內補＋借上下紋理）在熊毛、樹林、筆刷上會抹成橫條或糊塊
//! （B0HFJBNHFL 圖 7「ン」、圖 8「スプレー」、圖 13「対策をサポート」的綠色筆刷）。
//!
//! 模型：Carve/LaMa-ONNX lama_fp32.onnx（Apache-2.0），輸入固定 512×512；執行環境 ONNX Runtime 1.32（MIT），
//! 執行時從 `assets/lama/` 載入（tools/fetch_lama.sh 下載，安裝檔內建）。載入或推論失敗時回錯誤，由呼叫端改用舊修補並列警告。

use super::mask::Rect;
use anyhow::{anyhow, Context, Result};
use image::{imageops, GrayImage, RgbaImage};
use ort::session::Session;
use ort::value::TensorRef;
use std::sync::{Mutex, OnceLock};

/// 模型與執行環境所在資料夾（相對於程式工作目錄，跟字型一樣）
pub const LAMA_DIR: &str = "assets/lama";
const MODEL: &str = "lama_fp32.onnx";
#[cfg(windows)]
const RUNTIME: &str = "onnxruntime.dll";
#[cfg(not(windows))]
const RUNTIME: &str = "linux/libonnxruntime.so";
/// 模型的輸入邊長
const SIDE: u32 = 512;
/// 一塊修補範圍的邊長至少是字高的這個倍數（上下要看得到夠多背景）
const CONTEXT_PER_LINE: f32 = 2.2;
/// 往右接下一塊時，前一塊右邊這個比例的範圍不採用（右側沒看到背景，品質較差，留給下一塊補）
const EDGE_SHARE: u32 = 4;
/// 暗照片（放寬門檻才算進來的段）餵給模型的遮罩往外放寬幾格（縮到 512 後的格數）
pub const DIM_GROW: i32 = 2;

static SESSION: OnceLock<Result<Mutex<Session>, String>> = OnceLock::new();

fn load() -> Result<Mutex<Session>, String> {
    let dir = std::path::Path::new(LAMA_DIR);
    let env = ort::init_from(dir.join(RUNTIME))
        .map_err(|e| format!("載入 ONNX Runtime 失敗（{}）：{e}", dir.join(RUNTIME).display()))?
        .with_name("shopify_lister")
        .build()
        .map_err(|e| format!("建立 ONNX Runtime 環境失敗：{e}"))?;
    let session = Session::builder(&env)
        .and_then(|mut b| b.commit_from_file(dir.join(MODEL)))
        .map_err(|e| format!("載入修補模型失敗（{}）：{e}", dir.join(MODEL).display()))?;
    Ok(Mutex::new(session))
}

fn session() -> Result<&'static Mutex<Session>> {
    SESSION.get_or_init(load).as_ref().map_err(|e| anyhow!("{e}（請重新安裝程式）"))
}

/// 一塊修補範圍：左上角與邊長（原圖座標）
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Window {
    pub x0: u32,
    pub y0: u32,
    pub side: u32,
}

/// 蓋住 `r` 的一排正方形範圍（由左到右，彼此重疊；邊長不超過圖的短邊）
pub(crate) fn windows(r: &Rect, w: u32, h: u32) -> Vec<Window> {
    let want = (SIDE as f32).max(r.height() as f32 * CONTEXT_PER_LINE).ceil() as u32;
    let side = want.min(w).min(h).max(1);
    let center_y = (r.y0 + r.y1) / 2;
    let y0 = (center_y - side as i32 / 2).clamp(0, (h - side) as i32) as u32;
    let usable = side - side / EDGE_SHARE;
    let mut out = Vec::new();
    let mut x = (r.x0 - side as i32 / EDGE_SHARE as i32).clamp(0, (w - side) as i32) as u32;
    loop {
        out.push(Window { x0: x, y0, side });
        // 這塊已蓋過右緣、右邊還看得到一點背景，就是最後一塊（整塊採用）
        if (x + side) as i32 >= r.x1 + (side / 8) as i32 || x + side >= w {
            break;
        }
        x = (x + usable).min(w - side);
    }
    out
}

/// 修補 `img` 中遮罩（> 0）在 `regions` 內的像素，回傳新圖；其他像素不動。
/// `grow`：餵給模型的遮罩往外放寬幾格（只影響模型看到的已知背景，貼回仍只貼遮罩內）
pub fn inpaint(img: &RgbaImage, mask: &GrayImage, regions: &[Rect], grow: i32) -> Result<RgbaImage> {
    let mut out = img.clone();
    let mut todo = mask.clone();
    let (w, h) = img.dimensions();
    let mut session = session()?.lock().map_err(|_| anyhow!("修補模型鎖定失敗"))?;
    for r in regions {
        let wins = windows(r, w, h);
        for (k, win) in wins.iter().enumerate() {
            let filled = run(&mut session, &out, &todo, win, grow)?;
            // 不是最後一塊：右邊 1/EDGE_SHARE 不採用，留給下一塊
            let keep_x1 = if k + 1 < wins.len() { win.x0 + win.side - win.side / EDGE_SHARE } else { win.x0 + win.side };
            paste(&mut out, &mut todo, &filled, win, r, keep_x1);
        }
    }
    Ok(out)
}

/// 縮小後的遮罩 (x, y) 周圍 `grow` 格內有洞。暗照片要放寬：不放寬時模型在暗底上沿遮罩邊
/// 畫出原字形的淡黃細線（P24，圖 2「確」左邊）；亮照片（熊毛）放寬反而在框邊接出直線，所以不放寬
fn near_hole(mask: &GrayImage, x: i32, y: i32, grow: i32) -> bool {
    let (w, h) = (mask.width() as i32, mask.height() as i32);
    (-grow..=grow).any(|dy| {
        (-grow..=grow).any(|dx| {
            let (nx, ny) = (x + dx, y + dy);
            nx >= 0 && ny >= 0 && nx < w && ny < h && mask.get_pixel(nx as u32, ny as u32).0[0] > 0
        })
    })
}

/// 跑一塊：裁切、縮放到 512、推論、放大回原尺寸
fn run(session: &mut Session, img: &RgbaImage, mask: &GrayImage, win: &Window, grow: i32) -> Result<RgbaImage> {
    let crop = imageops::crop_imm(img, win.x0, win.y0, win.side, win.side).to_image();
    let mcrop = imageops::crop_imm(mask, win.x0, win.y0, win.side, win.side).to_image();
    let small = imageops::resize(&crop, SIDE, SIDE, imageops::FilterType::CatmullRom);
    let msmall = imageops::resize(&mcrop, SIDE, SIDE, imageops::FilterType::Nearest);
    let n = SIDE as usize;
    let image = ndarray::Array4::from_shape_fn((1, 3, n, n), |(_, c, y, x)| small.get_pixel(x as u32, y as u32).0[c] as f32 / 255.0);
    let holes = ndarray::Array4::from_shape_fn((1, 1, n, n), |(_, _, y, x)| if near_hole(&msmall, x as i32, y as i32, grow) { 1.0f32 } else { 0.0 });
    let outputs = session
        .run(ort::inputs!["image" => TensorRef::from_array_view(&image)?, "mask" => TensorRef::from_array_view(&holes)?])
        .context("修補模型推論失敗")?;
    let result = outputs["output"].try_extract_array::<f32>().context("修補模型輸出格式不對")?;
    let px = |c: usize, y: u32, x: u32| result[[0, c, y as usize, x as usize]].clamp(0.0, 255.0) as u8;
    let filled = RgbaImage::from_fn(SIDE, SIDE, |x, y| image::Rgba([px(0, y, x), px(1, y, x), px(2, y, x), 255]));
    Ok(imageops::resize(&filled, win.side, win.side, imageops::FilterType::CatmullRom))
}

/// 把這塊的結果貼回：只貼遮罩內、在修補區內、x < keep_x1 的像素；貼過的從待補遮罩移除（下一塊當已知背景）
fn paste(out: &mut RgbaImage, todo: &mut GrayImage, filled: &RgbaImage, win: &Window, r: &Rect, keep_x1: u32) {
    let x_end = keep_x1.min(r.x1.max(0) as u32);
    let y_end = (win.y0 + win.side).min(r.y1.max(0) as u32);
    for y in win.y0.max(r.y0.max(0) as u32)..y_end {
        for x in win.x0.max(r.x0.max(0) as u32)..x_end {
            if todo.get_pixel(x, y).0[0] == 0 {
                continue;
            }
            out.put_pixel(x, y, *filled.get_pixel(x - win.x0, y - win.y0));
            todo.put_pixel(x, y, image::Luma([0]));
        }
    }
}

#[cfg(test)]
#[path = "lama_tests.rs"]
mod tests;
