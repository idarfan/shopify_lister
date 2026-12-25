//! Shopify Admin GraphQL API（web-fill S2b：刪除未被使用的上傳圖片，規格裁示 7）。
//! 憑證：Dev Dashboard 自訂 App 的 Client ID／secret，只從環境變數讀；用 client credentials grant 換 token（24 小時有效）。
//! token 與 secret 不寫檔、不放進錯誤訊息。權限：`read_files`／`write_files`（檔案查詢與刪除）、`read_products`（儲存後比對商品圖片）。

use crate::shopify::store_products_url;
use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

pub const ENV_CLIENT_ID: &str = "SHOPIFY_CLIENT_ID";
pub const ENV_CLIENT_SECRET: &str = "SHOPIFY_CLIENT_SECRET";
const API_VERSION: &str = "2026-10";
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);

/// App 憑證（Debug 不印出內容）
pub struct Credentials {
    client_id: String,
    client_secret: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Credentials(<redacted>)")
    }
}

/// 從環境變數讀 App 憑證；缺少時回報變數名稱（不含任何值）
pub fn credentials_from_env() -> Result<Credentials> {
    let read = |name: &str| {
        std::env::var(name)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    match (read(ENV_CLIENT_ID), read(ENV_CLIENT_SECRET)) {
        (Some(client_id), Some(client_secret)) => Ok(Credentials { client_id, client_secret }),
        _ => Err(anyhow!(
            "未設定環境變數 {}／{}（Shopify Admin API 憑證）",
            ENV_CLIENT_ID,
            ENV_CLIENT_SECRET
        )),
    }
}

/// 由設定檔的商品列表網址（`https://admin.shopify.com/store/<商店代號>/products`）推出 `https://<商店代號>.myshopify.com`
pub fn shop_base_url() -> Result<String> {
    shop_base_from_admin_url(&store_products_url()?)
}

pub(crate) fn shop_base_from_admin_url(admin_url: &str) -> Result<String> {
    let handle = admin_url
        .split("/store/")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .filter(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .ok_or_else(|| anyhow!("無法從商店網址取得商店代號：{}", admin_url))?;
    Ok(format!("https://{}.myshopify.com", handle))
}

/// `gid://shopify/MediaImage/123` → `123`（files 查詢語法用數字 ID）
pub(crate) fn gid_number(gid: &str) -> Option<&str> {
    gid.rsplit('/')
        .next()
        .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// 檔案目前的使用狀態
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileUse {
    /// 沒有被任何地方使用（`used_in:none`）
    Unused,
    /// 存在且有被使用（商品或其他地方）
    InUse,
    /// 檔案庫查不到（已刪除）
    Missing,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

pub struct AdminApi {
    http: reqwest::Client,
    endpoint: String,
    token: String,
}

impl AdminApi {
    /// 用環境變數的憑證換 token
    pub async fn from_env() -> Result<Self> {
        #[cfg(test)]
        test_calls::bump();
        Self::connect(&credentials_from_env()?, &shop_base_url()?).await
    }

    pub async fn connect(creds: &Credentials, shop_base: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .build()
            .context("建立 HTTP 用戶端失敗")?;
        let resp = http
            .post(format!("{}/admin/oauth/access_token", shop_base))
            .form(&[
                ("grant_type", "client_credentials"),
                ("client_id", creds.client_id.as_str()),
                ("client_secret", creds.client_secret.as_str()),
            ])
            .send()
            .await
            .context("Shopify Admin API 取得 token 失敗（連線）")?;
        let status = resp.status();
        let body: TokenResponse = resp
            .json()
            .await
            .with_context(|| format!("Shopify Admin API 取得 token 失敗（HTTP {}，回應不是 JSON）", status))?;
        let token = body.access_token.filter(|t| !t.is_empty()).ok_or_else(|| {
            anyhow!(
                "Shopify Admin API 取得 token 失敗（HTTP {}）：{} {}",
                status,
                body.error.unwrap_or_default(),
                body.error_description.unwrap_or_default()
            )
        })?;
        Ok(Self {
            http,
            endpoint: format!("{}/admin/api/{}/graphql.json", shop_base, API_VERSION),
            token,
        })
    }

    pub(super) async fn graphql(&self, query: &str, variables: Value) -> Result<Value> {
        self.graphql_lang(query, variables, None).await
    }

    /// 帶 `Accept-Language` 的查詢（P2：類別名稱要繁中，實測 `zh-TW` 會回繁中名稱與路徑）
    pub(super) async fn graphql_lang(&self, query: &str, variables: Value, lang: Option<&str>) -> Result<Value> {
        let mut req = self
            .http
            .post(&self.endpoint)
            .header("X-Shopify-Access-Token", &self.token);
        if let Some(lang) = lang {
            req = req.header("Accept-Language", lang);
        }
        let resp = req
            .json(&json!({ "query": query, "variables": variables }))
            .send()
            .await
            .context("Shopify Admin API 連線失敗")?;
        let status = resp.status();
        let body: Value = resp
            .json()
            .await
            .with_context(|| format!("Shopify Admin API 回應不是 JSON（HTTP {}）", status))?;
        check_graphql(status.is_success(), body)
    }

    async fn files_match(&self, search: &str) -> Result<bool> {
        let q = "query($q: String) { files(first: 1, query: $q) { nodes { id } } }";
        let body = self.graphql(q, json!({ "q": search })).await?;
        files_nonempty(&body)
    }

    /// 查檔案使用狀態：`used_in:none` 才算未使用（比「不在商品中」嚴格，避免刪到其他地方在用的檔案）
    pub async fn file_use(&self, gid: &str) -> Result<FileUse> {
        let n = gid_number(gid).ok_or_else(|| anyhow!("檔案 ID 格式不符：{}", gid))?;
        if self.files_match(&format!("id:{} AND used_in:none", n)).await? {
            return Ok(FileUse::Unused);
        }
        if self.files_match(&format!("id:{}", n)).await? {
            Ok(FileUse::InUse)
        } else {
            Ok(FileUse::Missing)
        }
    }

    /// 商品目前的多媒體 ID（需要 `read_products`）。商品不存在時回傳空清單。
    /// 儲存後直接比對商品圖片，不依賴 files 搜尋索引（S2b r1 質詢 1，使用者裁示加 read_products）
    pub async fn product_media_ids(&self, product_gid: &str) -> Result<Vec<String>> {
        let q = "query($id: ID!) { product(id: $id) { media(first: 250) { nodes { id } } } }";
        let body = self.graphql(q, json!({ "id": product_gid })).await?;
        parse_product_media(&body)
    }

    /// 設定檔案 alt 文字（SEO-1：fileUpdate，write_files 權限）；逐張回報失敗，不假裝成功
    pub async fn set_file_alts(&self, items: &[(String, String)]) -> Vec<(String, std::result::Result<(), String>)> {
        let q = "mutation($files: [FileUpdateInput!]!) { fileUpdate(files: $files) { files { id alt } userErrors { field message code } } }";
        let files: Vec<Value> = items
            .iter()
            .map(|(id, alt)| json!({ "id": id, "alt": alt }))
            .collect();
        match self.graphql(q, json!({ "files": files })).await {
            Ok(body) => parse_file_update(&body, items),
            Err(e) => items
                .iter()
                .map(|(id, _)| (id.clone(), Err(format!("{:#}", e))))
                .collect(),
        }
    }

    /// 刪除檔案（永久）；回傳 Shopify 回報已刪除的 ID
    pub async fn delete_files(&self, gids: &[String]) -> Result<Vec<String>> {
        if gids.is_empty() {
            return Ok(vec![]);
        }
        let q = "mutation($ids: [ID!]!) { fileDelete(fileIds: $ids) { deletedFileIds userErrors { field message code } } }";
        let body = self.graphql(q, json!({ "ids": gids })).await?;
        parse_file_delete(&body)
    }

    /// 這個 App 目前的權限（只讀，查 write_products 用；只給實機測試）
    #[cfg(test)]
    pub async fn access_scopes(&self) -> Result<Vec<String>> {
        let q = "query { currentAppInstallation { accessScopes { handle } } }";
        let body = self.graphql(q, json!({})).await?;
        body.pointer("/data/currentAppInstallation/accessScopes")
            .and_then(Value::as_array)
            .map(|s| s.iter().filter_map(|v| v["handle"].as_str().map(str::to_owned)).collect())
            .ok_or_else(|| anyhow!("accessScopes 回應格式不符：{}", body))
    }

    /// 已儲存商品加標籤（tagsAdd，write_products；使用者裁示 12-17：補上新版頁面加不進去的既有標籤）
    pub async fn add_product_tags(&self, product_gid: &str, tags: &[String]) -> Result<()> {
        let q = "mutation($id: ID!, $tags: [String!]!) { tagsAdd(id: $id, tags: $tags) { node { id } userErrors { field message } } }";
        let body = self.graphql(q, json!({ "id": product_gid, "tags": tags })).await?;
        parse_tags_add(&body)
    }

    /// 刪除商品（只給實機測試刪自己建的測試商品；正式流程不刪商品）
    #[cfg(test)]
    pub async fn delete_product(&self, product_gid: &str) -> Result<()> {
        let q = "mutation($id: ID!) { productDelete(input: { id: $id }) { deletedProductId userErrors { field message } } }";
        let body = self.graphql(q, json!({ "id": product_gid })).await?;
        match body.pointer("/data/productDelete/deletedProductId").and_then(Value::as_str) {
            Some(id) if id == product_gid => Ok(()),
            _ => Err(anyhow!("productDelete 失敗：{}", body)),
        }
    }

    /// 商品的 handle 與建立時間（tagsAdd 前確認是這次填的商品；L1 r1 問題 1）
    pub async fn product_identity(&self, product_gid: &str) -> Result<(String, String)> {
        let q = "query($id: ID!) { product(id: $id) { handle createdAt } }";
        let body = self.graphql(q, json!({ "id": product_gid })).await?;
        parse_product_identity(&body)
    }

    /// 用網址代碼找商店裡的商品（草稿、封存也找得到）；找不到回 None
    pub async fn product_by_handle(&self, handle: &str) -> Result<Option<StoreProduct>> {
        let q = "query($h: String!) { productByIdentifier(identifier: { handle: $h }) { id title handle status } }";
        let body = self.graphql(q, json!({ "h": handle })).await?;
        parse_product_by_handle(&body)
    }

    /// 重新上架：把商品狀態改成上架中（只改狀態，內容、圖片、價格、庫存都不動）
    pub async fn activate_product(&self, product_gid: &str) -> Result<()> {
        let q = "mutation($p: ProductUpdateInput!) { productUpdate(product: $p) { product { id status } userErrors { field message } } }";
        let body = self.graphql(q, json!({ "p": { "id": product_gid, "status": "ACTIVE" } })).await?;
        parse_activate(&body, product_gid)
    }

    /// 目前商店名稱（P1：廠商不得等於店名；只讀）
    pub async fn shop_name(&self) -> Result<String> {
        let body = self.graphql("query { shop { name } }", json!({})).await?;
        parse_shop_name(&body)
    }

    /// 讀回商品標籤（驗證 tagsAdd 真的加上）
    pub async fn product_tags(&self, product_gid: &str) -> Result<Vec<String>> {
        let q = "query($id: ID!) { product(id: $id) { tags } }";
        let body = self.graphql(q, json!({ "id": product_gid })).await?;
        parse_product_tags(&body)
    }
}

pub(crate) fn parse_shop_name(body: &Value) -> Result<String> {
    body.pointer("/data/shop/name")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("shop.name 回應格式不符：{}", body))
}

pub(crate) fn parse_tags_add(body: &Value) -> Result<()> {
    let payload = body
        .pointer("/data/tagsAdd")
        .ok_or_else(|| anyhow!("tagsAdd 回應格式不符：{}", body))?;
    if let Some(errs) = payload["userErrors"].as_array().filter(|e| !e.is_empty()) {
        return Err(anyhow!("tagsAdd 失敗：{}", Value::Array(errs.clone())));
    }
    Ok(())
}

/// 商店裡的一件商品（重新上架核對用）
#[derive(Debug, Clone, PartialEq)]
pub struct StoreProduct {
    pub gid: String,
    pub title: String,
    pub handle: String,
    /// ACTIVE／DRAFT／ARCHIVED
    pub status: String,
}

/// `productByIdentifier` 是 null＝商店裡沒有；格式不符報錯（不可當成沒有）
pub(crate) fn parse_product_by_handle(body: &Value) -> Result<Option<StoreProduct>> {
    match body.pointer("/data/productByIdentifier") {
        Some(Value::Null) => Ok(None),
        Some(p) => {
            let field = |k: &str| p[k].as_str().map(str::to_owned);
            match (field("id"), field("title"), field("handle"), field("status")) {
                (Some(gid), Some(title), Some(handle), Some(status)) => Ok(Some(StoreProduct { gid, title, handle, status })),
                _ => Err(anyhow!("商品回應格式不符：{}", body)),
            }
        }
        None => Err(anyhow!("查商品失敗（回應格式不符）：{}", body)),
    }
}

/// 改成上架中的回應：有 userErrors、改到別件、或回傳狀態不是 ACTIVE 都算失敗
pub(crate) fn parse_activate(body: &Value, product_gid: &str) -> Result<()> {
    let errors: Vec<&str> = body
        .pointer("/data/productUpdate/userErrors")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|e| e["message"].as_str()).collect())
        .unwrap_or_default();
    if !errors.is_empty() {
        return Err(anyhow!("Shopify 拒絕改成上架中：{}", errors.join("；")));
    }
    let p = body.pointer("/data/productUpdate/product");
    match p.map(|p| (p["id"].as_str(), p["status"].as_str())) {
        Some((Some(id), Some("ACTIVE"))) if id == product_gid => Ok(()),
        _ => Err(anyhow!("改成上架中沒有成功（回應：{}）", body)),
    }
}

pub(crate) fn parse_product_identity(body: &Value) -> Result<(String, String)> {
    let p = body.pointer("/data/product").filter(|p| !p.is_null());
    match p.and_then(|p| Some((p["handle"].as_str()?.to_owned(), p["createdAt"].as_str()?.to_owned()))) {
        Some(v) => Ok(v),
        None => Err(anyhow!("讀不到商品 handle／建立時間（商品不存在或回應格式不符）：{}", body)),
    }
}

pub(crate) fn parse_product_tags(body: &Value) -> Result<Vec<String>> {
    body.pointer("/data/product/tags")
        .and_then(Value::as_array)
        .map(|t| t.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
        .ok_or_else(|| anyhow!("讀不到商品標籤（商品不存在或回應格式不符）：{}", body))
}

/// GraphQL 回應：HTTP 失敗或有頂層 errors 都算失敗
pub(crate) fn check_graphql(http_ok: bool, body: Value) -> Result<Value> {
    if let Some(errors) = body.get("errors").filter(|e| !e.is_null()) {
        return Err(anyhow!("Shopify Admin API 錯誤：{}", errors));
    }
    if !http_ok {
        return Err(anyhow!("Shopify Admin API HTTP 失敗：{}", body));
    }
    Ok(body)
}

pub(crate) fn files_nonempty(body: &Value) -> Result<bool> {
    body.pointer("/data/files/nodes")
        .and_then(Value::as_array)
        .map(|nodes| !nodes.is_empty())
        .ok_or_else(|| anyhow!("files 查詢回應格式不符：{}", body))
}

pub(crate) fn parse_product_media(body: &Value) -> Result<Vec<String>> {
    let product = body
        .pointer("/data/product")
        .ok_or_else(|| anyhow!("product 查詢回應格式不符：{}", body))?;
    if product.is_null() {
        return Ok(vec![]);
    }
    product
        .pointer("/media/nodes")
        .and_then(Value::as_array)
        .map(|nodes| nodes.iter().filter_map(|n| n["id"].as_str().map(str::to_owned)).collect())
        .ok_or_else(|| anyhow!("product media 回應格式不符：{}", body))
}

pub(crate) fn parse_file_delete(body: &Value) -> Result<Vec<String>> {
    let payload = body
        .pointer("/data/fileDelete")
        .ok_or_else(|| anyhow!("fileDelete 回應格式不符：{}", body))?;
    if let Some(errs) = payload["userErrors"].as_array().filter(|e| !e.is_empty()) {
        return Err(anyhow!("fileDelete 失敗：{}", Value::Array(errs.clone())));
    }
    Ok(payload["deletedFileIds"]
        .as_array()
        .map(|ids| ids.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
        .unwrap_or_default())
}

pub(crate) fn parse_file_update(
    body: &Value,
    items: &[(String, String)],
) -> Vec<(String, std::result::Result<(), String>)> {
    let Some(payload) = body.pointer("/data/fileUpdate") else {
        return items
            .iter()
            .map(|(id, _)| (id.clone(), Err(format!("fileUpdate 回應格式不符：{}", body))))
            .collect();
    };
    let errs = payload["userErrors"].as_array().cloned().unwrap_or_default();
    if errs.is_empty() {
        return items.iter().map(|(id, _)| (id.clone(), Ok(()))).collect();
    }
    // userErrors 的 field 形如 ["files", "0", "alt"]；指不出是哪張就全部標失敗並附原文
    items
        .iter()
        .enumerate()
        .map(|(i, (id, _))| {
            let mine: Vec<&Value> = errs
                .iter()
                .filter(|e| {
                    e["field"]
                        .as_array()
                        .is_some_and(|f| f.get(1).and_then(Value::as_str) == Some(&i.to_string()))
                })
                .collect();
            if mine.is_empty() && errs.iter().all(|e| e["field"].as_array().is_some_and(|f| f.len() > 1)) {
                (id.clone(), Ok(()))
            } else {
                let shown: Vec<String> = if mine.is_empty() {
                    errs.iter().map(|e| e.to_string()).collect()
                } else {
                    mine.iter().map(|e| e.to_string()).collect()
                };
                (id.clone(), Err(format!("fileUpdate 失敗：{}", shown.join("；"))))
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "admin_api_tests.rs"]
mod tests;

/// P4 驗證用：這個執行緒（tokio::test 預設單執行緒）嘗試連 Shopify Admin API 的次數
#[cfg(test)]
pub(crate) mod test_calls {
    use std::cell::Cell;

    thread_local! {
        static CALLS: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn bump() {
        CALLS.with(|c| c.set(c.get() + 1));
    }

    pub(crate) fn count() -> usize {
        CALLS.with(Cell::get)
    }
}
