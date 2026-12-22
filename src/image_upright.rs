//! 讀圖時照 EXIF Orientation 轉正（P43，P42 審查後使用者裁示：整條換字流程一起改）。
//!
//! 手機直拍照常是「橫的像素＋Orientation 標記」，瀏覽器會照標記轉正顯示，
//! 但 `image::open` 不看標記。凡是要重新編碼（壓縮附圖、補白邊、剪貼簿點陣）
//! 或要拿像素座標對字框（文字辨識、換字、請 Claude 估範圍、長圖切段）的地方，
//! 一律經過這裡，讓「使用者看到的方向」與程式處理的方向一致。
//! 沒有 EXIF 或讀不到方向時當作正的。

use anyhow::{Context, Result};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader};
use std::io::{BufRead, Cursor, Seek};
use std::path::Path;

/// 讀檔並轉正
pub fn open(path: &Path) -> Result<DynamicImage> {
    let reader = ImageReader::open(path).with_context(|| format!("開不了圖片 {}", path.display()))?;
    decode_reader(reader).with_context(|| format!("解不開圖片 {}", path.display()))
}

/// 從記憶體解碼並轉正
pub fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    decode_reader(ImageReader::new(Cursor::new(bytes)))
}

/// 轉正後的寬高（只讀表頭，不解整張圖）；讀不出來回 None
pub fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    Some(if swaps_sides(orientation_of(&mut decoder)) { (h, w) } else { (w, h) })
}

/// 這張圖有沒有要轉向的 EXIF 標記（原檔照送前要先問：有的話得轉正後重新編碼）
pub fn needs_turning(bytes: &[u8]) -> bool {
    let decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok().and_then(|r| r.into_decoder().ok());
    decoder.is_some_and(|mut d| orientation_of(&mut d) != Orientation::NoTransforms)
}

fn decode_reader<R: BufRead + Seek>(reader: ImageReader<R>) -> Result<DynamicImage> {
    let mut decoder = reader.with_guessed_format().context("讀不出圖片格式")?.into_decoder().context("解不開圖片")?;
    let orientation = orientation_of(&mut decoder);
    let mut img = DynamicImage::from_decoder(decoder).context("解不開圖片")?;
    img.apply_orientation(orientation);
    Ok(img)
}

fn orientation_of(decoder: &mut impl ImageDecoder) -> Orientation {
    decoder.orientation().unwrap_or(Orientation::NoTransforms)
}

/// 轉 90°／270°（含翻面）會讓寬高對調
fn swaps_sides(o: Orientation) -> bool {
    matches!(o, Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH)
}

/// 測試用：帶 EXIF Orientation 的 JPEG
#[cfg(test)]
pub(crate) mod test_exif {
    use image::codecs::jpeg::JpegEncoder;
    use image::{ImageBuffer, ImageEncoder, Rgb};

    /// 只含 Orientation 一個欄位的最小 EXIF（TIFF big-endian），給 JPEG 編碼器寫進 APP1
    pub fn exif_orientation(value: u16) -> Vec<u8> {
        let mut v = b"MM\x00\x2a\x00\x00\x00\x08".to_vec(); // TIFF 表頭，IFD0 在 offset 8
        v.extend_from_slice(&1u16.to_be_bytes()); // 1 個欄位
        v.extend_from_slice(&0x0112u16.to_be_bytes()); // Orientation
        v.extend_from_slice(&3u16.to_be_bytes()); // SHORT
        v.extend_from_slice(&1u32.to_be_bytes()); // 1 個值
        v.extend_from_slice(&value.to_be_bytes());
        v.extend_from_slice(&[0, 0]); // 值補滿 4 bytes
        v.extend_from_slice(&0u32.to_be_bytes()); // 沒有下一個 IFD
        v
    }

    /// `w`×`h` 橫存的 JPEG：左半紅、右半藍，EXIF 寫 `orientation`。
    /// 6＝順時針轉 90° 才是正的：看起來是 `h`×`w` 直圖，紅在上、藍在下
    pub fn jpeg_bytes(w: u32, h: u32, orientation: u16) -> Vec<u8> {
        let img = ImageBuffer::from_fn(w, h, |x, _| if x < w / 2 { Rgb([220u8, 0, 0]) } else { Rgb([0u8, 0, 220]) });
        let mut buf = Vec::new();
        let mut enc = JpegEncoder::new_with_quality(&mut buf, 95);
        enc.set_exif_metadata(exif_orientation(orientation)).unwrap();
        enc.write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgb8).unwrap();
        buf
    }

    pub fn save_jpeg(path: &std::path::Path, w: u32, h: u32, orientation: u16) {
        std::fs::write(path, jpeg_bytes(w, h, orientation)).unwrap();
    }

    /// 紅色為主
    pub fn is_red(p: &[u8]) -> bool {
        p[0] > 150 && p[2] < 80
    }

    /// 藍色為主
    pub fn is_blue(p: &[u8]) -> bool {
        p[2] > 150 && p[0] < 80
    }
}

#[cfg(test)]
#[path = "image_upright_tests.rs"]
mod tests;
