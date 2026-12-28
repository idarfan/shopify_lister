use crate::models::{normalize_amazon_url, ProductIds, ScrapedProduct};
use anyhow::{anyhow, Context, Result};
use chromiumoxide::browser::Browser;
use chromiumoxide::Page;
use chromiumoxide::cdp::browser_protocol::target::CreateTargetParams;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::fs;
use tokio::time::{sleep, timeout};

mod parse;
pub mod wait;
pub(crate) use parse::cached_product_notes;
use wait::{parse_probe, PauseReason, Verdict, WaitState, NOT_FOUND_MESSAGE, PROBE_JS, STATUS_EVERY};

/// 商品頁原始資料擷取（只讀 DOM）
const EXTRACT_JS: &str = include_str!("amazon/extract.js");
/// 爬蟲版本：抓法改了就加 1，版本不同的舊快取視為沒有快取（SPEC-amazon-scraper 規格 4）
pub const SCRAPER_VERSION: i64 = 3;

/// 開新分頁的時限（只是建立空白分頁，不是等頁面載入）
const NEW_TAB_TIMEOUT: Duration = Duration::from_secs(30);
/// 叫空白分頁前往商品頁的時限（只等指令送出，不等載入；S4）
const NAV_START_TIMEOUT: Duration = Duration::from_secs(10);
/// 輪詢頁面的間隔與單次讀取時限
const POLL: Duration = Duration::from_millis(400);
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
/// 出現標題後再等一下讓圖片列表載完；展開規格表後等待
const SETTLE: Duration = Duration::from_millis(1200);
const EXPAND_WAIT: Duration = Duration::from_millis(1000);

/// 取得即時 JPY -> TWD 匯率（失敗時備援使用另一個免費匯率 API）
pub async fn fetch_jpy_to_twd_rate() -> Result<f64> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()?;

    if let Ok(resp) = client
        .get("https://open.er-api.com/v6/latest/JPY")
        .send()
        .await
    {
        if let Ok(json) = resp.json::<serde_json::Value>().await {
            if let Some(rate) = json["rates"]["TWD"].as_f64() {
                if rate > 0.05 && rate < 1.0 {
                    return Ok(rate);
                }
            }
        }
    }

    if let Ok(resp) = client
        .get("https://api.exchangerate-api.com/v4/latest/JPY")
        .send()
        .await
    {
        if let Ok(json) = resp.json::<serde_json::Value>().await {
            if let Some(rate) = json["rates"]["TWD"].as_f64() {
                if rate > 0.05 && rate < 1.0 {
                    return Ok(rate);
                }
            }
        }
    }

    Err(anyhow!("無法取得線上即時匯率，請手動輸入匯率"))
}

/// 抓取結果：做完，或暫停（分頁保留給使用者看，之後「再等一下」接著等同一個分頁）
pub enum ScrapeOutcome {
    Done(ScrapedProduct, Vec<String>, ProductIds),
    Paused { page: Page, reason: PauseReason },
}

/// 開新分頁讀商品頁（規格裁示 22：不先另外向 Amazon 要 favicon 測速；時限依載入進度彈性等待）
pub async fn scrape_amazon<F>(browser: &Browser, url: &str, mut on_status: F) -> Result<ScrapeOutcome>
where
    F: FnMut(String),
{
    let target_url = normalize_amazon_url(url);
    on_status("⏳ 正在開啟 Amazon 商品頁...".to_owned());
    // S4：`new_page(商品網址)` 要等第一次載入完成才回傳，重的商品頁會超過時限、分頁還留在 Chrome。
    // 改成先開空白分頁，再叫它前往商品頁（不等載完），載入交給 continue_scrape 依進度彈性等待（裁示 22）。
    let page = timeout(NEW_TAB_TIMEOUT, browser.new_page(CreateTargetParams::new(BLANK_TAB)))
        .await
        .context("建立 Chrome 分頁逾時（請確認 9222 埠 Chrome 正常運作）")?
        .context("建立 Chrome 分頁失敗")?;
    if let Err(e) = start_navigation(&page, &target_url).await {
        let _ = page.close().await;
        return Err(e);
    }
    continue_scrape(page, on_status).await
}

const BLANK_TAB: &str = "about:blank";

/// 讓分頁自己前往網址：`setTimeout` 讓這段腳本先回傳，不等導覽，也不會因頁面換掉而讀不到結果
fn navigation_js(url: &str) -> Result<String> {
    Ok(format!("setTimeout(() => {{ location.href = {}; }}, 0); true", serde_json::to_string(url)?))
}

