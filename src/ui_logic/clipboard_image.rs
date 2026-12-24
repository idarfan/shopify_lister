//! 審閱頁右鍵「📋 複製圖片」（裁示 43）：讀本機圖檔，以點陣圖放到系統剪貼簿，可直接貼到 X 等處。

use anyhow::{Context, Result};
use std::borrow::Cow;
use std::path::Path;

/// 圖檔 → 剪貼簿要的 RGBA 點陣資料（寬, 高, 位元組）；照 EXIF 轉正（P43）
pub fn rgba_of(path: &Path) -> Result<(usize, usize, Vec<u8>)> {
    let img = crate::image_upright::open(path).with_context(|| format!("讀不到圖檔 {}", path.display()))?.to_rgba8();
    let (w, h) = img.dimensions();
    Ok((w as usize, h as usize, img.into_raw()))
}

pub fn copy_image_file(path: &Path) -> Result<()> {
    let (width, height, bytes) = rgba_of(path)?;
    let mut clipboard = arboard::Clipboard::new().context("打不開剪貼簿")?;
    clipboard
        .set_image(arboard::ImageData { width, height, bytes: Cow::Owned(bytes) })
        .context("寫入剪貼簿失敗")
}

#[cfg(test)]
mod tests {
    use super::rgba_of;

    #[test]
    fn rgba_has_four_bytes_per_pixel() {
        let dir = std::env::temp_dir().join(format!("clip-test-{}", crate::test_dirs::run_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.png");
        image::RgbImage::from_pixel(3, 2, image::Rgb([10, 20, 30])).save(&path).unwrap();
        let (w, h, bytes) = rgba_of(&path).unwrap();
        assert_eq!((w, h), (3, 2));
        assert_eq!(bytes.len(), 3 * 2 * 4);
        assert_eq!(&bytes[..4], &[10, 20, 30, 255]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// P43：剪貼簿點陣不帶 EXIF，要先轉正，貼出去才不會躺著
    #[test]
    fn rotated_photo_is_copied_upright() {
        use crate::image_upright::test_exif::{is_red, save_jpeg};
        let dir = std::env::temp_dir().join(format!("clip-exif-{}", crate::test_dirs::run_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.jpg");
        save_jpeg(&path, 400, 100, 6);
        let (w, h, bytes) = rgba_of(&path).unwrap();
        assert_eq!((w, h), (100, 400));
        assert!(is_red(&bytes[..4]), "左上角是紅（紅在上）");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Windows 實機：複製後從系統剪貼簿讀回，尺寸與像素一致（會改寫剪貼簿）
    #[test]
    #[ignore = "實機：會改寫系統剪貼簿"]
    fn copy_then_read_back_from_system_clipboard() {
        let dir = std::env::temp_dir().join(format!("clip-live-{}", crate::test_dirs::run_id()));
        std::fs::create_dir_all(&dir).unwrap();
        // CLIP_FILE＝改用指定的實際圖檔（審查 r2：用商品圖驗證）
        let path = match std::env::var("CLIP_FILE") {
            Ok(p) => std::path::PathBuf::from(p),
            Err(_) => {
                let p = dir.join("b.png");
                image::RgbImage::from_fn(40, 30, |x, y| image::Rgb([x as u8 * 6, y as u8 * 8, 100])).save(&p).unwrap();
                p
            }
        };
        let (w, h, _) = super::rgba_of(&path).unwrap();
        super::copy_image_file(&path).unwrap();
        let back = arboard::Clipboard::new().unwrap().get_image().unwrap();
        println!("file {}: {}x{}; clipboard image: {}x{}, {} bytes", path.display(), w, h, back.width, back.height, back.bytes.len());
        assert_eq!((back.width, back.height), (w, h));
        let (_, _, expected) = super::rgba_of(&path).unwrap();
        assert_eq!(back.bytes.as_ref(), expected.as_slice(), "像素一致");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_file_is_an_error() {
        let err = rgba_of(std::path::Path::new("no/such/file.png")).unwrap_err();
        assert!(format!("{:#}", err).contains("讀不到圖檔"));
    }
}
