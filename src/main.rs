#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod amazon;
mod cdp;
mod db;
mod desc_format;
mod image_store;
mod image_replace;
mod models;
mod retext;
mod review;
mod shopify;
mod source_site;
mod translate;
#[cfg(test)]
mod test_http;
mod ui;
mod worker_scrape;
mod worker_translate;
mod worker_threads;
mod worker_web_fill;
mod worker_xpost;
mod xpost;

use amazon::fetch_jpy_to_twd_rate;
use chromiumoxide::browser::Browser;
use db::{get_cached_rate, save_cached_rate};
use eframe::egui;
use futures::StreamExt;
use shopify::export_shopify_csv_and_open_import;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use ui::{ShopifyListerApp, WorkerCmd, WorkerMsg};

/// 匯出 CSV（備用，或「重新上架」覆寫同 Handle 商品）；回傳商品與狀態列文字
async fn export_csv(
    browser: Option<&Browser>,
    product: models::ListedProduct,
    relist: bool,
) -> Result<(models::ListedProduct, String), String> {
    let csv_path = export_shopify_csv_and_open_import(browser, &product)
        .await
        .map_err(|e| format!("{:#}", e))?;
    let raw = csv_path.to_string_lossy();
    let clean_path = raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string();
    let msg = if relist {
        format!(
            "✅ 已匯出新版 Shopify CSV：{}！匯入時勾選「覆寫目前擁有相同識別碼的產品」即可更新。",
            clean_path
        )
    } else {
        format!(
            "✅ 已匯出 Shopify CSV：{}！請在 Shopify 產品頁按右上角「匯入」上傳此檔，Shopify 會自動抓取所有圖片。",
            clean_path
        )
    };
    Ok((product, msg))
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

fn main() -> eframe::Result<()> {
    let (cmd_tx, cmd_rx) = channel::<WorkerCmd>();
    let (msg_tx, msg_rx) = channel::<WorkerMsg>();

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
                        let _ = msg_tx.send(WorkerMsg::Created(res));
                    }
                    WorkerCmd::RelistShopify { product } => {
                        let _ = msg_tx.send(WorkerMsg::Status(
                            "⏳ 正在重新匯出修改後的 Shopify 官方標準 CSV...".to_owned(),
                        ));
                        let note = image_replace::csv_note(&product.amazon_url).unwrap_or_default();
                        let res = export_csv(browser, product, true).await.map(|(p, msg)| (p, msg + &note));
                        let _ = msg_tx.send(WorkerMsg::Relisted(res));
                    }
                    WorkerCmd::FillXPost { product_key, text, images, max_image_bytes } => {
                        worker_xpost::fill(browser, product_key, text, images, max_image_bytes, &msg_tx).await;
                    }
                    WorkerCmd::FillThreadsPost { product_key, chunks, images, max_image_bytes } => {
                        worker_threads::fill(browser, product_key, chunks, images, max_image_bytes, &msg_tx).await;
                    }
                }
            }
        });
    });

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_maximized(true),
        ..Default::default()
    };

    eframe::run_native(
        concat!("Shopify 單品上架助手 v", env!("CARGO_PKG_VERSION")),
        options,
        Box::new(|cc| Ok(Box::new(ShopifyListerApp::new(cc, cmd_tx, msg_rx)))),
    )
}
