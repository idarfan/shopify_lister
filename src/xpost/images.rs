//! P3 附圖前處理：超過設定檔 `x_image_max_bytes` 的圖先壓縮到暫存資料夾，用完就刪，原圖不動。
//! AVIF 不會出現：附圖只來自換字圖（PNG）與使用者上傳的翻譯圖（只接受 JPG／PNG／WebP），X 都支援。

use anyhow::{Context, Result};
use image::codecs::jpeg::JpegEncoder;
use std::path::{Path, PathBuf};

const JPEG_QUALITY: u8 = 85;
/// 每次縮小到原尺寸的比例（壓成 JPEG 仍超過上限時）
const SHRINK: f32 = 0.8;
const MAX_SHRINKS: usize = 8;

/// 暫存資料夾：離開作用域時整個刪掉
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 準備要上傳的檔案：沒超過上限的直接用原路徑；超過的壓縮到暫存資料夾
pub fn prepare(paths: &[PathBuf], max_bytes: u64, temp_root: &Path) -> Result<(Vec<PathBuf>, TempDir)> {
    let dir = TempDir(temp_root.join(format!("shopify_lister_xpost_{}", std::process::id())));
    let mut out = Vec::with_capacity(paths.len());
    for (i, p) in paths.iter().enumerate() {
        let size = std::fs::metadata(p).with_context(|| format!("讀不到附圖：{}", p.display()))?.len();
        if size <= max_bytes {
            out.push(p.clone());
            continue;
        }
        std::fs::create_dir_all(dir.path()).context("建立附圖暫存資料夾失敗")?;
        let target = dir.path().join(format!("{:02}.jpg", i + 1));
        compress(p, &target, max_bytes)?;
        out.push(target);
    }
    Ok((out, dir))
}

/// 轉成 JPEG；仍超過上限就逐次縮小尺寸。重新編碼不帶 EXIF，先照方向轉正（P43）
fn compress(src: &Path, target: &Path, max_bytes: u64) -> Result<()> {
    let mut img = crate::image_upright::open(src).with_context(|| format!("讀取附圖失敗：{}", src.display()))?.to_rgb8();
    for _ in 0..=MAX_SHRINKS {
        let mut buf = Vec::new();
        JpegEncoder::new_with_quality(&mut buf, JPEG_QUALITY).encode_image(&img).context("壓縮附圖失敗")?;
        if buf.len() as u64 <= max_bytes {
            return std::fs::write(target, buf).context("寫出壓縮附圖失敗");
        }
        let (w, h) = (img.width() as f32 * SHRINK, img.height() as f32 * SHRINK);
        img = image::imageops::resize(&img, w.max(1.0) as u32, h.max(1.0) as u32, image::imageops::FilterType::Triangle);
    }
    anyhow::bail!("附圖 {} 壓縮 {} 次仍超過上限 {} bytes", src.display(), MAX_SHRINKS, max_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_upright::test_exif::{is_blue, is_red, save_jpeg};

    /// P43：壓縮附圖會重新編碼、不帶 EXIF，要先轉正，貼到 X／Threads 才不會躺著
    #[test]
    fn compressed_photo_is_turned_upright() {
        let root = std::env::temp_dir().join(format!("xpost_images_exif_{}", crate::test_dirs::run_id()));
        std::fs::create_dir_all(&root).unwrap();
        let src = root.join("in.jpg");
        save_jpeg(&src, 400, 100, 6);
        let size = std::fs::metadata(&src).unwrap().len();
        let (out, _tmp) = prepare(std::slice::from_ref(&src), size - 1, &root).unwrap();
        assert_ne!(out[0], src, "超過上限要壓縮");
        let img = image::open(&out[0]).unwrap().to_rgb8();
        let (w, h) = img.dimensions();
        assert!(h > w, "轉正後是直圖：{}×{}", w, h);
        assert!(is_red(&img.get_pixel(w / 2, h / 8).0), "紅在上");
        assert!(is_blue(&img.get_pixel(w / 2, h * 7 / 8).0), "藍在下");
        drop(_tmp);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn small_file_is_passed_through() {
        let root = std::env::temp_dir().join(format!("xpost_images_pass_{}", crate::test_dirs::run_id()));
        std::fs::create_dir_all(&root).unwrap();
        let src = root.join("in.jpg");
        save_jpeg(&src, 40, 10, 6);
        let (out, _tmp) = prepare(std::slice::from_ref(&src), u64::MAX, &root).unwrap();
        assert_eq!(out, vec![src], "沒超過上限照原檔送（EXIF 跟著走，由 X／Threads 轉正）");
        let _ = std::fs::remove_dir_all(&root);
    }
}