async fn start_navigation(page: &Page, url: &str) -> Result<()> {
    timeout(NAV_START_TIMEOUT, page.evaluate(navigation_js(url)?))
        .await
        .context("叫分頁前往 Amazon 商品頁逾時（請確認 9222 埠 Chrome 正常運作）")?
        .context("叫分頁前往 Amazon 商品頁失敗")?;
    Ok(())
}

/// 在同一個分頁繼續等（「⏳ 再等一下」也走這裡，不重新請求 Amazon）
pub async fn continue_scrape<F>(page: Page, mut on_status: F) -> Result<ScrapeOutcome>
where
    F: FnMut(String),
{
    match wait_for_product(&page, &mut on_status).await {
        WaitEnd::Ready => {}
        WaitEnd::Pause(reason) => return Ok(ScrapeOutcome::Paused { page, reason }),
        // 找不到商品：關掉自開分頁、立刻回報錯誤，不再等（裁示 33）
        WaitEnd::NotFound => {
            let _ = page.close().await;
            return Err(anyhow!(NOT_FOUND_MESSAGE));
        }
    }
    on_status("⏳ 商品頁已載入，正在讀取商品資料...".to_owned());
    let (product, notes, ids) = extract_product(page).await?;
    Ok(ScrapeOutcome::Done(product, notes, ids))
}

/// 放棄：關掉保留的分頁
pub async fn abandon_scrape(page: Page) {
    let _ = page.close().await;
}

/// 等待的結果
enum WaitEnd {
    Ready,
    Pause(PauseReason),
    NotFound,
}

/// 輪詢頁面直到出現商品標題；沒進度滿 90 秒或遇到驗證碼就暫停；看到「找不到頁面」就結束
async fn wait_for_product<F: FnMut(String)>(page: &Page, on_status: &mut F) -> WaitEnd {
    let mut state = WaitState::new(Instant::now());
    let mut last_status: Option<Instant> = None;
    loop {
        sleep(POLL).await;
        let probe = match timeout(PROBE_TIMEOUT, page.evaluate(PROBE_JS)).await {
            Ok(Ok(res)) => res.into_value::<String>().ok().and_then(|raw| parse_probe(&raw)),
            _ => None,
        };
        let now = Instant::now();
        match state.judge(probe, now) {
            Verdict::Ready => {
                sleep(SETTLE).await;
                return WaitEnd::Ready;
            }
            Verdict::NotFound => return WaitEnd::NotFound,
            Verdict::Pause(reason) => return WaitEnd::Pause(reason),
            Verdict::Keep => {
                if last_status.is_none_or(|t| now.duration_since(t) >= STATUS_EVERY) {
                    on_status(state.status(now));
                    last_status = Some(now);
                }
            }
        }
    }
}

/// 展開規格表、擷取資料（只讀 DOM）；不論成功或中途出錯都關掉自開分頁（P8 r1 質詢 3，使用者裁示 36）
async fn extract_product(page: Page) -> Result<(ScrapedProduct, Vec<String>, ProductIds)> {
    let result = extract_from_page(&page).await;
    let _ = page.close().await;
    result
}

async fn extract_from_page(page: &Page) -> Result<(ScrapedProduct, Vec<String>, ProductIds)> {
    // 3. 若有「表示を増やす / すべて見る」展開按鈕，嘗試展開完整規格表，並模擬滑鼠移過左側縮圖列
    let pre_expand_js = r#"
    (() => {
        const expanders = Array.from(document.querySelectorAll('#poExpander a, .po-expander a, a[aria-expanded="false"]'));
        expanders.forEach(a => {
            const txt = (a.innerText || '').trim();
            if (txt.includes('表示を増やす') || txt.includes('すべて見る') || txt.includes('See more')) {
                try { a.click(); } catch (_) {}
            }
        });
        const thumbs = document.querySelectorAll('#altImages li.imageThumbnail, #altImages .a-button-thumbnail, #altImages img');
        thumbs.forEach(el => {
            try {
                el.dispatchEvent(new MouseEvent('mouseover', { bubbles: true }));
                el.dispatchEvent(new MouseEvent('mouseenter', { bubbles: true }));
            } catch (_) {}
        });
        return thumbs.length;
    })()
    "#;
    let _ = timeout(Duration::from_secs(3), page.evaluate(pre_expand_js)).await;
    sleep(EXPAND_WAIT).await;

    // 4. 擷取原始資料（extract.js 只讀 DOM），在 Rust 端挑圖、組說明、解析重量（SPEC-amazon-scraper）
    let eval_res = timeout(Duration::from_secs(6), page.evaluate(EXTRACT_JS))
        .await
        .context("讀取商品資料逾時")?
        .context("執行頁面解析腳本失敗")?;

    let json_str: String = eval_res.into_value().context("無法取得頁面回傳資料")?;
    let raw: parse::RawPage = serde_json::from_str(&json_str).context("頁面回傳資料格式錯誤")?;
    let parse::Parsed { product, notes, ids } = parse::parse_page(raw);

    if product.title.is_empty() {
        return Err(anyhow!("抓不到商品標題，請確認該連結是否已下架或遇到驗證碼"));
    }

    Ok((product, notes, ids))
}

