use super::*;
use chrono::Local;
use chromiumoxide::cdp::browser_protocol::target::{CloseTargetParams, CreateBrowserContextParams};
use chromiumoxide::cdp::browser_protocol::emulation::SetDeviceMetricsOverrideParams;
use chromiumoxide::page::ScreenshotParams;
use futures::StreamExt;
use std::collections::BTreeMap;
use std::path::PathBuf;
use tokio::time::timeout;

pub(super) fn sample_product() -> ListedProduct {
    ListedProduct {
        id: "test".to_owned(),
        amazon_url: "https://www.amazon.co.jp/dp/TEST".to_owned(),
        title: "測試商品 web-fill S1（請勿儲存）".to_owned(),
        description_text: "測試描述第一段\n\n- 項目一\n- 項目二".to_owned(),
        price_jpy: 1000.0,
        jpy_to_twd_rate: 0.21,
        multiplier: 1.0,
        weight_kg: 0.35,
        forwarding_fee_twd: 0.0,
        domestic_shipping_twd: 0.0,
        final_price_twd: 1234.4,
        image_urls: vec![],
        shopify_field_overrides: BTreeMap::new(),
        updated_at: String::new(),
    }
}

/// 單元測試用的假商店網址（真的商店代號在 shopify_config.json，不進版控）
const TEST_PRODUCTS_URL: &str = "https://admin.shopify.com/store/example-shop/products";

#[test]
fn format_weight_trims_trailing_zeros() {
    assert_eq!(format_weight_kg(0.35), "0.35");
    assert_eq!(format_weight_kg(2.0), "2");
    assert_eq!(format_weight_kg(1.2344), "1.234");
    assert_eq!(format_weight_kg(0.0004), "0");
}

#[test]
fn payload_has_core_fields() {
    let product = sample_product();
    let (payload, failed) = build_fill_payload(&product);
    assert!(failed.is_empty());
    assert_eq!(payload.title.as_deref(), Some("測試商品 web-fill S1（請勿儲存）"));
    assert_eq!(payload.price.as_deref(), Some("1234"));
    assert_eq!(payload.weight.as_deref(), Some("0.35"));
    let expected_html = markdown_to_shopify_html(&product.description_text);
    assert_eq!(payload.html.as_deref(), Some(expected_html.as_str()));
}

#[test]
fn payload_reports_unfillable_fields_instead_of_filling() {
    let product = ListedProduct {
        title: "  ".to_owned(),
        weight_kg: 0.0,
        final_price_twd: f64::NAN,
        ..sample_product()
    };
    let (payload, failed) = build_fill_payload(&product);
    assert_eq!(payload.title, None);
    assert_eq!(payload.price, None);
    assert_eq!(payload.weight, None);
    let names: Vec<&str> = failed.iter().map(|f| f.field.as_str()).collect();
    assert_eq!(names, ["標題", "售價", "重量"]);
    assert!(failed.iter().all(|f| !f.ok));
}

#[test]
fn call_js_strips_trailing_semicolon_and_passes_json() {
    let expr = call_js("(x) => {\n  return x;\n};\n", &"a\"b").unwrap();
    assert_eq!(expr, "((x) => {\n  return x;\n})(\"a\\\"b\")");
}

#[test]
fn embedded_js_files_are_single_arrow_functions() {
    for src in [PROBE_JS, FILL_JS] {
        let body = src.trim_end().trim_end_matches(';');
        assert!(body.ends_with('}'), "JS 檔結尾應為函式本體");
        assert!(body.contains(") => {"), "JS 檔應為箭頭函式");
    }
}

