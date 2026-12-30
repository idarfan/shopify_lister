//! 介面與背景工作之間的橋接：指令（WorkerCmd）、回報（WorkerMsg）與工作執行緒。
//! v0.9.0 換 Tauri 時從 `src/ui.rs`／`src/main.rs` 原樣搬出，行為不變：
//! 介面送指令進來，工作執行緒（tokio）處理，結果以 WorkerMsg 回報，介面再顯示。
//! 鐵律不變：Shopify 只填不存、X／Threads 只填不發佈、只操作自己開的分頁。

use crate::amazon::fetch_jpy_to_twd_rate;
use crate::db::{get_cached_rate, save_cached_rate};
use crate::image_replace;
use crate::models::{ListedProduct, ScrapedProduct};
use crate::shopify::export_shopify_csv_and_open_import;
use crate::{worker_scrape, worker_threads, worker_translate, worker_web_fill, worker_xpost};
use chromiumoxide::browser::Browser;
use futures::StreamExt;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;

pub enum WorkerCmd {
    FetchRate { force_refresh: bool },
    Scrape { url: String, force_refresh: bool },
    /// 抓取暫停後「⏳ 再等一下」：同一分頁繼續等，不重新請求（規格裁示 22）
    ScrapeResume,
    /// 抓取暫停後「放棄」：關掉保留的分頁
    ScrapeAbandon,
    /// 重翻商品文字：忽略翻譯快取（translation-spec P4）
    Retranslate { url: String },
    /// 翻譯圖片文字：編輯器目前的圖片清單（translation-spec P5，按鈕觸發）
    /// `force`：全部已翻過時，使用者確認後整批重翻（P6 實測後使用者裁示）
    /// `only`：「🔁 重翻這張」只翻這個網址的圖（裁示 55）
    TranslateImages { url: String, image_urls: Vec<String>, force: bool, only: Option<String> },
    /// 建立：開 Shopify 新增商品頁填寫（S3，只填不存）
    CreateShopify { product: ListedProduct },
    /// 建立（備用）：匯出 CSV
    ExportCsv { product: ListedProduct },
    RelistShopify { product: ListedProduct },
    /// 開自己的 X 分頁逐字填入團購文並附圖，填完就停、絕不發佈（x-post-spec P3）
    FillXPost { product_key: String, text: String, images: Vec<String>, max_image_bytes: u64 },
    /// 開自己的 Threads 分頁逐則填入串文、第一則附圖，填完就停、絕不發佈（threads-post-spec 第二階段）
    FillThreadsPost { product_key: String, chunks: Vec<String>, images: Vec<String>, max_image_bytes: u64 },
    /// 訪客分析分頁：在 9222 Chrome 開新分頁看報表（SEO-5；只開分頁，不讀內容）
    OpenAnalyticsLink { url: String },
    /// 預覽按「✍️ 產生開場白」「🔄 重寫開場白」（x-post-spec 裁示 72）
    GenerateOpener { product_key: String },
}

pub enum WorkerMsg {
    Connected(bool, String),
    RateFetched(Result<(f64, bool), String>),
    Status(String),
    /// P7l：「建立」填好後使用者按了「捨棄」：主程式刪掉這次寫的本機已上架紀錄（沒有商品 ID 的才刪）
    FillDiscarded { listed_id: String, status: String },
    Scraped {
        /// (商品, 快取時間（命中快取時）, 提示（只抓到主圖、重量未知等）)
        res: Result<(ScrapedProduct, Option<String>, Vec<String>), String>,
        cache_count: usize,
    },
    /// 抓取暫停（沒進度滿 90 秒或遇到驗證碼），分頁保留中；內容是給使用者的說明
    ScrapePaused(String),
    /// 使用者按「放棄」，保留的分頁已關閉（不是錯誤）
    ScrapeAbandoned,
    Created(Result<(ListedProduct, String), String>),
    /// 新匯出 CSV 結束（存檔同「建立」；T4：失敗時狀態列開頭寫「匯出 CSV 失敗」）
    CsvExported(Result<(ListedProduct, String), String>),
    Relisted(Result<(ListedProduct, String), String>),
    /// 上傳圖片待清理筆數（S3；讀不到清單時為錯誤訊息）
    PendingCleanup(Result<usize, String>),
    /// 網頁填寫進度（狀態列 uv 式進度條）
    FillProgress(crate::shopify::FillProgress),
    /// 商品文字翻譯結束（狀態列文字；P4）
    Translated(Result<String, String>),
    /// 填入 X 發文結束（狀態列文字；x-post-spec P3）
    XFilled { product_key: String, res: Result<String, String> },
    /// 填入 Threads 串文結束（狀態列文字；threads-post-spec 第二階段）
    ThreadsFilled { product_key: String, res: Result<String, String> },
    /// 按鈕產生開場白結束（裁示 72）
    OpenerGenerated { product_key: String, res: Result<crate::translate::opener::OpenerOutcome, String> },
}

