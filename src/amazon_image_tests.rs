use super::*;
use crate::test_http::{serve, Route};
use std::collections::HashMap;

fn temp_cache_dir(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("shopify_lister_{}_{}_{}", name, crate::test_dirs::run_id(), nanos))
}

#[test]
fn cached_image_name_keeps_order_prefix_and_extension() {
    let png = cached_image_name(1, "https://x/a.png");
    let jpg = cached_image_name(12, "https://x/b.jpg");
    assert!(png.starts_with("01_") && png.ends_with(".png"), "{}", png);
    assert!(jpg.starts_with("12_") && jpg.ends_with(".jpg"), "{}", jpg);
    assert_eq!(png.len(), "01_".len() + 16 + ".png".len());
}

#[tokio::test]
async fn download_reports_each_image_in_order_and_uses_cache() {
    let png = b"\x89PNG fake".to_vec();
    let routes = HashMap::from([
        ("/a.png", Route { status: 200, content_type: "image/png", body: png.clone() }),
        ("/b.jpg", Route { status: 200, content_type: "text/html", body: b"<html>".to_vec() }),
        ("/e.jpg", Route { status: 200, content_type: "image/jpeg", body: vec![] }),
    ]);
    let server = serve(routes).await;
    let urls: Vec<String> = ["/a.png", "/b.jpg", "/c.jpg", "/e.jpg"]
        .iter()
        .map(|p| format!("{}{}", server.base_url, p))
        .collect();
    let dir = temp_cache_dir("dl");

    let images = download_images_to(&dir, &urls).await.expect("download");
    let indexes: Vec<usize> = images.iter().map(|i| i.index).collect();
    assert_eq!(indexes, [1, 2, 3, 4]);
    let saved = images[0].result.as_ref().expect("第 1 張應成功");
    assert_eq!(std::fs::read(saved).expect("read"), png);
    assert!(images[1].result.as_ref().unwrap_err().contains("text/html"));
    assert!(images[2].result.as_ref().unwrap_err().contains("404"));
    assert!(images[3].result.as_ref().unwrap_err().contains("為空"));
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .expect("read_dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "part"))
        .collect();
    assert!(leftovers.is_empty(), "不應留下 .part 暫存檔");

    // 第二次：已快取的第 1 張不再下載，失敗的 3 張重試
    let hits_before = server.hits();
    let again = download_images_to(&dir, &urls).await.expect("download again");
    assert_eq!(server.hits() - hits_before, 3);
    assert_eq!(again[0].result.as_ref().ok(), Some(saved));
    std::fs::remove_dir_all(&dir).ok();
}