#[test]
fn fill_js_never_clicks_anything() {
    // 使用者裁示 1：只填不存。例外（2026-12-13 裁示）：SEO-1 點開
    // 「搜尋引擎產品資訊」編輯區、SEO-3 廠商/類型/標籤 popover 的觸發與選取，
    // 共三個 click；不得點儲存／發佈／submit。
    // P2（P0 決定：狀態填草稿）：另加狀態選單的「打開」與「選草稿」兩個 click，只在狀態區塊內
    assert_eq!(FILL_JS.matches(".click(").count(), 5, "只准 SEO 編輯區＋popover 觸發＋選項＋狀態選單兩個 click");
    let status_block = FILL_JS.split("await record(\"狀態\"").nth(1).and_then(|s| s.split("// SEO-1").next()).unwrap();
    assert_eq!(status_block.matches(".click(").count(), 2, "狀態區塊只點選單與選項");
    assert!(status_block.contains("s-internal-quick-activator[accessibilitylabel^=\\\"狀態\\\"]") || status_block.contains(r#"accessibilitylabel^="狀態""#));
    assert!(FILL_JS.contains("搜尋引擎產品資訊"));
    assert!(FILL_JS.contains("搜尋或新增廠商") && FILL_JS.contains("搜尋或新增標籤"));
    assert!(FILL_JS.contains("新增「"), "新值走「新增「值」」按鈕");
    for src in [FILL_JS, images::MEDIA_JS] {
        assert!(!src.contains("submit"));
    }
    assert!(!images::MEDIA_JS.contains(".click("));
}

#[test]
fn media_js_is_single_arrow_function() {
    let body = images::MEDIA_JS.trim_end().trim_end_matches(';');
    assert!(body.ends_with('}') && body.contains(") => {"));
}

#[test]
fn redact_url_drops_query_and_fragment() {
    assert_eq!(
        redact_url("https://accounts.shopify.com/lookup?rid=abc&x=1#top"),
        "https://accounts.shopify.com/lookup"
    );
    assert_eq!(redact_url("https://a.b/c"), "https://a.b/c");
}

fn media(uploaded: &[&str], previews: usize) -> images::MediaState {
    images::MediaState {
        uploaded: uploaded.iter().map(|s| s.to_string()).collect(),
        previews,
    }
}

#[test]
fn check_media_requires_count_and_order() {
    use images::{check_media, MediaCheck};
    let stems = vec!["01_aaa".to_owned(), "02_bbb".to_owned()];
    let cdn = |f: &str| format!("https://cdn.shopify.com/s/files/1/0869/3635/5064/files/{}?v=1", f);
    let a = cdn("01_aaa_800x800.jpg");
    let b = cdn("02_bbb_0f3c.jpg");
    assert_eq!(check_media(&stems, &media(&[&a], 1)), MediaCheck::Pending);
    assert_eq!(check_media(&stems, &media(&[&a, &b], 1)), MediaCheck::Pending, "仍有預覽圖＝上傳中");
    assert_eq!(check_media(&stems, &media(&[&a, &b], 0)), MediaCheck::Done);
    assert!(matches!(check_media(&stems, &media(&[&b, &a], 0)), MediaCheck::Mismatch(_)));
    assert!(matches!(check_media(&stems, &media(&[&a, &b, &a], 0)), MediaCheck::Mismatch(_)));
}

#[test]
fn fill_report_counts() {
    let r = |field: &str, ok: bool| FieldFillResult {
        field: field.to_owned(),
        ok,
        detail: String::new(),
    };
    let report = FillReport {
        fields: vec![r("標題", true), r("描述", true), r("售價", false), r("重量", true)],
    };
    assert_eq!(report.filled_count(), 3);
    let failed: Vec<&str> = report.failed().iter().map(|f| f.field.as_str()).collect();
    assert_eq!(failed, ["售價"]);
}

// ---- 實機測試：cargo test -- --ignored --test-threads=1
// 需要 9222 Chrome（填寫測試另需已登入 Shopify 後台）。
// 只填不存：截圖後用 Target.closeTarget 關掉自開分頁，不點任何按鈕。
// 截圖存到環境變數 S1_EVIDENCE_DIR（未設定時存到系統暫存目錄）。

async fn connect() -> Browser {
    let (browser, mut handler) = Browser::connect("http://127.0.0.1:9222")
        .await
        .expect("9222 Chrome 未連線");
    tokio::spawn(async move { while handler.next().await.is_some() {} });
    browser
}

/// 關閉測試自開的分頁（只關自己開的，不點任何按鈕）
async fn close_tab(browser: &Browser, page: &Page) {
    browser
        .execute(CloseTargetParams::new(page.target_id().clone()))
        .await
        .expect("關閉自開分頁失敗");
}

async fn save_screenshot(page: &Page, name: &str) -> PathBuf {
    let dir = std::env::var("S1_EVIDENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let ts = Local::now().format("%Y%m%d-%H%M%S");
    let path = dir.join(format!("{}-{}.png", name, ts));
    // Shopify 後台在內層容器捲動，full_page 截不到；放大視窗並把內層捲動歸零，讓四欄都入鏡（只改檢視，不改表單）
    page.execute(SetDeviceMetricsOverrideParams::new(1440, 1400, 1.0, false))
        .await
        .expect("設定截圖視窗大小失敗");
    page.evaluate_expression(
        "document.querySelectorAll('*').forEach(el => { if (el.scrollTop > 0) el.scrollTop = 0; })",
    )
    .await
    .expect("捲動歸零失敗");
    sleep(Duration::from_millis(500)).await;
    let png = page
        .screenshot(ScreenshotParams::builder().build())
        .await
        .expect("截圖失敗");
    std::fs::write(&path, png).expect("寫入截圖失敗");
    path
}

/// 本機 HTTP 伺服器提供 1／2／3 數字測試圖（紅、綠、藍），讓截圖一眼看出順序
async fn serve_numbered_images() -> (crate::test_http::TestServer, Vec<String>) {
    use crate::test_http::{serve, Route};
    let png = |body: &[u8]| Route { status: 200, content_type: "image/png", body: body.to_vec() };
    let routes = std::collections::HashMap::from([
        ("/s2-test-1.png", png(include_bytes!("testdata/s2-test-1.png"))),
        ("/s2-test-2.png", png(include_bytes!("testdata/s2-test-2.png"))),
        ("/s2-test-3.png", png(include_bytes!("testdata/s2-test-3.png"))),
    ]);
    let server = serve(routes).await;
    let urls = (1..=3)
        .map(|i| format!("{}/s2-test-{}.png", server.base_url, i))
        .collect();
    (server, urls)
}

/// 測試用清理設定：待清理清單放暫存目錄，等待時間縮短
fn test_cleanup_config() -> CleanupConfig {
    CleanupConfig {
        cache_dir: std::env::temp_dir().join(format!("shopify_lister_s2b_{}", crate::test_dirs::run_id())),
        timing: CleanupTiming {
            settle: Duration::from_secs(3),
            recheck: Duration::from_secs(5),
        },
        new_product_url: new_product_url().expect("實機測試要先在 shopify_config.json 填商店代號"),
    }
}

#[tokio::test]
#[ignore = "實機：需要 9222 Chrome 已登入 Shopify 後台與 SHOPIFY_CLIENT_ID／SECRET；上傳 3 張測試圖，關分頁後由程式自動刪除（裁示 7）"]
async fn e2e_fill_upload_then_cleanup_after_tab_closed() {
    let browser = connect().await;
    let (_server, urls) = serve_numbered_images().await;
    let product = ListedProduct { image_urls: urls.clone(), ..sample_product() };
    // 圖片快取放 WSL 暫存目錄：走與正式版相同的下載與命名，再經 wslpath 給 Windows 端 Chrome 讀
    let config = test_cleanup_config();
    let images = crate::amazon::download_images_to(&config.cache_dir, &product.image_urls).await;
    let page = open_tab(&browser, CreateTargetParams::new(new_product_url().unwrap()))
        .await
        .expect("開分頁失敗");
    let filled = fill_page(&page, &product, &images, &config, &|_| {}).await;
    if filled.is_err() {
        close_tab(&browser, &page).await;
    }
    let outcome = filled.expect("填寫失敗");
    let report = outcome.report;
    sleep(Duration::from_secs(2)).await;
    let after: serde_json::Value = eval_json(&page, AFTER_FILL_JS).await.expect("讀回失敗");
    let media: serde_json::Value = eval_json(&page, &call_js(images::MEDIA_JS, &()).unwrap())
        .await
        .expect("讀取媒體區失敗");
    let shot = save_screenshot(&page, "s2b-e2e-fill").await;
    let pending = std::fs::read_to_string(cleanup::pending_path(&config.cache_dir)).unwrap_or_default();
    println!("report: {:#?}", report);
    println!("after 2s: {}", after);
    println!("media: {}", media);
    println!("pending before close: {}", pending);
    println!("screenshot: {}", shot.display());

    // 不儲存直接關分頁 → 使用者裁示（S2b r2 質詢 2 折衷）：不當下刪，留在清單；下次啟動時補清
    let closed_at = Instant::now();
    close_tab(&browser, &page).await;
    let cleanup = outcome.cleanup.expect("應有背景清理工作");
    let watched = timeout(Duration::from_secs(120), cleanup)
        .await
        .expect("盯分頁逾時")
        .expect("清理工作中斷")
        .expect("盯分頁失敗");
    println!("watch ({:.1} 秒): {:#?}", closed_at.elapsed().as_secs_f64(), watched);
    let pending_deferred = std::fs::read_to_string(cleanup::pending_path(&config.cache_dir)).unwrap_or_default();
    println!("pending after close (deferred): {}", pending_deferred);

    // 模擬下次啟動：cleanup_pending_in 用 Target.getTargetInfo 確認分頁已不在 → 補清。
    // 剛上傳時搜尋索引可能還沒更新（S3 r1 實測），被判「使用中」的會留在清單；模擬再啟動，直到清單清空
    let started_at = Instant::now();
    let mut rounds = 0;
    let mut all_lines: Vec<String> = Vec::new();
    let pending_after = loop {
        rounds += 1;
        let lines = cleanup::cleanup_pending_in(&browser, &config.cache_dir, &config.new_product_url, config.timing)
            .await
            .expect("啟動補清失敗");
        println!("startup cleanup 第 {} 次 ({:.1} 秒): {:#?}", rounds, started_at.elapsed().as_secs_f64(), lines);
        all_lines.extend(lines);
        let pending = std::fs::read_to_string(cleanup::pending_path(&config.cache_dir)).unwrap_or_default();
        let left = serde_json::from_str::<Vec<cleanup::PendingUpload>>(&pending).unwrap_or_default();
        if left.is_empty() || started_at.elapsed() > Duration::from_secs(300) {
            break pending;
        }
        sleep(Duration::from_secs(20)).await;
    };
    println!("pending after cleanup: {}", pending_after);
    let log = std::fs::read_to_string(config.cache_dir.join("upload_cleanup.log")).unwrap_or_default();
    println!("cleanup log: {}", log);
    let file_ids: Vec<String> = serde_json::from_str::<Vec<cleanup::PendingUpload>>(&pending_deferred)
        .expect("清單格式")
        .into_iter()
        .flat_map(|p| p.file_ids)
        .collect();
    assert!(watched.deferred && watched.outcome.contains("關閉"), "{:#?}", watched);
    assert!(watched.deleted.is_empty());
    assert_eq!(file_ids.len(), 3, "關分頁後 3 個檔案應留在清單：{}", pending_deferred);
    let cleaned = cleanup::CleanupReport { deleted: file_ids, ..Default::default() };

    // 用 Admin API 再查一次：3 個檔案都已不存在
    let api = admin_api::AdminApi::from_env().await.expect("Admin API 連線失敗");
    let ids: Vec<String> = cleaned.deleted.clone();
    let mut states = Vec::new();
    for id in &ids {
        states.push(api.file_use(id).await.expect("查詢失敗"));
    }
    println!("after delete: {:?}", ids.iter().zip(&states).collect::<Vec<_>>());
    std::fs::remove_dir_all(&config.cache_dir).ok();

    // 標題、描述、售價、重量、庫存（S3 裁示 12）、SEO 標題、SEO 描述、Handle（SEO-1）、圖片、圖片 alt、圖片清理
    assert_eq!(report.filled_count(), 11, "{:#?}", report);
    assert!(report.failed().is_empty(), "{:#?}", report);
    assert!(pending.contains(page.target_id().inner()), "上傳後應記進待清理清單：{}", pending);
    let uploaded: Vec<&str> = media["uploaded"]
        .as_array()
        .expect("uploaded")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert_eq!(uploaded.len(), 3, "{}", media);
    // SEO-1：上傳前改名 <handle>-01…（sample_product 的 handle 是 jp-test，見報告的 Handle 欄）
    let count = images.as_ref().expect("快取").len();
    let names: Vec<String> = (1..=count).map(|i| format!("jp-test-{:02}", i)).collect();
    for (src, stem) in uploaded.iter().zip(&names) {
        assert!(src.contains(&format!("/files/{}", stem)), "順序不符：{} vs {}", src, stem);
    }
    assert_eq!(after["saveVisible"], true, "{}", after);
    assert_eq!(after["title"], "測試商品 web-fill S1（請勿儲存）");
    assert_eq!(cleaned.deleted.len(), 3, "{:#?}", cleaned);
    assert!(cleaned.kept_in_use.is_empty() && cleaned.missing.is_empty());
    assert!(states.iter().all(|s| *s == admin_api::FileUse::Missing), "{:?}", states);
    assert!(!pending_after.contains(page.target_id().inner()), "清理後應移出待清理清單");
    // 每一輪都是啟動補清；各輪刪除數加總＝3（索引延遲時會分好幾輪）
    let deleted_total: usize = all_lines
        .iter()
        .filter_map(|l| l.split("刪除 ").nth(1)?.split(' ').next()?.parse::<usize>().ok())
        .sum();
    assert!(all_lines.iter().all(|l| l.contains("啟動補清")), "{:?}", all_lines);
    assert_eq!(deleted_total, 3, "{:?}", all_lines);
}

#[test]
fn file_create_ids_are_parsed_from_graphql_response() {
    let body = r#"{"data":{"fileCreate":{"files":[{"id":"gid://shopify/MediaImage/1","status":"UPLOADED"},
        {"id":"gid://shopify/MediaImage/2"}],"userErrors":[]}}}"#;
    assert_eq!(
        file_ids::parse_file_create_ids(body),
        vec!["gid://shopify/MediaImage/1", "gid://shopify/MediaImage/2"]
    );
    assert!(file_ids::parse_file_create_ids(r#"{"data":{"stagedUploadsCreate":{}}}"#).is_empty());
    assert!(file_ids::parse_file_create_ids("not json").is_empty());
}

#[test]
fn tab_state_is_editing_only_on_new_product_page() {
    use cleanup::{tab_state, TabState};
    let url = format!("{}/new", TEST_PRODUCTS_URL);
    assert_eq!(tab_state(&url, &url), TabState::Editing);
    assert_eq!(tab_state(&format!("{}?x=1#y", url), &url), TabState::Editing);
    assert_eq!(
        tab_state(&format!("{}/1234567890?x=1", TEST_PRODUCTS_URL), &url),
        TabState::Saved("gid://shopify/Product/1234567890".to_owned())
    );
    assert_eq!(tab_state(TEST_PRODUCTS_URL, &url), TabState::ProductList);
    assert_eq!(tab_state(&format!("{}/?x=1", TEST_PRODUCTS_URL), &url), TabState::ProductList);
    assert_eq!(
        tab_state(&format!("{}/12ab?x=1", TEST_PRODUCTS_URL), &url),
        TabState::Left(format!("{}/12ab", TEST_PRODUCTS_URL)),
        "記錄路徑時去掉查詢字串"
    );
    assert_eq!(
        tab_state("https://accounts.shopify.com/lookup", &url),
        TabState::Left("https://accounts.shopify.com/lookup".to_owned())
    );
}

#[tokio::test]
async fn pending_list_add_replace_remove() {
    use cleanup::{add_pending, keep_pending_only, pending_path, PendingUpload};
    let dir = std::env::temp_dir().join(format!("shopify_lister_pending_{}", crate::test_dirs::run_id()));
    let path = pending_path(&dir);
    let entry = |t: &str, ids: &[&str]| PendingUpload {
        target_id: t.to_owned(),
        file_ids: ids.iter().map(|s| s.to_string()).collect(),
        uploaded_at: "2026-12-02T00:00:00+08:00".to_owned(),
    };
    add_pending(&path, entry("A", &["1"])).await.unwrap();
    add_pending(&path, entry("B", &["2", "3"])).await.unwrap();
    add_pending(&path, entry("A", &["4"])).await.unwrap(); // 同分頁覆蓋
    let list: Vec<PendingUpload> = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(list, vec![entry("B", &["2", "3"]), entry("A", &["4"])]);
    // 只留部分檔案（索引延遲待再確認）：其他筆不動、順序不變
    keep_pending_only(&path, "B", &["3".to_owned()]).await.unwrap();
    let list: Vec<PendingUpload> = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(list, vec![entry("B", &["3"]), entry("A", &["4"])]);
    // 空清單＝整筆移除
    keep_pending_only(&path, "B", &[]).await.unwrap();
    let list: Vec<PendingUpload> = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(list, vec![entry("A", &["4"])]);
    assert!(!path.with_extension("part").exists());
    std::fs::remove_dir_all(&dir).ok();
}

/// 填值 2 秒後只讀檢查：各欄現值、描述 textarea 值、「儲存」按鈕是否可見（不點擊）
const AFTER_FILL_JS: &str = r#"(() => {
  const deep = (root, sel) => { let out = [...root.querySelectorAll(sel)];
    for (const el of root.querySelectorAll('*')) if (el.shadowRoot) out = out.concat(deep(el.shadowRoot, sel));
    return out; };
  const visible = el => { const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0; };
  // 兩種版面：標題在 shadow root（12-11）或一般 input（12-17）；描述 contenteditable（12-11）或 TinyMCE textarea（12-17）
  const host = document.querySelector('s-internal-text-field[name="title"]');
  const title = (host && host.shadowRoot && host.shadowRoot.querySelector('input[name="title"]')) || document.querySelector('input[name="title"]');
  const ed = document.querySelector('div[id^="product-description-"][contenteditable="true"]');
  const ta = document.querySelector('textarea[name="descriptionHtml"]');
  return JSON.stringify({
    title: title ? title.value : null,
    price: document.querySelector('input[name="price"]').value,
    weight: document.querySelector('input[name="weight"]').value,
    descriptionHtml: ed ? ed.innerHTML : (ta ? ta.value : null),
    saveVisible: deep(document, 'button').some(b => b.innerText.trim() === '儲存' && visible(b)),
  });
})()"#;

