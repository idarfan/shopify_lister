//! web-fill S2b：上傳圖片時，從自開分頁的 Network 事件讀 Shopify `fileCreate` 回應，取得這次上傳的檔案 ID。
//! 依 ID（不靠檔名）清理未使用的檔案（規格裁示 7）。只監看程式自己開的分頁。
//! 實驗（S2b-research/capture-*.json）：新增商品頁 POST `admin.shopify.com/api/operations/…`（operationName
//! `FileCreateMutation`），回應 `data.fileCreate.files[].id` 為 `gid://shopify/MediaImage/…`。

use anyhow::{Context, Result};
use chromiumoxide::cdp::browser_protocol::network::{
    EnableParams, EventLoadingFinished, EventRequestWillBeSent, GetResponseBodyParams,
    RequestId,
};
use chromiumoxide::page::Page;
use futures::StreamExt;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio::time::{sleep, Instant};

const ADMIN_OPERATIONS_PREFIX: &str = "https://admin.shopify.com/api/operations/";
const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// 從 GraphQL 回應取出 `data.fileCreate.files[].id`；不是 fileCreate 回應時回傳空
pub(super) fn parse_file_create_ids(body: &str) -> Vec<String> {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.pointer("/data/fileCreate/files").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|f| f["id"].as_str().map(str::to_owned))
        .collect()
}

fn is_admin_operation(method: &str, url: &str) -> bool {
    method == "POST" && url.starts_with(ADMIN_OPERATIONS_PREFIX)
}

/// 監看自開分頁的 Shopify 後台 GraphQL 回應，收集 fileCreate 回傳的檔案 ID
pub(super) struct FileIdCapture {
    ids: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

impl FileIdCapture {
    /// 在設定上傳檔案之前呼叫
    pub(super) async fn start(page: &Page) -> Result<Self> {
        let mut sent = page
            .event_listener::<EventRequestWillBeSent>()
            .await
            .context("監看網路請求失敗")?;
        let mut finished = page
            .event_listener::<EventLoadingFinished>()
            .await
            .context("監看網路回應失敗")?;
        page.execute(EnableParams::default())
            .await
            .context("啟用 Network 監看失敗")?;
        let ids = Arc::new(Mutex::new(Vec::new()));
        let (out, reader) = (ids.clone(), page.clone());
        let task = tokio::spawn(async move {
            let mut watched: HashSet<RequestId> = HashSet::new();
            loop {
                tokio::select! {
                    Some(ev) = sent.next() => {
                        if is_admin_operation(&ev.request.method, &ev.request.url) {
                            watched.insert(ev.request_id.clone());
                        }
                    }
                    Some(ev) = finished.next() => {
                        if !watched.remove(&ev.request_id) {
                            continue;
                        }
                        let Ok(body) = reader.execute(GetResponseBodyParams::new(ev.request_id.clone())).await else {
                            continue;
                        };
                        if body.base64_encoded {
                            continue;
                        }
                        let found = parse_file_create_ids(&body.body);
                        if let Ok(mut all) = out.lock() {
                            all.extend(found);
                        }
                    }
                    else => break,
                }
            }
        });
        Ok(Self { ids, task })
    }

    /// 目前收到的 ID 數（不重複）：Shopify 每完成一張上傳就回一次 fileCreate，用來算上傳進度
    pub(super) fn count(&self) -> usize {
        self.ids
            .lock()
            .map(|v| v.iter().collect::<HashSet<_>>().len())
            .unwrap_or(0)
    }

    /// 等到收齊 `expected` 個 ID 或逾時，停止監看並回傳已收集的 ID（可能少於預期，由呼叫端回報）
    pub(super) async fn finish(self, expected: usize, wait: Duration) -> Vec<String> {
        let started = Instant::now();
        let count = |ids: &Arc<Mutex<Vec<String>>>| ids.lock().map(|v| v.len()).unwrap_or(0);
        while count(&self.ids) < expected && started.elapsed() < wait {
            sleep(POLL_INTERVAL).await;
        }
        // 不呼叫 Network.disable：chromiumoxide 接管分頁時自己就啟用 Network（handler/network.rs init_commands），
        // 關掉會影響它追蹤這個分頁的請求（S2b r1 質詢 2）
        self.task.abort();
        let mut ids = self.ids.lock().map(|v| v.clone()).unwrap_or_default();
        let mut seen = HashSet::new();
        ids.retain(|id| seen.insert(id.clone()));
        ids
    }
}
