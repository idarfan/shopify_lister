//! 爬蟲實機測試（需要 9222 Chrome；自開分頁，只讀 DOM，結束時 scrape_amazon 自行關閉分頁）。
//! 執行：`SCRAPE_E2E_OUT=<目錄> cargo test scrape_e2e -- --ignored --nocapture`

use super::*;
use futures::StreamExt;

const CP518_URL: &str = "https://www.amazon.co.jp/dp/B0D4C8KZ3Q";

#[tokio::test]
#[ignore = "實機：需要 9222 Chrome 與網路（SPEC-amazon-scraper 驗收）"]
async fn scrape_e2e_cp518_gallery_aplus_description_weight() {
    let (browser, mut handler) = Browser::connect("http://127.0.0.1:9222").await.expect("連不上 9222 Chrome");
    tokio::spawn(async move { while handler.next().await.is_some() {} });
    let outcome = scrape_amazon(&browser, CP518_URL, |st| println!("status: {}", st)).await.expect("抓取失敗");
    let ScrapeOutcome::Done(p, notes, _ids) = outcome else { panic!("抓取暫停（沒進度或驗證碼），分頁保留中") };
    println!("title: {}", p.title);
    println!("price_jpy: {} weight_kg: {} notes: {:?}", p.price_jpy, p.weight_kg, notes);
    for (i, u) in p.image_urls.iter().enumerate() {
        println!("image {:02}: {}", i + 1, u);
    }
    println!("description:\n{}", p.description_text);
    if let Ok(dir) = std::env::var("SCRAPE_E2E_OUT") {
        let urls = serde_json::to_string_pretty(&p.image_urls).unwrap();
        std::fs::write(format!("{}/cp518-image-urls.json", dir), urls).unwrap();
        std::fs::write(format!("{}/cp518-description.md.txt", dir), &p.description_text).unwrap();
    }

    let gallery: Vec<&String> = p.image_urls.iter().filter(|u| u.contains("/images/I/")).collect();
    let aplus = p.image_urls.iter().filter(|u| u.contains("/images/S/aplus-media-library-service-media/")).count();
    let expected = ["51GBISqQIEL", "61yGL4uk5jL", "51qfI4gtG+L", "51-ozB-8QJL", "51XLtj9+WJL", "61mKk6AVV4L", "61HQCmR8qoL"];
    let ids: Vec<&str> = gallery
        .iter()
        .map(|u| u.rsplit('/').next().unwrap().split('.').next().unwrap())
        .collect();
    assert_eq!(ids, expected, "圖庫 7 張且順序一致");
    assert_eq!(p.image_urls.len(), gallery.len() + aplus, "只有圖庫與 A+ 兩種來源");
    assert!(!p.image_urls.iter().any(|u| u.contains("/images/W/")), "不可留 AVIF 實驗路徑");
    // 下載後確認都是 Shopify 收的格式（不是 AVIF）
    let dir = std::env::temp_dir().join(format!("shopify_lister_scrape_e2e_{}", crate::test_dirs::run_id()));
    let images = download_images_to(&dir, &p.image_urls).await.expect("下載失敗");
    for img in &images {
        let path = img.result.as_ref().expect("單張下載失敗");
        let bytes = std::fs::read(path).unwrap();
        let kind = match bytes.as_slice() {
            [0xFF, 0xD8, ..] => "jpeg",
            [0x89, b'P', b'N', b'G', ..] => "png",
            _ if bytes.len() > 12 && &bytes[4..12] == b"ftypavif" => "avif",
            _ => "unknown",
        };
        println!("downloaded {:02}: {} {} ({} bytes)", img.index, kind, path.display(), bytes.len());
        assert!(matches!(kind, "jpeg" | "png"), "第 {} 張實際格式 {}", img.index, kind);
    }
    if let Ok(out) = std::env::var("SCRAPE_E2E_OUT") {
        let target = std::path::Path::new(&out).join("cp518-images");
        std::fs::create_dir_all(&target).unwrap();
        for img in &images {
            let path = img.result.as_ref().unwrap();
            std::fs::copy(path, target.join(path.file_name().unwrap())).unwrap();
        }
    }
    std::fs::remove_dir_all(&dir).ok();
    assert!(aplus > 0, "應有 A+ 圖");
    assert!((p.weight_kg - 0.86).abs() < 1e-9);
    let d = &p.description_text;
    let (a, b, c) = (d.find("## 商品特色"), d.find("## 商品規格"), d.find("## 商品說明"));
    assert!(matches!((a, b, c), (Some(a), Some(b), Some(c)) if a < b && b < c), "三段順序：\n{}", d);
    assert!(d.contains("**商品の重量**：860 g") && d.contains("**商品の寸法**"), "{}", d);
    assert_eq!(d.matches("CP518-GR").count(), 1, "型番／メーカー型番只留一筆：\n{}", d);
    for noise in ["おすすめ度", "売れ筋ランキング", "ASIN", "P.when("] {
        assert!(!d.contains(noise), "說明不應含 {}", noise);
    }
}

const BAL_URL: &str = "https://www.amazon.co.jp/dp/B0G5PNMNND";

/// 上架欄位 T5：P5 驗收商品的規格表有「商品種別：サンシェード」（Amazon 寫錯），抓取後的說明不可帶這列
#[tokio::test]
#[ignore = "實機：需要 9222 Chrome 與網路（上架欄位 T5 驗收）"]
async fn scrape_e2e_bal_drops_product_kind_row() {
    let (browser, mut handler) = Browser::connect("http://127.0.0.1:9222").await.expect("連不上 9222 Chrome");
    tokio::spawn(async move { while handler.next().await.is_some() {} });
    let outcome = scrape_amazon(&browser, BAL_URL, |st| println!("status: {}", st)).await.expect("抓取失敗");
    let ScrapeOutcome::Done(p, _notes, _ids) = outcome else { panic!("抓取暫停（沒進度或驗證碼），分頁保留中") };
    println!("description:\n{}", p.description_text);
    if let Ok(dir) = std::env::var("SCRAPE_E2E_OUT") {
        std::fs::write(format!("{}/bal-description.md.txt", dir), &p.description_text).unwrap();
    }
    assert!(p.description_text.contains("## 商品規格"), "要有規格段");
    assert!(p.description_text.contains("原産国"), "其他規格列照留");
    assert!(!p.description_text.contains("商品種別") && !p.description_text.contains("サンシェード"), "T5：不帶商品種別");
}
