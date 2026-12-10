//! 使用者上傳的翻譯圖（translation-spec P6 使用者裁示）：上架時取代原圖、順序不變。
//! 檢查格式（JPG／PNG／WebP，以內容判斷）與大小（20MB 內），複製到原圖旁的 `replaced/`；原圖只讀不動。

use crate::amazon::CachedImage;
use image::ImageFormat;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const MAX_UPLOAD_BYTES: u64 = 20 * 1024 * 1024;
const REPLACED_DIR: &str = "replaced";
const ALLOWED_EXT: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

fn format_ext(format: ImageFormat) -> Option<&'static str> {
    match format {
        ImageFormat::Jpeg => Some("jpg"),
        ImageFormat::Png => Some("png"),
        ImageFormat::WebP => Some("webp"),
        _ => None,
    }
}

/// 檢查上傳檔：副檔名、大小、內容格式，並確認解得開
fn check_upload(src: &Path) -> Result<(Vec<u8>, &'static str), String> {
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !ALLOWED_EXT.contains(&ext.as_str()) {
        return Err(format!("只接受 JPG／PNG／WebP 圖片（這個檔案是「.{}」）", ext));
    }
    let size = std::fs::metadata(src).map_err(|e| format!("讀不到檔案：{}", e))?.len();
    if size == 0 {
        return Err("檔案是空的".to_owned());
    }
    if size > MAX_UPLOAD_BYTES {
        return Err(format!("檔案 {:.1}MB，超過 20MB 上限", size as f64 / 1024.0 / 1024.0));
    }
    let bytes = std::fs::read(src).map_err(|e| format!("讀不到檔案：{}", e))?;
    let format = image::guess_format(&bytes).map_err(|_| "看不出圖片格式，檔案可能已損壞".to_owned())?;
    let out_ext = format_ext(format).ok_or_else(|| format!("內容是 {:?}，只接受 JPG／PNG／WebP", format))?;
    image::load_from_memory_with_format(&bytes, format).map_err(|e| format!("圖片解不開：{}", e))?;
    Ok((bytes, out_ext))
}

/// 接受一張上傳的翻譯圖：複製到 `<原圖資料夾>/replaced/imgNN_<sha256 前 12 碼>.<ext>`，回傳存放路徑（與原圖路徑同一種寫法）
pub fn accept_upload(src: &Path, original_local_path: &str, image_idx: i64) -> Result<String, String> {
    let (bytes, ext) = check_upload(src)?;
    let dir = Path::new(original_local_path).parent().unwrap_or(Path::new("")).join(REPLACED_DIR);
    std::fs::create_dir_all(&dir).map_err(|e| format!("建立資料夾失敗（{}）：{}", dir.display(), e))?;
    let digest: String = Sha256::digest(&bytes).iter().take(6).map(|b| format!("{:02x}", b)).collect();
    let dest = dir.join(format!("img{:02}_{}.{}", image_idx, digest, ext));
    // 先寫暫存檔再改名：中斷時不會留下不完整的檔案
    let tmp = dest.with_extension("part");
    std::fs::write(&tmp, &bytes).map_err(|e| format!("寫入失敗（{}）：{}", tmp.display(), e))?;
    std::fs::rename(&tmp, &dest).map_err(|e| format!("改名失敗（{}）：{}", dest.display(), e))?;
    Ok(dest.to_string_lossy().into_owned())
}

/// 取消上傳時刪除我們複製的檔案（只刪 `replaced/` 底下的，原圖永遠不刪）
pub fn remove_copy(path: &str) {
    let p = Path::new(path);
    if p.parent().and_then(|d| d.file_name()).is_some_and(|n| n == REPLACED_DIR) {
        let _ = std::fs::remove_file(p);
    }
}

/// 填 Shopify 前：有上傳翻譯圖的位置改用上傳圖（順序不變）；上傳圖不見了就列為失敗，不偷偷改用原圖
pub fn apply_replacements(images: Vec<CachedImage>, replacements: &HashMap<String, String>) -> Vec<CachedImage> {
    images
        .into_iter()
        .map(|img| match replacements.get(&img.url) {
            Some(path) if Path::new(path).is_file() => CachedImage { result: Ok(PathBuf::from(path)), ..img },
            Some(path) => CachedImage { result: Err(format!("上傳的翻譯圖不見了：{}", path)), ..img },
            None => img,
        })
        .collect()
}

/// 一件商品的取代圖（原圖網址 → 上傳圖路徑），從安裝目錄的 products.db 讀
pub fn replacements_for(product_url: &str) -> anyhow::Result<HashMap<String, String>> {
    let conn = crate::db::open_db(Path::new(crate::db::DB_PATH))?;
    crate::db::image_text_store::replacements(&conn, &crate::models::normalize_amazon_url(product_url))
}

/// CSV 匯出（備用）帶不了本機檔案：有上傳翻譯圖時在狀態列提示
pub fn csv_note(product_url: &str) -> Option<String> {
    let n = replacements_for(product_url).map(|m| m.len()).unwrap_or(0);
    (n > 0).then(|| format!("　⚠️ CSV 無法帶本機上傳的翻譯圖（{} 張），CSV 裡仍是原圖網址", n))
}

#[cfg(test)]
#[path = "image_replace_tests.rs"]
mod tests;
