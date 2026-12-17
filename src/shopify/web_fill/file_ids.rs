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

/// 一個上傳檔案：檔案 ID 與 Shopify 回報的檔名（`displayName`，可能沒有）
pub(super) type CreatedFile = (String, Option<String>);

/// 從 GraphQL 回應取出 `data.fileCreate.files[]` 的 id 與 displayName；不是 fileCreate 回應時回傳空
pub(super) fn parse_file_create(body: &str) -> Vec<CreatedFile> {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.pointer("/data/fileCreate/files").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|f| {
            let id = f["id"].as_str()?.to_owned();
            Some((id, f["displayName"].as_str().map(str::to_owned)))
        })
        .collect()
}

#[cfg(test)]
pub(super) fn parse_file_create_ids(body: &str) -> Vec<String> {
    parse_file_create(body).into_iter().map(|(id, _)| id).collect()
}

/// 依上傳檔名的順序排檔案 ID（2026-12-17 實測：fileCreate 照上傳完成先後回來，不是選檔順序）。
/// 對不上檔名的 ID 照收到的順序排在最後；重複的去掉
pub(super) fn order_by_names(found: &[CreatedFile], names: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        if let Some((id, _)) = found.iter().find(|(id, n)| n.as_deref() == Some(name.as_str()) && !out.contains(id)) {
            out.push(id.clone());
        }
    }
    for (id, _) in found {
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

fn is_admin_operation(method: &str, url: &str) -> bool {
    method == "POST" && url.starts_with(ADMIN_OPERATIONS_PREFIX)
}

/// 監看自開分頁的 Shopify 後台 GraphQL 回應，收集 fileCreate 回傳的檔案 ID
pub(super) struct FileIdCapture {
    files: Arc<Mutex<Vec<CreatedFile>>>,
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
        let files = Arc::new(Mutex::new(Vec::new()));
        let (out, reader) = (files.clone(), page.clone());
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
                        let found = parse_file_create(&body.body);
                        if let Ok(mut all) = out.lock() {
                            all.extend(found);
                        }
                    }
                    else => break,
                }
            }
        });
        Ok(Self { files, task })
    }

    /// 目前收到的 ID 數（不重複）：Shopify 每完成一張上傳就回一次 fileCreate，用來算上傳進度
    pub(super) fn count(&self) -> usize {
        self.files
            .lock()
            .map(|v| v.iter().map(|(id, _)| id).collect::<HashSet<_>>().len())
            .unwrap_or(0)
    }

    /// 目前收到的 ID，照上傳檔名排好（不停止監看）
    pub(super) fn ordered(&self, names: &[String]) -> Vec<String> {
        self.files.lock().map(|v| order_by_names(&v, names)).unwrap_or_default()
    }

    /// 等到收齊 `expected` 個 ID 或逾時，停止監看並回傳照上傳檔名排好的 ID（可能少於預期，由呼叫端回報）
    pub(super) async fn finish(self, expected: usize, wait: Duration, names: &[String]) -> Vec<String> {
        let started = Instant::now();
        while self.count() < expected && started.elapsed() < wait {
            sleep(POLL_INTERVAL).await;
        }
        // 不呼叫 Network.disable：chromiumoxide 接管分頁時自己就啟用 Network（handler/network.rs init_commands），
        // 關掉會影響它追蹤這個分頁的請求（S2b r1 質詢 2）
        self.task.abort();
        self.ordered(names)
    }
}