#[tokio::test]
#[ignore = "實機：需要 9222 Chrome"]
async fn e2e_not_logged_in_reports_login_message() {
    let browser = connect().await;
    // 隔離的 browser context：沒有任何 cookie，等同未登入；不碰使用者原有分頁與 cookie
    let ctx = browser
        .create_browser_context(CreateBrowserContextParams::default())
        .await
        .expect("建立隔離 context 失敗");
    let params = CreateTargetParams::builder()
        .url(new_product_url().unwrap())
        .browser_context_id(ctx.clone())
        .build()
        .expect("CreateTargetParams");
    let page = open_tab(&browser, params).await.expect("開分頁失敗");
    let err = fill_page(&page, &sample_product(), &Ok(vec![]), &test_cleanup_config(), &|_| {})
        .await
        .expect_err("未登入時應回傳錯誤");
    close_tab(&browser, &page).await;
    println!("error: {:#}", err);
    browser
        .dispose_browser_context(ctx)
        .await
        .expect("關閉隔離 context 失敗");
    let msg = format!("{:#}", err);
    assert!(msg.contains(MSG_NOT_LOGGED_IN));
    assert!(!msg.contains('?'), "錯誤訊息的網址不應含查詢字串：{}", msg);
}

#[tokio::test]
#[ignore = "實機：需要 9222 Chrome 已登入 Shopify 後台"]
async fn e2e_unexpected_page_is_not_reported_as_login() {
    let browser = connect().await;
    // 開商品列表頁（不是新增商品頁）：已登入但網址不符，只讀不填
    let page = open_tab(&browser, CreateTargetParams::new(store_products_url().unwrap()))
        .await
        .expect("開分頁失敗");
    let started = Instant::now();
    let result = fill_page(&page, &sample_product(), &Ok(vec![]), &test_cleanup_config(), &|_| {}).await.map(|o| o.report);
    let elapsed = started.elapsed();
    close_tab(&browser, &page).await;
    let err = result.expect_err("網址不符時應回傳錯誤");
    println!("error: {:#}（{:.1} 秒）", err, elapsed.as_secs_f64());
    let msg = format!("{:#}", err);
    assert!(msg.contains(MSG_UNEXPECTED_PAGE), "{}", msg);
    assert!(!msg.contains(MSG_NOT_LOGGED_IN));
    assert!(elapsed >= UNEXPECTED_PAGE_GRACE);
}

