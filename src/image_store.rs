//! 商品圖片預存（translation-spec D2／P5 步驟 0）：抓取完成時把圖片存到 `image_store/<ASIN>/`，
//! 每張寫一列 `product_images`（路徑相對於工作目錄）。已存在的檔案不重抓。

use crate::amazon::download_images_to;
use crate::db::image_text_store::upsert_image;
use crate::models::{asin_from_url, normalize_amazon_url};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;

pub const IMAGE_STORE_DIR: &str = "image_store";

/// 每件商品一個資料夾：有 ASIN 用 ASIN，否則用商品 key 的雜湊
fn folder_name(source_url: &str) -> String {
    asin_from_url(source_url).unwrap_or_else(|| {
        let mut h = DefaultHasher::new();
        normalize_amazon_url(source_url).hash(&mut h);
        format!("h{:016x}", h.finish())
    })
}

/// 下載並記錄圖片；回傳下載失敗的提示（其他圖照常存）
pub async fn store_product_images(db_path: &Path, store_root: &Path, source_url: &str, urls: &[String]) -> Result<Vec<String>, String> {
    let key = normalize_amazon_url(source_url);
    let dir = store_root.join(folder_name(source_url));
    let images = download_images_to(&dir, urls).await.map_err(|e| format!("❌ 建立圖片預存資料夾失敗：{:#}", e))?;
    let conn = crate::db::open_db(db_path).map_err(|e| format!("❌ 開啟資料庫失敗：{:#}", e))?;
    let mut warnings = Vec::new();
    for image in images {
        match image.result {
            Ok(path) => upsert_image(&conn, &key, image.index, &image.url, &path.to_string_lossy())
                .map_err(|e| format!("❌ {:#}", e))?,
            Err(e) => warnings.push(format!("圖 {} 下載失敗：{}", image.index, e)),
        }
    }
    Ok(warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::image_text_store::list_images;
    use crate::test_http::{serve, Route};
    use std::collections::HashMap;

    #[tokio::test]
    async fn stores_files_and_rows_once_and_reports_failures() {
        let root = std::env::temp_dir().join(format!("shopify_lister_p5_store_{}", crate::test_dirs::run_id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let routes = HashMap::from([
            ("/a.jpg", Route { status: 200, content_type: "image/jpeg", body: b"jpeg-a".to_vec() }),
            ("/missing.jpg", Route { status: 404, content_type: "text/plain", body: b"no".to_vec() }),
        ]);
        let server = serve(routes).await;
        let urls = vec![format!("{}/a.jpg", server.base_url), format!("{}/missing.jpg", server.base_url)];
        let db = root.join("t.db");
        let url = "https://www.amazon.co.jp/dp/B0STORE001?th=1";

        let warnings = store_product_images(&db, &root.join("image_store"), url, &urls).await.unwrap();
        assert_eq!(warnings.len(), 1, "{:?}", warnings);
        assert!(warnings[0].starts_with("圖 2 下載失敗"));
        let conn = crate::db::open_db(&db).unwrap();
        let rows = list_images(&conn, "https://www.amazon.co.jp/dp/B0STORE001", &urls).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].idx, 1);
        assert!(rows[0].local_path.contains("B0STORE001"), "{}", rows[0].local_path);
        assert_eq!(std::fs::read(&rows[0].local_path).unwrap(), b"jpeg-a");
        let hits = server.hits();

        store_product_images(&db, &root.join("image_store"), url, &urls).await.unwrap();
        let again = list_images(&conn, "https://www.amazon.co.jp/dp/B0STORE001", &urls).unwrap();
        assert_eq!(again, rows, "同網址只留一列");
        assert_eq!(server.hits() - hits, 1, "已存在的圖不重抓（只重試失敗的那張）");
        let _ = std::fs::remove_dir_all(&root);
    }
}