/// T8：覆寫 CSV 匯出成功的說明
pub(crate) const MSG_OVERWRITE_CSV_DONE: &str = "匯入時勾選「覆寫網址代碼相同的商品」。這份 CSV 不含圖片欄位，\
商店裡的圖片、檔名、替代文字不會動；只帶標題、描述、廠商、類別、標籤、售價、SEO 與狀態，銷售管道、庫存、重量、運送等其他設定都維持商店原本的值；空白的欄位也不帶。匯入後是草稿，確認無誤再按「重新上架」改回上架中。";

/// T8：覆寫既有商品的 CSV（不帶圖片欄與空白欄）。先不連線檢查，再到商店核對網址代碼
async fn export_overwrite_csv(browser: Option<&Browser>, product: ListedProduct) -> Result<(ListedProduct, String), String> {
    crate::shopify::presend_overwrite_csv(&product)?;
    let (handle, store_note) = crate::shopify::check_relist_target(&product).await?;
    let (csv_path, vendor_note) = export_shopify_csv_and_open_import(browser, &product, Some(&handle))
        .await
        .map_err(|e| format!("{:#}", e))?;
    let raw = csv_path.to_string_lossy();
    let clean_path = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let note = vendor_note.map(|n| format!("　⚠️ {}", n)).unwrap_or_default();
    Ok((product, format!("✅ 已匯出覆寫 CSV：{}{}！{}{}", clean_path, store_note, MSG_OVERWRITE_CSV_DONE, note)))
}

/// 匯出 CSV（備用）；回傳商品與狀態列文字。`relist` 為覆寫既有商品的 CSV（T8）
async fn export_csv(
    browser: Option<&Browser>,
    product: ListedProduct,
    relist: bool,
) -> Result<(ListedProduct, String), String> {
    if relist {
        return export_overwrite_csv(browser, product).await;
    }
    // P4：不連線的送出前檢查先跑，擋下時對 Shopify 0 次呼叫；匯出時會再用最後的值查一次
    crate::shopify::presend_csv(&product)?;
    // P3：新匯出的 CSV 與「建立」同一套檢查（建立過就擋、撞名 -2）
    let checked = crate::shopify::guard_new_csv(&product).await?;
    let (product, guard_note) = (checked.product, checked.note);
    let (csv_path, vendor_note) = export_shopify_csv_and_open_import(browser, &product, None)
        .await
        .map_err(|e| format!("{:#}", e))?;
    let raw = csv_path.to_string_lossy();
    let clean_path = raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string();
    let note = vendor_note.map(|n| format!("　⚠️ {}", n)).unwrap_or_default()
        + &guard_note.map(|n| format!("　ℹ️ {}", n)).unwrap_or_default();
    let msg = format!(
        "✅ 已匯出 Shopify CSV：{}！請在 Shopify 產品頁按右上角「匯入」上傳此檔，Shopify 會自動抓取所有圖片。匯入後是草稿，確認無誤再到後台改成上架中。",
        clean_path
    );
    Ok((product, msg + &note))
}

async fn connect_browser(msg_tx: &Sender<WorkerMsg>) -> Option<Arc<Browser>> {
    match Browser::connect("http://127.0.0.1:9222").await {
        Ok((browser, mut handler)) => {
            tokio::spawn(async move { while let Some(_event) = handler.next().await {} });
            let _ = msg_tx.send(WorkerMsg::Connected(
                true,
                "🟢 已連接 127.0.0.1:9222 Chrome（本機快取已啟用，已抓商品 0 秒載入）".to_owned(),
            ));
            Some(Arc::new(browser))
        }
        Err(e) => {
            let _ = msg_tx.send(WorkerMsg::Connected(
                false,
                format!("🔴 未連接 9222 Chrome（仍可直接秒讀已快取商品）：{}", e),
            ));
            None
        }
    }
}

async fn fetch_rate(force_refresh: bool) -> Result<(f64, bool), String> {
    if !force_refresh {
        if let Some((cached_rate, _)) = get_cached_rate() {
            return Ok((cached_rate, true));
        }
    }
    fetch_jpy_to_twd_rate()
        .await
        .map(|r| {
            save_cached_rate(r);
            (r, false)
        })
        .map_err(|e| format!("{:#}", e))
}

