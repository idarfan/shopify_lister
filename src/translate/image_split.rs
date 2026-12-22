//! 圖片切段（translation-spec P5）：長邊超過 1500px【未驗證】的圖沿長邊切段，相鄰段重疊 10%【未驗證】。
//! 原圖只讀不寫；切段只存在記憶體，由呼叫器寫進暫存工作目錄（呼叫結束一起刪除）。

use super::cli::InputFile;
use image::{GenericImageView, ImageFormat};
use std::io::Cursor;

pub const MAX_SIDE: u32 = 1500;
pub const OVERLAP: f64 = 0.10;

/// 沿長度 `len` 切段：回傳每段（起點, 長度）；最後一段貼齊尾端
pub fn segments(len: u32, max: u32, overlap: f64) -> Vec<(u32, u32)> {
    if len <= max {
        return vec![(0, len)];
    }
    let step = ((max as f64) * (1.0 - overlap)).floor().max(1.0) as u32;
    let mut out = Vec::new();
    let mut start = 0;
    while start + max < len {
        out.push((start, max));
        start += step;
    }
    out.push((len - max, max));
    out
}

/// 把一張圖變成要送給 Claude 的檔案：不用切的圖原樣送出（不重新編碼），要切的圖每段存成 JPEG。
/// P43：先照 EXIF 轉正再量長邊、切段；帶轉向標記的圖就算不用切也轉正後存成 JPEG，
/// 讓 Claude 看到的方向跟 OCR、換字一致（不靠 Claude 那端看不看 EXIF）
pub fn split_image(bytes: &[u8], image_no: usize) -> Result<Vec<InputFile>, String> {
    let format = image::guess_format(bytes).map_err(|e| format!("無法判斷圖片格式：{}", e))?;
    let img = crate::image_upright::decode(bytes).map_err(|e| format!("圖片解碼失敗：{:#}", e))?;
    let (w, h) = img.dimensions();
    let vertical = h >= w;
    let parts = segments(if vertical { h } else { w }, MAX_SIDE, OVERLAP);
    if parts.len() == 1 && !crate::image_upright::needs_turning(bytes) {
        let ext = if format == ImageFormat::Png { "png" } else { "jpg" };
        let ext = if format == ImageFormat::WebP { "webp" } else { ext };
        return Ok(vec![InputFile { name: format!("img{:02}_seg01.{}", image_no, ext), bytes: bytes.to_vec() }]);
    }
    parts
        .iter()
        .enumerate()
        .map(|(i, (start, len))| {
            let piece = if vertical { img.crop_imm(0, *start, w, *len) } else { img.crop_imm(*start, 0, *len, h) };
            let mut buf = Cursor::new(Vec::new());
            piece.to_rgb8().write_to(&mut buf, ImageFormat::Jpeg).map_err(|e| format!("切段編碼失敗：{}", e))?;
            Ok(InputFile { name: format!("img{:02}_seg{:02}.jpg", image_no, i + 1), bytes: buf.into_inner() })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_cover_whole_length_with_overlap() {
        assert_eq!(segments(1500, 1500, 0.1), [(0, 1500)]);
        assert_eq!(segments(800, 1500, 0.1), [(0, 800)]);
        // 4000px：步長 1350 → 0、1350、尾段 2500
        let s = segments(4000, 1500, 0.1);
        assert_eq!(s, [(0, 1500), (1350, 1500), (2500, 1500)]);
        for pair in s.windows(2) {
            let overlap = pair[0].0 + pair[0].1 - pair[1].0;
            assert!(overlap >= 150, "相鄰段至少重疊 10%：{:?}", pair);
        }
        assert_eq!(s.last().map(|(a, l)| a + l), Some(4000));
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 0]));
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    #[test]
    fn small_image_is_sent_as_is_and_long_image_is_cut() {
        let small = png(970, 600);
        let files = split_image(&small, 3).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "img03_seg01.png");
        assert_eq!(files[0].bytes, small, "不用切的圖不重新編碼");

        let long = split_image(&png(800, 4000), 1).unwrap();
        let names: Vec<&str> = long.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["img01_seg01.jpg", "img01_seg02.jpg", "img01_seg03.jpg"]);
        let first = image::load_from_memory(&long[0].bytes).unwrap();
        assert_eq!(first.dimensions(), (800, 1500));

        let wide = split_image(&png(3200, 500), 2).unwrap();
        assert_eq!(wide.len(), 3, "橫向長圖沿寬度切");
        assert!(split_image(b"not an image", 1).is_err());
    }

    // ── P43：EXIF 方向（送給 Claude 的圖要跟 OCR、換字用的方向一致）──
    use crate::image_upright::{needs_turning, test_exif::jpeg_bytes};

    #[test]
    fn rotated_small_image_is_re_encoded_upright() {
        let files = split_image(&jpeg_bytes(400, 100, 6), 4).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "img04_seg01.jpg");
        assert!(!needs_turning(&files[0].bytes), "送出的檔案不再帶轉向標記");
        assert_eq!(image::load_from_memory(&files[0].bytes).unwrap().dimensions(), (100, 400));
    }

    #[test]
    fn rotated_long_image_is_cut_along_its_upright_long_side() {
        // 橫存 3000×400、Orientation 6 → 看起來是 400×3000 直圖，要沿高度切
        let files = split_image(&jpeg_bytes(3000, 400, 6), 1).unwrap();
        assert_eq!(files.len(), 3);
        for f in &files {
            assert_eq!(image::load_from_memory(&f.bytes).unwrap().dimensions(), (400, 1500), "{}", f.name);
        }
    }

    #[test]
    fn normal_jpeg_is_still_sent_as_is() {
        let bytes = jpeg_bytes(400, 100, 1);
        assert_eq!(split_image(&bytes, 1).unwrap()[0].bytes, bytes);
    }
}
