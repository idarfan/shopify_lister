//! 建立前的防重複與網址代碼撞名（上架欄位 P3；P0 決定 5、P3 決定 1）。
//!
//! 1. 本機同一個 Amazon 網址已有 Shopify 商品 ID，且商店裡還找得到那件 → 擋下（規格寫「提示改用更新原商品」，但程式還沒有這個功能，訊息改請使用者到後台修改）。
//!    （ID 在商店裡已經不存在，例如草稿被刪掉，就不擋，但說明一下。）
//! 2. 本機填過但沒拿到 ID → 用 Admin API 查存過的網址代碼與這次的網址代碼，商店裡有就擋下（可能是上次存好的）。
//! 3. 沒填過 → 網址代碼被別件用了就改用 `-2`、`-3`…（不用編號區分）。
//!
//! 查不到 Shopify（沒有憑證、網路失敗）時擋下：寧可不開網頁，也不要建出重複商品。

use anyhow::Result;
use std::future::Future;

/// 撞名最多試到 `-<這個數字>`
const MAX_SUFFIX: u32 = 20;

/// 本機同一個 Amazon 網址的舊紀錄
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LocalRecord {
    pub listed_id: String,
    pub product_gid: Option<String>,
    pub handle: Option<String>,
}

/// 檢查結果
#[derive(Debug, PartialEq)]
pub(crate) enum Gate {
    /// 可以建立；handle 是要用的網址代碼，note 是要告訴使用者的話（改了網址代碼、舊 ID 已不在）
    Allow { handle: String, note: Option<String> },
    Block(String),
}

/// 「建立」流程用語；T4：匯出 CSV 時由 `csv_wording` 換成匯出用語
const CREATE_AGAIN: &str = "不要再按「建立」";
const NO_PAGE: &str = "先不開網頁";
const CSV_AGAIN: &str = "不要再匯出 CSV";
const NO_CSV: &str = "先不匯出";

/// T4 決定 1、2：匯出 CSV 被擋時，把寫給「建立」的字換成匯出用語，其餘說明相同
pub(crate) fn csv_wording(msg: &str) -> String {
    msg.replace(CREATE_AGAIN, CSV_AGAIN).replace(NO_PAGE, NO_CSV)
}

fn api_failed(e: anyhow::Error) -> Gate {
    Gate::Block(format!("⛔ 無法向 Shopify 確認這件商品有沒有建立過（{:#}），{}，以免建出重複商品", e, NO_PAGE))
}

/// 決定能不能建立。`exists_id`：商品 ID 在商店裡還在嗎；`taken`：網址代碼被哪件商品用了（沒有回 None）
pub(crate) async fn decide<FI, FutI, FH, FutH>(
    records: &[LocalRecord],
    handle: &str,
    exists_id: FI,
    taken: FH,
) -> Gate
where
    FI: Fn(String) -> FutI,
    FutI: Future<Output = Result<bool>>,
    FH: Fn(String) -> FutH,
    FutH: Future<Output = Result<Option<String>>>,
{
    let mut gone = Vec::new();
    for gid in records.iter().filter_map(|r| r.product_gid.clone()) {
        match exists_id(gid.clone()).await {
            Ok(true) => {
                return Gate::Block(format!(
                    "⛔ 這件商品已經建立過（Shopify 商品 {}），{}；要改內容請到 Shopify 後台修改（程式還沒有「更新原商品」功能）",
                    gid, CREATE_AGAIN
                ))
            }
            Ok(false) => gone.push(gid),
            Err(e) => return api_failed(e),
        }
    }
    let filled_before = records.iter().any(|r| r.product_gid.is_none());
    if filled_before {
        let mut handles: Vec<String> = records.iter().filter_map(|r| r.handle.clone()).collect();
        handles.push(handle.to_owned());
        handles.dedup();
        for h in handles {
            match taken(h.clone()).await {
                Ok(Some(gid)) => {
                    return Gate::Block(format!(
                        "⛔ 上次填過這件但沒記到商品 ID，商店裡已有網址代碼「{}」的商品（{}），可能就是上次存好的；請先到後台確認，是同一件就不要再建立，要改內容請到後台修改（程式還沒有「更新原商品」功能）",
                        h, gid
                    ))
                }
                Ok(None) => {}
                Err(e) => return api_failed(e),
            }
        }
    }
    let gone_note = (!gone.is_empty()).then(|| format!("本機記的商品 {} 在商店裡已經不存在，照常建立", gone.join("、")));
    for n in 1..=MAX_SUFFIX {
        let candidate = if n == 1 { handle.to_owned() } else { format!("{}-{}", handle, n) };
        match taken(candidate.clone()).await {
            Ok(None) => {
                let renamed = (n > 1).then(|| format!("網址代碼「{}」已被商店裡別的商品使用，改用「{}」", handle, candidate));
                let note = [gone_note, renamed].into_iter().flatten().collect::<Vec<_>>();
                return Gate::Allow { handle: candidate, note: (!note.is_empty()).then(|| note.join("；")) };
            }
            Ok(Some(_)) => {}
            Err(e) => return api_failed(e),
        }
    }
    Gate::Block(format!("⛔ 網址代碼「{}」到「{}-{}」都被用了，請在 #01 手動改一個", handle, handle, MAX_SUFFIX))
}


impl super::admin_api::AdminApi {
    /// 商品 ID 在商店裡還在嗎（`product(id:)` 是 null＝不在）
    async fn product_exists(&self, product_gid: &str) -> Result<bool> {
        let body = self.graphql("query($id: ID!) { product(id: $id) { id } }", serde_json::json!({ "id": product_gid })).await?;
        match body.pointer("/data/product") {
            Some(serde_json::Value::Null) => Ok(false),
            Some(p) if p["id"].as_str() == Some(product_gid) => Ok(true),
            _ => Err(anyhow::anyhow!("讀商品回應格式不符：{}", body)),
        }
    }
}

/// 本機同一個 Amazon 網址的其他紀錄（不含這次這筆）
fn local_records(product: &crate::models::ListedProduct) -> Result<Vec<LocalRecord>> {
    let conn = crate::db::open_db(std::path::Path::new(crate::db::DB_PATH))?;
    let rows = crate::db::listed_handle_store::same_source_records(&conn, &product.amazon_url, &product.id)?;
    Ok(rows
        .into_iter()
        .map(|(listed_id, product_gid, handle)| LocalRecord { listed_id, product_gid, handle })
        .collect())
}

/// 建立前檢查（真的查本機 DB 與 Shopify Admin API，只讀）
pub(super) async fn check_before_create(product: &crate::models::ListedProduct, handle: &str) -> Gate {
    let records = match local_records(product) {
        Ok(r) => r,
        Err(e) => return Gate::Block(format!("⛔ 讀不到本機上架紀錄（{:#}），無法確認有沒有建立過，{}", e, NO_PAGE)),
    };
    let api = match super::admin_api::AdminApi::from_env().await {
        Ok(api) => api,
        Err(e) => return api_failed(e),
    };
    let api = &api;
    decide(
        &records,
        handle,
        |gid| async move { api.product_exists(&gid).await },
        |h| async move { api.product_by_handle(&h).await.map(|p| p.map(|p| p.gid)) },
    )
    .await
}

#[cfg(test)]
#[path = "dup_guard_tests.rs"]
mod tests;
