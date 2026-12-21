//! P39（使用者裁示 2026-12-21）：上傳 Shopify 前，非正方形的圖補白邊成正方形。
//! - 邊長＝原圖長邊，不放大（小圖放大也不會變清楚）；原圖置中。
//! - 已經是正方形的圖照搬原檔，不重新壓縮（EXIF 跟著原檔保留）。
//! - 先照 EXIF Orientation 轉正再補（P39 r1 質詢 1），補完的檔案不帶 EXIF。
//! - 只用在上傳 Shopify 的暫存檔；原圖、X／Threads 附圖都不動。

use anyhow::{Context, Result};
use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, Rgba, RgbaImage};
use std::path::Path;

/// 補白邊後 JPEG 的壓縮品質
const JPEG_QUALITY: u8 = 92;

/// 正方形畫布邊長與原圖貼上的位置
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SquareLayout {
    pub side: u32,
    pub x: u32,
    pub y: u32,
}

/// 非正方形回傳畫布大小與置中位置；正方形回傳 None
pub(super) fn square_layout(width: u32, height: u32) -> Option<SquareLayout> {
    if width == height {
        return None;
    }
    let side = width.max(height);
    Some(SquareLayout { side, x: (side - width) / 2, y: (side - height) / 2 })
}

fn is_jpeg(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"))
}

/// 解碼並照 EXIF Orientation 轉正（P39 r1 質詢 1）。補白邊重新編碼時不保留 EXIF，
/// 不先轉正的話，靠標記轉向的照片上傳後會躺著。沒有 EXIF 或讀不到方向時當作正的。
fn decode_upright(src: &Path) -> Result<DynamicImage> {
    let mut decoder = ImageReader::open(src)
        .with_context(|| format!("開不了圖片 {}", src.display()))?
        .with_guessed_format()
        .with_context(|| format!("讀不出圖片格式 {}", src.display()))?
        .into_decoder()
        .with_context(|| format!("解不開圖片 {}", src.display()))?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).with_context(|| format!("解不開圖片 {}", src.display()))?;
    img.apply_orientation(orientation);
    Ok(img)
}

/// 把 `src` 補成正方形寫到 `dest`（格式照 `dest` 副檔名）；回傳有沒有補。
/// 正方形照搬原檔。讀不懂的圖回 Err，由呼叫端決定退回原圖。
pub(super) fn pad_to_square(src: &Path, dest: &Path) -> Result<bool> {
    let img = decode_upright(src)?;
    let Some(layout) = square_layout(img.width(), img.height()) else {
        std::fs::copy(src, dest).with_context(|| format!("複製圖片失敗（{} → {}）", src.display(), dest.display()))?;
        return Ok(false);
    };
    let mut canvas = RgbaImage::from_pixel(layout.side, layout.side, Rgba([255, 255, 255, 255]));
    image::imageops::overlay(&mut canvas, &img.to_rgba8(), i64::from(layout.x), i64::from(layout.y));
    let padded = DynamicImage::ImageRgba8(canvas);
    if is_jpeg(dest) {
        let file = std::fs::File::create(dest).with_context(|| format!("建立檔案失敗 {}", dest.display()))?;
        let encoder = JpegEncoder::new_with_quality(std::io::BufWriter::new(file), JPEG_QUALITY);
        padded.to_rgb8().write_with_encoder(encoder).with_context(|| format!("寫入 JPEG 失敗 {}", dest.display()))?;
    } else {
        padded.save(dest).with_context(|| format!("寫入圖片失敗 {}", dest.display()))?;
    }
    Ok(true)
}

#[cfg(test)]
#[path = "square_pad_tests.rs"]
mod tests;
