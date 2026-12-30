//! 新增商品頁兩種版面都要認得（2026-12-17：Shopify 改回 TinyMCE 描述＋一般 input 標題）。
//! 實機測試用本機假頁（`testdata/layout_*.html`）在 9222 Chrome 跑真的 probe 與填寫 JS，不碰 Shopify。

use super::*;
use crate::test_http::{serve, Route};
use chromiumoxide::cdp::browser_protocol::target::CloseTargetParams;
use futures::StreamExt;

const NEW_PATH: &str = "/store/test/products/new";

#[test]
fn probe_and_fill_know_both_layouts() {
    for (name, src) in [("probe", PROBE_JS), ("fill", FILL_JS)] {
        assert!(src.contains(r#"div[id^="product-description-"]"#), "{} 沒有 contenteditable 版面", name);
        assert!(src.contains(r#"textarea[name="descriptionHtml"]"#), "{} 沒有 TinyMCE 版面", name);
        assert!(src.contains(r#"s-internal-text-field[name="title"]"#), "{} 沒有 shadow 標題", name);
        assert!(src.contains(r#"document.querySelector('input[name="title"]')"#), "{} 沒有一般 input 標題", name);
    }
}

async fn connect() -> Browser {
    let (browser, mut handler) = Browser::connect("http://127.0.0.1:9222").await.expect("9222 Chrome 未連線");
    tokio::spawn(async move { while handler.next().await.is_some() {} });
    browser
}

/// 在自開分頁打開假頁，等就緒後只填標題與描述，回傳這兩欄的結果；分頁一定關掉
async fn fill_fixture(html: &'static [u8]) -> Result<Vec<FieldFillResult>> {
    let server = serve(std::collections::HashMap::from([(NEW_PATH, Route { status: 200, content_type: "text/html; charset=utf-8", body: html.to_vec() })])).await;
    let url = format!("{}{}", server.base_url, NEW_PATH);
    let browser = connect().await;
    let page = open_tab(&browser, CreateTargetParams::new(url.clone())).await?;
    let result = async {
        wait_new_product_page_ready(&page, &url).await?;
        let payload = FillPayload {
            title: Some("測試標題".into()),
            html: Some("<p>第一段</p><p>第二段</p>".into()),
            price: None,
            weight: None,
            inventory: None,
            seo_title: None,
            seo_description: None,
            handle: None,
            vendor: None,
            product_type: None,
            tags: vec![],
            status: None,
        };
        eval_json::<Vec<FieldFillResult>>(&page, &call_js(FILL_JS, &payload)?).await
    }
    .await;
    browser.execute(CloseTargetParams::new(page.target_id().clone())).await.expect("關閉自開分頁失敗");
    result
}

fn assert_title_and_description_ok(results: &[FieldFillResult]) {
    println!("{:#?}", results);
    for field in ["標題", "描述"] {
        let r = results.iter().find(|r| r.field == field).unwrap_or_else(|| panic!("沒有「{}」的結果", field));
        assert!(r.ok, "{} 失敗：{}", field, r.detail);
    }
}

#[tokio::test]
#[ignore = "實機：需要 9222 Chrome（本機假頁，不碰 Shopify）"]
async fn e2e_tinymce_layout_is_ready_and_filled() {
    let results = fill_fixture(include_bytes!("testdata/layout_tinymce.html")).await.expect("TinyMCE 版面應就緒並填寫");
    assert_title_and_description_ok(&results);
    let desc = results.iter().find(|r| r.field == "描述").unwrap();
    assert!(desc.detail.contains("TinyMCE"), "描述要走 TinyMCE：{}", desc.detail);
}

#[tokio::test]
#[ignore = "實機：需要 9222 Chrome（本機假頁，不碰 Shopify）"]
async fn e2e_contenteditable_layout_is_ready_and_filled() {
    let results = fill_fixture(include_bytes!("testdata/layout_contenteditable.html")).await.expect("contenteditable 版面應就緒並填寫");
    assert_title_and_description_ok(&results);
}

/// 把測試商品改成「草稿」再按「儲存」（只給實機測試；正式流程不按儲存）
const DRAFT_AND_SAVE_JS: &str = r#"(async () => {
  const sleep = (ms) => new Promise(r => setTimeout(r, ms));
  const all = () => { const a = []; const w = (r) => { for (const e of r.querySelectorAll('*')) { a.push(e); if (e.shadowRoot) w(e.shadowRoot); } }; w(document); return a; };
  const status = () => all().find(e => e.tagName === 'S-INTERNAL-QUICK-ACTIVATOR' && /^狀態：/.test(e.getAttribute('accessibilitylabel') || ''));
  const qa = status(); if (!qa) return 'no status';
  ((qa.shadowRoot && qa.shadowRoot.querySelector('button')) || qa).click(); await sleep(1200);
  const opt = all().find(e => e.tagName === 'S-INTERNAL-PICKER-OPTION' && e.getAttribute('value') === 'DRAFT');
  if (!opt) return 'no draft option'; opt.click(); await sleep(1500);
  if (status().getAttribute('accessibilitylabel') !== '狀態：草稿') return 'not draft';
  const save = all().find(e => e.tagName === 'BUTTON' && (e.textContent || '').trim() === '儲存' && !e.disabled);
  if (!save) return 'no save'; save.click(); return 'saved';
})()"#;

#[tokio::test]
#[ignore = "實機（使用者同意 12-17）：在真實商店建一個草稿測試商品並儲存，驗證既有標籤由 Admin API 補上，最後刪掉測試商品"]
async fn e2e_existing_tag_added_after_save() {
    let browser = connect().await;
    let mut product = super::tests::sample_product();
    product.title = "P31 既有標籤補上測試（測完自動刪除）".to_owned();
    product.shopify_field_overrides.insert(FIELD_TAGS, "測試標籤乙, 精選團購".to_owned());
    let new_url = new_product_url().expect("要先在 shopify_config.json 填商店代號");
    let config = CleanupConfig {
        cache_dir: std::env::temp_dir().join(format!("shopify_lister_tags_{}", crate::test_dirs::run_id())),
        timing: cleanup::DEFAULT_TIMING,
        new_product_url: new_url.clone(),
    };
    let page = open_tab(&browser, CreateTargetParams::new(new_url)).await.expect("開分頁失敗");
    let outcome = fill_page(&page, &product, &Ok(vec![]), &config, &|_| {}).await.expect("填寫失敗");
    let tags_row = outcome.report.fields.iter().find(|f| f.field == "標籤").cloned();
    println!("標籤欄：{:?}", tags_row);
    let later = outcome.tag_patch.expect("既有標籤應排入存好後補上");
    let saved: String = page.evaluate_expression(DRAFT_AND_SAVE_JS).await.unwrap().into_value().unwrap();
    println!("draft+save：{}", saved);
    let msg = tokio::time::timeout(Duration::from_secs(180), later).await;
    let href: String = page.evaluate_expression("location.href").await.unwrap().into_value().unwrap();
    let gid = href
        .split("/products/")
        .nth(1)
        .map(|rest| rest.split(['?', '/']).next().unwrap_or(""))
        .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
        .map(|id| format!("gid://shopify/Product/{}", id));
    // 不管結果如何，存好的測試商品一定刪掉
    if let Some(gid) = &gid {
        let api = admin_api::AdminApi::from_env().await.expect("Admin API");
        println!("讀回標籤：{:?}", api.product_tags(gid).await);
        api.delete_product(gid).await.expect("刪除測試商品失敗，請手動刪除");
        println!("已刪除測試商品 {}", gid);
    }
    let _ = browser.execute(CloseTargetParams::new(page.target_id().clone())).await;
    let msg = msg.expect("3 分鐘內沒有補完").expect("背景工作中斷").status;
    println!("狀態列：{}", msg);
    assert_eq!(saved, "saved");
    assert!(gid.is_some(), "沒有存成商品：{}", href);
    assert!(tags_row.is_some_and(|r| r.ok && r.detail.contains("精選團購")));
    assert!(msg.starts_with('✅') && msg.contains("精選團購"), "{}", msg);
}

#[tokio::test]
#[ignore = "實機（使用者同意 12-21）：建帶圖片的草稿測試商品，儲存後每 10 秒讀 handle 記下何時變成這次填的，最後刪掉；圖片資料夾由 P41_IMAGES 指定"]
async fn e2e_handle_timing_with_images() {
    let dir = std::path::PathBuf::from(std::env::var("P41_IMAGES").expect("要設 P41_IMAGES"));
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let images: Vec<crate::amazon::CachedImage> = files
        .iter()
        .enumerate()
        .map(|(i, p)| crate::amazon::CachedImage { index: i + 1, url: format!("https://example.invalid/{i}.jpg"), result: Ok(p.clone()) })
        .collect();
    let browser = connect().await;
    let mut product = super::tests::sample_product();
    product.title = "P41 網址代碼時間測試 LED露營燈（測完自動刪除）".to_owned();
    product.shopify_field_overrides.insert(FIELD_TAGS, "精選團購".to_owned());
    let new_url = new_product_url().expect("要先在 shopify_config.json 填商店代號");
    let config = CleanupConfig {
        cache_dir: std::env::temp_dir().join(format!("shopify_lister_p41_{}", crate::test_dirs::run_id())),
        timing: cleanup::DEFAULT_TIMING,
        new_product_url: new_url.clone(),
    };
    let page = open_tab(&browser, CreateTargetParams::new(new_url)).await.expect("開分頁失敗");
    let outcome = fill_page(&page, &product, &Ok(images), &config, &|_| {}).await.expect("填寫失敗");
    for f in &outcome.report.fields {
        println!("欄位 {}：{} {}", f.field, f.ok, f.detail);
    }
    let later = outcome.tag_patch.expect("既有標籤應排入存好後補上");
    let saved: String = page.evaluate_expression(DRAFT_AND_SAVE_JS).await.unwrap().into_value().unwrap();
    let t0 = std::time::Instant::now();
    println!("draft+save：{}", saved);
    // 等網址變成 /products/<id>
    let mut gid = None;
    for _ in 0..60 {
        let href: String = page.evaluate_expression("location.href").await.unwrap().into_value().unwrap();
        if let Some(id) = href
            .split("/products/")
            .nth(1)
            .map(|rest| rest.split(['?', '/']).next().unwrap_or("").to_owned())
            .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
        {
            gid = Some(format!("gid://shopify/Product/{}", id));
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let api = admin_api::AdminApi::from_env().await.expect("Admin API");
    if let Some(gid) = &gid {
        for _ in 0..19 {
            match api.product_identity(gid).await {
                Ok((handle, created)) => println!("+{:>3}s handle={} createdAt={}", t0.elapsed().as_secs(), handle, created),
                Err(e) => println!("+{:>3}s 讀取失敗：{:#}", t0.elapsed().as_secs(), e),
            }
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
    }
    let msg = tokio::time::timeout(Duration::from_secs(30), later).await;
    println!("狀態列：{:?}", msg.map(|r| r.ok()));
    // 不管結果如何，存好的測試商品一定刪掉
    if let Some(gid) = &gid {
        api.delete_product(gid).await.expect("刪除測試商品失敗，請手動刪除");
        println!("已刪除測試商品 {}", gid);
    }
    let _ = browser.execute(CloseTargetParams::new(page.target_id().clone())).await;
    assert_eq!(saved, "saved");
    assert!(gid.is_some(), "沒有存成商品");
}

#[tokio::test]
#[ignore = "實機＋另一支腳本操作（L1 r1 質詢 1）：填好不儲存，從後台搜尋列開一個既有商品（只看），既有標籤不可寫到那個商品；分頁 ID 寫到環境變數 L1_TAB_FILE 指定的檔案"]
async fn e2e_existing_product_opened_from_search_is_not_written() {
    let browser = connect().await;
    let mut product = super::tests::sample_product();
    product.title = "L1 質詢 1 測試（不儲存）".to_owned();
    product.shopify_field_overrides.insert(FIELD_TAGS, "精選團購".to_owned());
    let new_url = new_product_url().expect("要先在 shopify_config.json 填商店代號");
    let config = CleanupConfig {
        cache_dir: std::env::temp_dir().join(format!("shopify_lister_l1q1_{}", crate::test_dirs::run_id())),
        timing: cleanup::DEFAULT_TIMING,
        new_product_url: new_url.clone(),
    };
    let page = open_tab(&browser, CreateTargetParams::new(new_url)).await.expect("開分頁失敗");
    let outcome = fill_page(&page, &product, &Ok(vec![]), &config, &|_| {}).await.expect("填寫失敗");
    let later = outcome.tag_patch.expect("既有標籤應排入存好後補上");
    let tab_file = std::env::var("L1_TAB_FILE").expect("要設 L1_TAB_FILE");
    std::fs::write(&tab_file, page.target_id().inner()).expect("寫分頁 ID 失敗");
    println!(">>> 分頁 {} 已填好（不儲存），請從後台搜尋列開一個既有商品", page.target_id().inner());
    let msg = tokio::time::timeout(Duration::from_secs(300), later).await;
    let href: String = page.evaluate_expression("location.href").await.unwrap().into_value().unwrap();
    let _ = browser.execute(CloseTargetParams::new(page.target_id().clone())).await;
    let msg = msg.expect("5 分鐘內分頁沒有離開新增商品頁").expect("背景工作中斷").status;
    println!("分頁最後網址：{}", redact_url(&href));
    println!("狀態列：{}", msg);
    assert!(msg.contains("不是這次填的商品") && msg.contains("不補"), "{}", msg);
}