#[tokio::test]
#[ignore = "實機＋手動：程式填好後由使用者檢查、移除第 3 張圖、按儲存；驗證儲存後商品圖保留、移除的那張被刪除（S2b 驗收）"]
async fn e2e_manual_save_keeps_product_images() {
    let browser = connect().await;
    let (_server, urls) = serve_numbered_images().await;
    let product = ListedProduct {
        title: "測試商品 web-fill S2b 儲存測試（驗收後刪除）".to_owned(),
        image_urls: urls,
        ..sample_product()
    };
    // 與正式版相同的等待時間（DEFAULT_TIMING），只把待清理清單放暫存目錄
    let config = CleanupConfig { timing: cleanup::DEFAULT_TIMING, ..test_cleanup_config() };
    let images = crate::amazon::download_images_to(&config.cache_dir, &product.image_urls).await;
    let page = open_tab(&browser, CreateTargetParams::new(new_product_url().unwrap()))
        .await
        .expect("開分頁失敗");
    let outcome = fill_page(&page, &product, &images, &config, &|_| {}).await.expect("填寫失敗");
    println!("report: {:#?}", outcome.report);
    // S2b r1 質詢 3：測試商品先由使用者改成「草稿」再儲存，避免對外公開
    println!(">>> 請到 Chrome 分頁：狀態改「草稿」、移除第 3 張（藍色 3）後按「儲存」，留在商品頁。程式最多等 15 分鐘。");
    let cleanup = outcome.cleanup.expect("應有背景清理工作");
    let left_at = Instant::now();
    let cleaned = timeout(Duration::from_secs(900), cleanup)
        .await
        .expect("等待逾時：15 分鐘內沒有儲存或關閉分頁")
        .expect("清理工作中斷")
        .expect("清理失敗");
    let href = eval_json::<String>(&page, "JSON.stringify(location.href)").await.unwrap_or_default();
    let shot = save_screenshot(&page, "s2b-e2e-saved").await;
    println!("cleanup（填完後 {:.0} 秒）: {:#?}", left_at.elapsed().as_secs_f64(), cleaned);
    println!("tab url: {}", redact_url(&href));
    println!("screenshot: {}", shot.display());
    let api = admin_api::AdminApi::from_env().await.expect("Admin API 連線失敗");
    for id in cleaned.kept_in_use.iter().chain(&cleaned.deleted) {
        println!("{} → {:?}", id, api.file_use(id).await.expect("查詢失敗"));
    }
    std::fs::remove_dir_all(&config.cache_dir).ok();
    assert_eq!(cleaned.kept_in_use.len(), 2, "儲存後商品圖應保留 2 張：{:#?}", cleaned);
    assert_eq!(cleaned.deleted.len(), 1, "移除的第 3 張應被刪除：{:#?}", cleaned);
    // 分頁留給使用者（含已儲存的測試商品），由使用者自行刪除商品
}