fn hash_url(url: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    hasher.finish()
}

/// 商品圖片快取目錄（相對於程式工作目錄）
pub const IMAGE_CACHE_DIR: &str = "image_cache";
const IMAGE_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15);

/// 一張商品圖片的快取結果；`index` 從 1 起，與商品圖片順序一致
#[derive(Debug)]
pub struct CachedImage {
    pub index: usize,
    pub url: String,
    pub result: std::result::Result<PathBuf, String>,
}

/// 下載商品圖片到 `image_cache/`（已快取的不重複下載）；每張圖各自回報成功或失敗，不略過
pub async fn download_images_cached(urls: &[String]) -> Result<Vec<CachedImage>> {
    download_images_to(Path::new(IMAGE_CACHE_DIR), urls).await
}

pub async fn download_images_to(cache_dir: &Path, urls: &[String]) -> Result<Vec<CachedImage>> {
    fs::create_dir_all(cache_dir)
        .await
        .with_context(|| format!("建立圖片快取目錄失敗：{}", cache_dir.display()))?;
    let client = reqwest::Client::builder()
        .timeout(IMAGE_DOWNLOAD_TIMEOUT)
        .build()?;

    let mut images = Vec::with_capacity(urls.len());
    for (idx, url) in urls.iter().enumerate() {
        let path = cache_dir.join(cached_image_name(idx + 1, url));
        let result = fetch_image(&client, url, &path)
            .await
            .map(|()| path)
            .map_err(|e| format!("{:#}", e));
        images.push(CachedImage {
            index: idx + 1,
            url: url.clone(),
            result,
        });
    }
    Ok(images)
}

/// 快取檔名：`{序號:02}_{網址雜湊:016x}.{png|jpg}`（序號從 1 起）
fn cached_image_name(index: usize, url: &str) -> String {
    let ext = if url.ends_with(".png") { "png" } else { "jpg" };
    format!("{:02}_{:016x}.{}", index, hash_url(url), ext)
}

async fn fetch_image(client: &reqwest::Client, url: &str, path: &Path) -> Result<()> {
    if fs::metadata(path).await.is_ok_and(|m| m.len() > 0) {
        return Ok(());
    }
    let resp = client.get(url).send().await.context("下載失敗")?;
    let status = resp.status();
    if !status.is_success() {
        return Err(anyhow!("下載失敗：HTTP {}", status));
    }
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    if !content_type.starts_with("image/") {
        return Err(anyhow!("回應不是圖片（Content-Type：{}）", content_type));
    }
    let bytes = resp.bytes().await.context("讀取圖片內容失敗")?;
    if bytes.is_empty() {
        return Err(anyhow!("圖片內容為空"));
    }
    // 先寫暫存檔再改名：中斷時不會留下不完整的檔案被當成快取
    let tmp = path.with_extension("part");
    fs::write(&tmp, &bytes)
        .await
        .with_context(|| format!("寫入圖片失敗：{}", tmp.display()))?;
    fs::rename(&tmp, path)
        .await
        .with_context(|| format!("圖片改名失敗：{}", path.display()))?;
    Ok(())
}

#[cfg(test)]
#[path = "amazon_image_tests.rs"]
mod image_tests;

#[cfg(test)]
#[path = "amazon/scrape_e2e_tests.rs"]
mod scrape_e2e_tests;

#[cfg(test)]
mod nav_tests {
    use super::*;

    /// S4：網址用 JSON 字串帶入（引號、反斜線不會弄壞腳本），導覽放進 setTimeout，腳本本身馬上回傳 true
    #[test]
    fn navigation_js_quotes_url_and_returns_before_navigating() {
        let js = navigation_js("https://www.amazon.co.jp/dp/B0BGN77RT8").unwrap();
        assert_eq!(js, r#"setTimeout(() => { location.href = "https://www.amazon.co.jp/dp/B0BGN77RT8"; }, 0); true"#);
        let odd = navigation_js(r#"https://x/"a\b"#).unwrap();
        assert!(odd.contains(r#""https://x/\"a\\b""#), "{}", odd);
        assert_eq!(BLANK_TAB, "about:blank");
    }
}
