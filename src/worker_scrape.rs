//! 抓取商品的 worker 端（從 main.rs 拆出；規格裁示 22）：
//! 抓取暫停時保留分頁，等使用者按「⏳ 再等一下」（同一分頁繼續等）或「放棄」（關掉分頁）。

use crate::amazon::{self, abandon_scrape, continue_scrape, scrape_amazon, ScrapeOutcome};
use crate::db::{get_cached_scrape, get_scrape_cache_count, save_scrape_cache};
use crate::bridge::WorkerMsg;
use crate::worker_translate;
use chromiumoxide::browser::Browser;
use chromiumoxide::Page;
use std::sync::mpsc::Sender;

/// 暫停中的抓取：網址與保留的分頁
pub struct Paused {
    url: String,
    page: Page,
}

/// 抓取（先查本機快取）；之前有暫停中的分頁就先關掉
pub async fn scrape(
    browser: Option<&Browser>,
    url: String,
    force_refresh: bool,
    paused: &mut Option<Paused>,
    msg_tx: &Sender<WorkerMsg>,
) {
    if let Some(old) = paused.take() {
        abandon_scrape(old.page).await;
    }
    if !force_refresh {
        if let Ok(Some((cached_product, cached_at))) = get_cached_scrape(&url) {
            let notes = amazon::cached_product_notes(&cached_product);
            let product = cached_product.clone();
            let _ = msg_tx.send(WorkerMsg::Scraped {
                res: Ok((cached_product, Some(cached_at), notes)),
                cache_count: get_scrape_cache_count(),
            });
            // 先送抓取結果再開始翻譯，翻譯的狀態訊息才不會被抓取訊息蓋掉（P4）
            worker_translate::after_scrape(&url, &product, None, msg_tx);
            return;
        }
    }
    let status_tx = msg_tx.clone();
    let outcome = match browser {
        Some(browser) => scrape_amazon(browser, &url, move |st| {
            let _ = status_tx.send(WorkerMsg::Status(st));
        })
        .await
        .map_err(|e| format!("{e:#}")),
        None => Err("未連接 9222 Chrome，且此網址尚未建立本機快取".to_owned()),
    };
    finish(url, outcome, paused, msg_tx);
}

/// 「⏳ 再等一下」：在保留的分頁繼續等，不重新請求 Amazon
pub async fn resume(paused: &mut Option<Paused>, msg_tx: &Sender<WorkerMsg>) {
    let Some(Paused { url, page }) = paused.take() else {
        let _ = msg_tx.send(WorkerMsg::Scraped { res: Err("沒有暫停中的抓取".to_owned()), cache_count: get_scrape_cache_count() });
        return;
    };
    let status_tx = msg_tx.clone();
    let outcome = continue_scrape(page, move |st| {
        let _ = status_tx.send(WorkerMsg::Status(st));
    })
    .await
    .map_err(|e| format!("{e:#}"));
    finish(url, outcome, paused, msg_tx);
}

/// 「放棄」：關掉保留的分頁
pub async fn abandon(paused: &mut Option<Paused>, msg_tx: &Sender<WorkerMsg>) {
    if let Some(old) = paused.take() {
        abandon_scrape(old.page).await;
    }
    let _ = msg_tx.send(WorkerMsg::ScrapeAbandoned);
}

fn finish(url: String, outcome: Result<ScrapeOutcome, String>, paused: &mut Option<Paused>, msg_tx: &Sender<WorkerMsg>) {
    let res = match outcome {
        Ok(ScrapeOutcome::Paused { page, reason }) => {
            *paused = Some(Paused { url, page });
            let _ = msg_tx.send(WorkerMsg::ScrapePaused(reason.message()));
            return;
        }
        Ok(ScrapeOutcome::Done(p, notes, ids)) => Ok((p, notes, ids)),
        Err(e) => Err(e),
    };
    let translate = res.as_ref().ok().map(|(p, _, ids)| (p.clone(), ids.clone()));
    let res = res.map(|(p, notes, _)| {
        let _ = save_scrape_cache(&url, &p);
        (p, None, notes)
    });
    let _ = msg_tx.send(WorkerMsg::Scraped { res, cache_count: get_scrape_cache_count() });
    if let Some((product, ids)) = translate {
        worker_translate::after_scrape(&url, &product, Some(ids), msg_tx);
    }
}