/// 啟動背景工作執行緒：先抓匯率、連 9222 Chrome、做啟動清理，然後逐一處理指令。
/// 介面端持有 cmd_tx 送指令、msg_rx 收回報（Tauri 端再轉成 event）。
pub fn spawn_worker(cmd_rx: Receiver<WorkerCmd>, msg_tx: Sender<WorkerMsg>) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async move {
            let _ = msg_tx.send(WorkerMsg::RateFetched(fetch_rate(false).await));

            let browser_opt = connect_browser(&msg_tx).await;
            // S3：啟動補清上次留下的上傳圖片，並持續顯示待清理筆數
            worker_web_fill::spawn_pending_watch(msg_tx.clone());
            // 裁示 44：含日文直書的舊換字圖重畫一次
            worker_translate::spawn_vertical_redraw(msg_tx.clone());
            if let Some(browser) = &browser_opt {
                worker_web_fill::spawn_startup_cleanup(browser.clone(), msg_tx.clone());
            }

            // 抓取暫停中保留的分頁（規格裁示 22）
            let mut paused: Option<worker_scrape::Paused> = None;
            while let Ok(cmd) = cmd_rx.recv() {
                let browser = browser_opt.as_deref();
                match cmd {
                    WorkerCmd::FetchRate { force_refresh } => {
                        let _ = msg_tx.send(WorkerMsg::RateFetched(fetch_rate(force_refresh).await));
                    }
                    WorkerCmd::Scrape { url, force_refresh } => {
                        worker_scrape::scrape(browser, url, force_refresh, &mut paused, &msg_tx).await;
                    }
                    WorkerCmd::ScrapeResume => worker_scrape::resume(&mut paused, &msg_tx).await,
                    WorkerCmd::ScrapeAbandon => worker_scrape::abandon(&mut paused, &msg_tx).await,
                    WorkerCmd::Retranslate { url } => worker_translate::retranslate(url, &msg_tx),
                    WorkerCmd::GenerateOpener { product_key } => worker_translate::generate_opener_now(product_key, &msg_tx),
                    WorkerCmd::TranslateImages { url, image_urls, force, only } => {
                        worker_translate::translate_product_images(url, image_urls, force, only, &msg_tx)
                    }
                    WorkerCmd::CreateShopify { product } => {
                        let res = worker_web_fill::create_by_web_fill(browser, product, &msg_tx).await;
                        let _ = msg_tx.send(WorkerMsg::Created(res));
                    }
                    WorkerCmd::ExportCsv { product } => {
                        let _ = msg_tx.send(WorkerMsg::Status(
                            "⏳ 正在生成 Shopify 官方標準 CSV（含全部高畫質圖片網址）...".to_owned(),
                        ));
                        let note = image_replace::csv_note(&product.amazon_url).unwrap_or_default();
                        let res = export_csv(browser, product, false).await.map(|(p, msg)| (p, msg + &note));
                        let _ = msg_tx.send(WorkerMsg::CsvExported(res));
                    }
                    WorkerCmd::RelistShopify { product } => {
                        let _ = msg_tx.send(WorkerMsg::Status(
                            "⏳ 正在核對商店裡的網址代碼，再匯出覆寫 CSV（不含圖片欄位）...".to_owned(),
                        ));
                        let res = export_csv(browser, product, true).await;
                        let _ = msg_tx.send(WorkerMsg::Relisted(res));
                    }
                    WorkerCmd::FillXPost { product_key, text, images, max_image_bytes } => {
                        worker_xpost::fill(browser, product_key, text, images, max_image_bytes, &msg_tx).await;
                    }
                    WorkerCmd::FillThreadsPost { product_key, chunks, images, max_image_bytes } => {
                        worker_threads::fill(browser, product_key, chunks, images, max_image_bytes, &msg_tx).await;
                    }
                    WorkerCmd::OpenAnalyticsLink { url } => {
                        let text = match browser {
                            Some(browser) => {
                                use chromiumoxide::cdp::browser_protocol::target::CreateTargetParams;
                                match tokio::time::timeout(
                                    std::time::Duration::from_secs(15),
                                    browser.new_page(CreateTargetParams::new(url)),
                                )
                                .await
                                {
                                    Ok(Ok(_page)) => {
                                        "📊 已在 Chrome 開新分頁看報表（用已登入的帳號）".to_owned()
                                    }
                                    Ok(Err(e)) => format!("⚠ 開報表分頁失敗：{}", e),
                                    Err(_) => "⚠ 開報表分頁逾時（請確認 9222 Chrome 正常運作）".to_owned(),
                                }
                            }
                            None => "⚠ 未連接 9222 Chrome，無法開報表分頁：請先以 --remote-debugging-port=9222 啟動 Chrome 再重開程式".to_owned(),
                        };
                        let _ = msg_tx.send(WorkerMsg::Status(text));
                    }
                }
            }
        });
    });
}

#[cfg(test)]
#[path = "bridge_presend_tests.rs"]
mod presend_tests;