#[test]
fn description_editor_id_is_not_hardcoded() {
    // 編輯器 ID 由 React 動態產生（實測 -rn、-ro、-rk），JS 只能用前綴 product-description- 找
    // 或從 textarea 讀，不得寫死完整 ID、不得用雜湊 class 定位。
    // 2026-12-17 Shopify 改回 TinyMCE 版面，兩種版面都要認得（見 web_fill_layout_tests.rs）。
    for (name, src) in [("probe", PROBE_JS), ("fill", FILL_JS)] {
        for id in ["product-description-rn", "product-description-ro", "product-description-rk"] {
            assert!(!src.contains(&format!("{}\"", id)) && !src.contains(&format!("{}_ifr", id)), "{} 寫死了編輯器 ID {}", name, id);
        }
        assert!(!src.contains("_Content_d6iqt_19"), "{} 寫死了雜湊 class", name);
        assert!(
            src.contains(r#"div[id^="product-description-"]"#),
            "{} 沒有用 id 前綴找描述編輯器",
            name
        );
    }
}

#[tokio::test]
#[ignore = "實機＋手動：程式填好後由使用者按頂部「捨棄」（程式不點）；驗證捨棄後不必關分頁也會刪掉這次上傳的 3 張（S2b r1 必改 1）"]
async fn e2e_manual_discard_deletes_uploads() {
    let browser = connect().await;
    let (_server, urls) = serve_numbered_images().await;
    let product = ListedProduct { image_urls: urls, ..sample_product() };
    let config = CleanupConfig { timing: cleanup::DEFAULT_TIMING, ..test_cleanup_config() };
    let images = crate::amazon::download_images_to(&config.cache_dir, &product.image_urls).await;
    let page = open_tab(&browser, CreateTargetParams::new(new_product_url().unwrap()))
        .await
        .expect("開分頁失敗");
    let outcome = fill_page(&page, &product, &images, &config, &|_| {}).await.expect("填寫失敗");
    println!("report: {:#?}", outcome.report);
    println!(">>> 請到 Chrome 分頁按頂部「捨棄」（不要關分頁）。程式最多等 15 分鐘。");
    let cleanup = outcome.cleanup.expect("應有背景清理工作");
    let started = Instant::now();
    let cleaned = timeout(Duration::from_secs(900), cleanup)
        .await
        .expect("等待逾時：15 分鐘內沒有捨棄")
        .expect("清理工作中斷")
        .expect("清理失敗");
    let href = eval_json::<String>(&page, "JSON.stringify(location.href)").await.unwrap_or_default();
    let media: serde_json::Value = eval_json(&page, &call_js(images::MEDIA_JS, &()).unwrap())
        .await
        .unwrap_or_default();
    let shot = save_screenshot(&page, "s2b-e2e-discarded").await;
    println!("cleanup（填完後 {:.0} 秒）: {:#?}", started.elapsed().as_secs_f64(), cleaned);
    println!("tab url after discard: {}", redact_url(&href));
    println!("media after discard: {}", media);
    println!("screenshot: {}", shot.display());
    let api = admin_api::AdminApi::from_env().await.expect("Admin API 連線失敗");
    let mut states = Vec::new();
    for id in &cleaned.deleted {
        states.push(api.file_use(id).await.expect("查詢失敗"));
    }
    println!("after delete: {:?}", states);
    close_tab(&browser, &page).await;
    std::fs::remove_dir_all(&config.cache_dir).ok();
    assert_eq!(cleaned.deleted.len(), 3, "{:#?}", cleaned);
    // S2b r2 時按「捨棄」會導回商品列表；2027-01-01 起 Shopify 改成留在新增商品頁、表單清空
    // → 判為「按捨棄後表單清空（捨棄）」並當下清理，不必關分頁或回到列表
    assert!(!cleaned.deferred && cleaned.outcome.contains("表單清空"), "{:#?}", cleaned);
    assert_eq!(redact_url(&href), new_product_url().unwrap(), "捨棄後應留在新增商品頁");
    assert!(states.iter().all(|s| *s == admin_api::FileUse::Missing), "{:?}", states);
}


#[test]
fn only_closed_or_left_defers_cleanup() {
    // 使用者裁示（S2b r2 質詢 2 折衷）：關分頁或導到其他頁面先不刪，留到下次啟動；儲存、回到商品列表當下清理
    use cleanup::TabOutcome;
    assert!(TabOutcome::Closed.defers());
    assert!(TabOutcome::Left("x".to_owned()).defers());
    assert!(!TabOutcome::ProductList.defers());
    assert!(!TabOutcome::DiscardedInPlace.defers(), "留在原頁捨棄也當下清理");
    assert!(!TabOutcome::Saved("gid://shopify/Product/1".to_owned()).defers());
}

#[test]
fn payload_seo_fields_from_61_with_override() {
    let mut product = sample_product();
    product.amazon_url = "https://www.amazon.co.jp/dp/B0ABC12345".to_owned();
    let (payload, _) = build_fill_payload(&product);
    let handle = payload.handle.clone().unwrap();
    assert!(!handle.is_empty() && !handle.contains("b0abc12345"), "P3：handle 不含編號 {}", handle);
    assert!(payload.seo_title.is_some() && payload.seo_description.is_some());
    product.shopify_field_overrides.insert(1, "custom-handle".to_owned());
    product.shopify_field_overrides.insert(44, "自訂標題".to_owned());
    let (payload, _) = build_fill_payload(&product);
    assert_eq!(payload.handle.as_deref(), Some("custom-handle"));
    assert_eq!(payload.seo_title.as_deref(), Some("自訂標題"));
}

#[test]
fn payload_vendor_type_tags_from_61_with_override() {
    let mut product = sample_product();
    product.description_text = "## 商品規格\n- **ブランド**：PYKES PEAK".to_owned();
    let (payload, _) = build_fill_payload(&product);
    assert_eq!(payload.vendor.as_deref(), Some("PYKES PEAK"), "廠商=品牌");
    assert_eq!(payload.product_type, None, "類型預設留空不填");
    assert!(payload.tags.is_empty(), "無翻譯標籤不填");
    product.shopify_field_overrides.insert(4, "自訂廠商".to_owned());
    product.shopify_field_overrides.insert(6, "防災用品".to_owned());
    product.shopify_field_overrides.insert(7, "防災、露營, 防災；鈦杯".to_owned());
    let (payload, _) = build_fill_payload(&product);
    assert_eq!(payload.vendor.as_deref(), Some("自訂廠商"));
    assert_eq!(payload.product_type.as_deref(), Some("防災用品"));
    assert_eq!(payload.tags, ["防災", "露營", "鈦杯"], "拆分去重保序");
    assert_eq!(split_tags(" , 、"), Vec::<String>::new());
}

#[test]
fn stage_renamed_copies_with_handle_names() {
    use images::stage_renamed;
    let dir = std::env::temp_dir().join(format!("seo_stage_{}", crate::test_dirs::run_id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let a = dir.join("01_hash.jpg");
    let b = dir.join("img02_x.png");
    std::fs::write(&a, b"a").unwrap();
    std::fs::write(&b, b"b").unwrap();
    let out = stage_renamed(&[a.as_path(), b.as_path()], "titanium-cup", &dir.join("tmp")).unwrap();
    assert_eq!(out.paths[0].file_name().unwrap(), "titanium-cup-01.jpg");
    assert_eq!(out.paths[1].file_name().unwrap(), "titanium-cup-02.png");
    assert!(a.exists() && b.exists(), "原圖不動");
    // 不是圖片的內容：補白邊失敗就用原檔、記下來，不擋上傳（P39）
    assert_eq!(std::fs::read(&out.paths[0]).unwrap(), b"a");
    assert_eq!(out.padded, 0);
    assert_eq!(out.notes.len(), 2, "{:?}", out.notes);
    assert!(out.notes[0].starts_with("圖 1 補白邊失敗，用原圖"), "{:?}", out.notes);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "實機資料（不碰 Shopify）：P39_IMAGES 指定的資料夾裡的圖，照上傳前同一步驟補白邊，輸出到 P39_OUT"]
fn e2e_stage_real_images_from_env() {
    use images::stage_renamed;
    let src_dir = std::path::PathBuf::from(std::env::var("P39_IMAGES").expect("要設 P39_IMAGES"));
    let out_dir = std::path::PathBuf::from(std::env::var("P39_OUT").expect("要設 P39_OUT"));
    let mut files: Vec<_> = std::fs::read_dir(&src_dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let refs: Vec<&std::path::Path> = files.iter().map(|p| p.as_path()).collect();
    let out = stage_renamed(&refs, "p39-real", &out_dir).unwrap();
    for (src, dest) in files.iter().zip(&out.paths) {
        println!(
            "{} {:?} → {} {:?}",
            src.file_name().unwrap().to_string_lossy(),
            image::image_dimensions(src).unwrap(),
            dest.file_name().unwrap().to_string_lossy(),
            image::image_dimensions(dest).unwrap()
        );
    }
    println!("summary：{}", out.summary());
}

#[test]
fn stage_renamed_pads_non_square_images_and_leaves_originals() {
    use images::stage_renamed;
    let dir = std::env::temp_dir().join(format!("seo_stage_pad_{}", crate::test_dirs::run_id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let tall = dir.join("07_hash.jpg");
    let square = dir.join("01_hash.jpg");
    image::RgbImage::from_pixel(288, 500, image::Rgb([200, 0, 0])).save(&tall).unwrap();
    image::RgbImage::from_pixel(300, 300, image::Rgb([0, 200, 0])).save(&square).unwrap();
    let before = std::fs::read(&tall).unwrap();
    let out = stage_renamed(&[square.as_path(), tall.as_path()], "h", &dir.join("tmp")).unwrap();
    assert_eq!(out.padded, 1);
    assert!(out.notes.is_empty(), "{:?}", out.notes);
    assert_eq!(image::image_dimensions(&out.paths[1]).unwrap(), (500, 500), "直立圖補成正方形");
    assert_eq!(std::fs::read(&out.paths[0]).unwrap(), std::fs::read(&square).unwrap(), "正方形照搬");
    assert_eq!(std::fs::read(&tall).unwrap(), before, "原圖不動");
    assert_eq!(out.summary(), "；1 張補白邊成正方形");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_ids_follow_upload_order_by_display_name() {
    // 2026-12-17 實測：fileCreate 回應照上傳完成先後（1、3、2），不是選檔順序；要照檔名排回來
    let body = r#"{"data":{"fileCreate":{"files":[{"id":"gid://shopify/MediaImage/3","displayName":"h-03.png"}],"userErrors":[]}}}"#;
    assert_eq!(file_ids::parse_file_create(body), vec![("gid://shopify/MediaImage/3".to_owned(), Some("h-03.png".to_owned()))]);
    let found = vec![
        ("id1".to_owned(), Some("h-01.png".to_owned())),
        ("id3".to_owned(), Some("h-03.png".to_owned())),
        ("id2".to_owned(), Some("h-02.png".to_owned())),
        ("id2".to_owned(), Some("h-02.png".to_owned())),
        ("idx".to_owned(), None),
    ];
    let names = ["h-01.png", "h-02.png", "h-03.png"].map(str::to_owned);
    assert_eq!(file_ids::order_by_names(&found, &names), vec!["id1", "id2", "id3", "idx"], "對不上檔名的排最後、重複的去掉");
}

#[test]
fn modal_media_order_checks_only_visible_thumbnails() {
    use images::{check_visible_order, MediaCheck, MediaState};
    let stems: Vec<String> = (1..=9).map(|i| format!("h-{:02}", i)).collect();
    let src = |i: usize| format!("https://cdn.shopify.com/s/files/1/x/files/h-{:02}.png?v=1", i);
    let seven = MediaState { uploaded: (1..=7).map(src).collect(), previews: 0 };
    assert_eq!(check_visible_order(&stems, &seven), MediaCheck::Done, "9 張只畫得出 7 張，前 7 張對就算好");
    let swapped = MediaState { uploaded: [2, 1, 3, 4, 5, 6, 7].into_iter().map(src).collect(), previews: 0 };
    assert!(matches!(check_visible_order(&stems, &swapped), MediaCheck::Mismatch(_)));
    let few = MediaState { uploaded: (1..=3).map(src).collect(), previews: 0 };
    assert_eq!(check_visible_order(&stems, &few), MediaCheck::Pending);
    let loading = MediaState { uploaded: (1..=7).map(src).collect(), previews: 1 };
    assert_eq!(check_visible_order(&stems, &loading), MediaCheck::Pending);
}

#[test]
fn modal_js_only_clicks_upload_button_checkboxes_and_done() {
    let js = include_str!("js/new_product_media_modal.js");
    // L1 r1 問題 2：去掉 // 註解後檢查程式本體（註解裡寫著「不是商品的儲存」，不能拿來當證明）
    let code: String = js
        .lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(code.contains(r#"button[aria-label="上傳圖片、影片或 3D 模型"]"#));
    assert!(!code.contains("儲存"), "程式本體不得出現「儲存」");
    assert!(!code.contains("submit"));
    // 比對按鈕文字的地方只有「完成」一處
    let text_matches: Vec<&str> = code.match_indices(".trim() === \"").map(|(i, _)| &code[i..]).collect();
    assert_eq!(text_matches.len(), 1, "只比對一種按鈕文字");
    assert!(text_matches[0].starts_with(".trim() === \"完成\""), "唯一比對的按鈕文字是「完成」");
    assert_eq!(js.matches(".click(").count(), 4, "上傳按鈕、取消勾選、勾選、完成");
}

#[test]
fn fill_js_picks_options_only_inside_the_fields_own_picker() {
    // U1：標籤搜尋框到 multi-picker 要爬 7 層；爬不到時不可退回整頁找（會點到類別欄同名按鈕）
    assert!(FILL_JS.contains("const PICKER_CLIMB_MAX = 20;"));
    assert!(FILL_JS.contains("i < PICKER_CLIMB_MAX"));
    let pick = FILL_JS.split("const pickSearchField").nth(1).expect("pickSearchField");
    let guard = pick.find("if (!picker)").expect("找不到 picker 時要先擋下");
    let first_option = pick.find("findOption(").expect("findOption");
    assert!(guard < first_option, "先確認有 picker 才找選項");
    assert!(pick.contains("findOption(value, picker)"), "只在這欄的 picker 裡找");
    assert!(!pick.contains("findOption(value, pickerOf(box))"));
}
