//! web-fill：經 9222 CDP 開 Shopify 後台「新增商品」頁，把商品資料直接填進網頁。
//! 規格：SPEC-web-fill.md；頁面結構：docs/shopify-new-product-dom.md。
//! 只填不存：不點儲存／發佈，分頁留給使用者檢查後自己按「儲存」（使用者裁示 1）。
//! 例外（SEO-1／SEO-3，2026-12-13 裁示）：可點開「搜尋引擎產品資訊」編輯區填 SEO 三欄，
//! 以及廠商／類型／標籤的 popover 選取（搜尋、選既有值或點「新增」建立新值）；仍不點儲存。
//! 2026-12-17 版面（裁示 13）：圖片要開「選取檔案」視窗上傳、照順序勾選後按視窗的「完成」（不是商品儲存）；
//! 既有標籤頁面加不進去，使用者自己按儲存後由 `tag_patch` 用 Admin API 補上。

mod admin_api;

pub use admin_api::StoreProduct;

/// 重新上架前核對：用網址代碼找商店裡的商品（只讀）；找不到回 None
pub(crate) async fn store_product(handle: &str) -> anyhow::Result<Option<StoreProduct>> {
    admin_api::AdminApi::from_env().await?.product_by_handle(handle).await
}

/// 目前商店名稱（P1 廠商檢查用；只讀）
pub(crate) async fn current_shop_name() -> anyhow::Result<String> {
    admin_api::AdminApi::from_env().await?.shop_name().await
}

/// 重新上架：把商品改成上架中（只改狀態）
pub(crate) async fn activate_store_product(product_gid: &str) -> anyhow::Result<()> {
    admin_api::AdminApi::from_env().await?.activate_product(product_gid).await
}

/// P2：搜尋 Shopify 標準分類（繁中，只讀；快取由呼叫端處理）
pub(crate) async fn search_store_categories(term: &str) -> anyhow::Result<Vec<crate::category::Category>> {
    admin_api::AdminApi::from_env().await?.search_categories(term).await
}
mod category_api;
mod dup_guard;
mod listing_snapshot;
mod presend_web;
mod vendor_after_save;
pub(crate) use vendor_after_save::store_vendor_verdict_from_env;
#[cfg(test)]
pub(crate) use admin_api::test_calls;
pub use listing_snapshot::read_online as read_listing_online;
mod cleanup;
mod discard_watch;
mod file_ids;
mod images;
mod media_order;
mod scrub_payload;
mod square_pad;
mod tag_patch;
pub use tag_patch::Later;

use super::store_products_url;
use crate::amazon::{download_images_cached, CachedImage, IMAGE_CACHE_DIR};
use cleanup::{CleanupReport, CleanupTiming};
pub use cleanup::{cleanup_pending_on_startup, pending_cleanup_count};
// FillProgress 由本檔定義、經 shopify 對外提供
use std::path::PathBuf;
use tokio::task::JoinHandle;
use crate::models::{build_shopify_61_fields_with_seo, description_html_with_summary, image_alt_text, markdown_to_shopify_html, ListedProduct, SeoInputs};
use anyhow::{anyhow, Context, Result};
use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::target::CreateTargetParams;
use chromiumoxide::page::Page;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::time::Duration;
use tokio::time::{sleep, timeout, Instant};

/// 新增商品頁狀態偵測（只讀）；與 S1 實驗腳本共用同一份 JS
const PROBE_JS: &str = include_str!("js/new_product_probe.js");
/// 新增商品頁填值（只填不存）；與 S1 實驗腳本共用同一份 JS
const FILL_JS: &str = include_str!("js/new_product_fill.js");

/// 等待新增商品頁就緒的上限（S0 實測 8～16 秒）
const PAGE_READY_TIMEOUT: Duration = Duration::from_secs(30);
const PROBE_INTERVAL: Duration = Duration::from_millis(500);
const EVAL_TIMEOUT: Duration = Duration::from_secs(90); // SEO-3 popover 逐值等待（廠商/類型/多個標籤）
const NEW_TAB_TIMEOUT: Duration = Duration::from_secs(10);

/// 被導到登入頁以外的頁面時，持續多久才判定（避免載入途中短暫經過其他網址就誤判）
const UNEXPECTED_PAGE_GRACE: Duration = Duration::from_secs(3);

pub const MSG_NOT_LOGGED_IN: &str = "請先在 9222 的 Chrome 登入 Shopify 後台";
pub const MSG_UNEXPECTED_PAGE: &str = "Shopify 新增商品頁被導到其他頁面，未填寫";
pub const MSG_PAGE_TIMEOUT: &str =
    "新增商品頁載入逾時（30 秒），請確認網路或 Shopify 後台是否正常";

fn new_product_url() -> Result<String> {
    Ok(format!("{}/new", store_products_url()?))
}

/// 單一欄位的填寫結果
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FieldFillResult {
    pub field: String,
    pub ok: bool,
    pub detail: String,
}

/// 新增商品頁填寫結果（逐欄）
#[derive(Debug, Clone, PartialEq)]
pub struct FillReport {
    pub fields: Vec<FieldFillResult>,
}

impl FillReport {
    #[cfg(test)]
    pub fn filled_count(&self) -> usize {
        self.fields.iter().filter(|f| f.ok).count()
    }

    pub fn failed(&self) -> Vec<&FieldFillResult> {
        self.fields.iter().filter(|f| !f.ok).collect()
    }

    /// 狀態列文字（規格 S3）：「已填好 N 欄，請檢查後按儲存」，有失敗欄位時逐欄列出。
    /// N 只算網頁上的欄位，不含「圖片清理」（它不是網頁欄位，失敗時才列出）。
    pub fn status_message(&self) -> String {
        let filled = self
            .fields
            .iter()
            .filter(|f| f.ok && f.field != CLEANUP_FIELD && f.field != scrub_payload::SCRUB_FIELD && f.field != GUARD_FIELD)
            .count();
        // P3：刪了哪些來源字樣接在最後（不算填好的欄位）
        let scrubbed = self
            .fields
            .iter()
            .filter(|f| f.field == scrub_payload::SCRUB_FIELD || f.field == GUARD_FIELD)
            .map(|f| format!("；{}", f.detail))
            .collect::<String>();
        let head = format!("已填好 {} 欄，請到 Chrome 分頁檢查後按儲存", filled);
        let failed = self.failed();
        if failed.is_empty() {
            return format!("✅ {}{}", head, scrubbed);
        }
        let list: Vec<String> = failed
            .iter()
            .map(|f| format!("{}（{}）", f.field, f.detail))
            .collect();
        // P2 r1 質詢 2：狀態沒改成草稿放最前面（照樣按儲存會變成買家看得到的啟用商品）
        let warn = if status_set_to_draft(&self.fields) { "" } else { MSG_STATUS_NOT_DRAFT };
        format!("{}⚠️ {}；失敗 {} 欄：{}{}", warn, head, failed.len(), list.join("、"), scrubbed)
    }
}

/// 送進 FILL_JS 的值；None 表示該欄不填
#[derive(Debug, Clone, PartialEq, Serialize)]
struct FillPayload {
    title: Option<String>,
    html: Option<String>,
    price: Option<String>,
    weight: Option<String>,
    /// 庫存數量（61 欄 #31，預設 5；2026-12-03 使用者裁示：直接帶進網頁）
    inventory: Option<String>,
    /// SEO 三欄（61 欄 #44／#45／#1 最終值，SEO-1）；圖片上傳後才填
    seo_title: Option<String>,
    seo_description: Option<String>,
    handle: Option<String>,
    /// 廠商／類型／標籤（61 欄 #4／#6／#7 最終值，SEO-3）；None／空清單不填
    vendor: Option<String>,
    product_type: Option<String>,
    tags: Vec<String>,
    /// P2（P0 決定）：商品狀態，建立一律填 `DRAFT`（草稿），使用者確認無誤後自己在後台改成啟用
    status: Option<String>,
}

fn failed_field(field: &str, detail: &str) -> FieldFillResult {
    FieldFillResult {
        field: field.to_owned(),
        ok: false,
        detail: detail.to_owned(),
    }
}

/// 公斤數轉成填進網頁的字串：最多 3 位小數，去掉尾端 0（0.350 → "0.35"、2.0 → "2"）
fn format_weight_kg(weight_kg: f64) -> String {
    let s = format!("{:.3}", weight_kg);
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn positive(v: f64) -> Option<f64> {
    (v.is_finite() && v > 0.0).then_some(v)
}

/// 61 欄 UI 的欄位編號（`build_shopify_61_fields`），有覆寫值時網頁填寫改用覆寫值（使用者裁示 5）
const OVERRIDE_TITLE: usize = 2;
const OVERRIDE_BODY: usize = 3;
const OVERRIDE_PRICE: usize = 19;
const OVERRIDE_GRAMS: usize = 35;
const FIELD_INVENTORY: usize = 31;
const FIELD_HANDLE: usize = 1;
const FIELD_ALT: usize = 41;
const FIELD_VENDOR: usize = 4;
const FIELD_TYPE: usize = 6;
const FIELD_TAGS: usize = 7;
const FIELD_SEO_TITLE: usize = 44;
const FIELD_SEO_DESC: usize = 45;
/// 建立時的商品狀態（P2：草稿；值是頁面上狀態選單的 option value）
const STATUS_DRAFT: &str = "DRAFT";
/// FILL_JS 回報狀態那一欄的名稱
const STATUS_FIELD: &str = "狀態";
/// 狀態沒改成草稿時放在填寫結果最前面
const MSG_STATUS_NOT_DRAFT: &str = "⛔ 狀態沒改成草稿：按儲存前請先在 Shopify 頁面把狀態改成「草稿」（存好後程式也會用 API 改回草稿）。";

/// 填寫結果裡「狀態」那一欄成功了沒（沒有這一欄也算沒成功）
fn status_set_to_draft(fields: &[FieldFillResult]) -> bool {
    fields.iter().any(|f| f.field == STATUS_FIELD && f.ok)
}

/// 這件商品的 SEO 輸入：product_seo 翻譯產出＋圖片「標題」譯文（讀不到走備援，不擋填寫）
fn seo_inputs(product: &ListedProduct) -> SeoInputs {
    crate::db::open_db(std::path::Path::new(crate::db::DB_PATH))
        .map(|conn| crate::db::product_seo_store::seo_inputs(&conn, &product.amazon_url, &product.image_urls))
        .unwrap_or_default()
}

/// 61 欄表格目前的值（含覆寫值與預設值，與 UI、CSV 一致）
fn field_61_value(product: &ListedProduct, idx: usize) -> String {
    build_shopify_61_fields_with_seo(
        &product.title,
        &product.description_text,
        product.final_price_twd,
        product.weight_kg,
        &product.image_urls,
        &product.amazon_url,
        &product.shopify_field_overrides,
        &seo_inputs(product),
    )
    .into_iter()
    .find(|r| r.index == idx)
    .map(|r| r.value.trim().to_owned())
    .unwrap_or_default()
}

/// 庫存：須為 0 以上的整數，否則列為失敗、不填
fn effective_inventory(product: &ListedProduct) -> Result<String, String> {
    let v = field_61_value(product, FIELD_INVENTORY);
    v.parse::<u32>()
        .map(|n| n.to_string())
        .map_err(|_| format!("庫存數「{}」不是 0 以上的整數，未填寫", v))
}

fn override_of(product: &ListedProduct, idx: usize) -> Option<&str> {
    product.shopify_field_overrides.get(&idx).map(|s| s.trim())
}

/// 描述：與 CSV 匯出相同規則（含 `<` 視為 HTML，否則當 Markdown 轉換）；
/// 無覆寫時開頭加摘要（SEO-3），有覆寫歸使用者不加
fn effective_html(product: &ListedProduct) -> String {
    match override_of(product, OVERRIDE_BODY) {
        Some(ov) if ov.contains('<') => ov.to_owned(),
        Some(ov) => markdown_to_shopify_html(ov),
        None => description_html_with_summary(&product.description_text, &seo_inputs(product)),
    }
}

/// 61 欄 #7 標籤字串拆成逐個標籤（逗號／頓號／分號分隔，去空白、去重複、保序）
fn split_tags(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in raw.split([',', '，', '、', ';', '；']) {
        let t = t.trim();
        if !t.is_empty() && !out.iter().any(|x| x == t) {
            out.push(t.to_owned());
        }
    }
    out
}

/// 售價：覆寫值去掉千分位逗號後須為正數，照輸入填（不四捨五入）；沒有覆寫則用算好的台幣售價取整數
fn effective_price(product: &ListedProduct) -> Result<String, String> {
    match override_of(product, OVERRIDE_PRICE) {
        Some(ov) => {
            let cleaned = ov.replace(',', "");
            cleaned
                .parse::<f64>()
                .ok()
                .and_then(positive)
                .map(|_| cleaned.clone())
                .ok_or_else(|| format!("售價覆寫值「{}」不是正數，未填寫", ov))
        }
        None => positive(product.final_price_twd)
            .map(|p| format!("{:.0}", p))
            .ok_or_else(|| "售價不是正數，未填寫".to_owned()),
    }
}

/// 重量（網頁以公斤填）：覆寫值是 #35「重量-克」，與 CSV 匯出相同只取數字，換算成公斤
fn effective_weight(product: &ListedProduct) -> Result<String, String> {
    match override_of(product, OVERRIDE_GRAMS) {
        Some(ov) => {
            let digits: String = ov.chars().filter(|c| c.is_ascii_digit()).collect();
            digits
                .parse::<f64>()
                .ok()
                .and_then(positive)
                .map(|g| format_weight_kg(g / 1000.0))
                .ok_or_else(|| format!("重量覆寫值「{}」不是正的克數，未填寫", ov))
        }
        None => positive(product.weight_kg)
            .map(format_weight_kg)
            .ok_or_else(|| "商品重量未知（0 kg），未填寫".to_owned()),
    }
}

/// 由商品資料（含 61 欄覆寫值）產生填值內容。不能填的欄位不送進網頁，直接列為失敗（不假裝成功）。
fn build_fill_payload(product: &ListedProduct) -> (FillPayload, Vec<FieldFillResult>) {
    let title_src = override_of(product, OVERRIDE_TITLE).unwrap_or(product.title.trim());
    let title = Some(title_src.to_owned())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "商品標題為空，未填寫".to_owned());
    let price = effective_price(product);
    let weight = effective_weight(product);
    let inventory = effective_inventory(product);

    let precheck_failed = [("標題", &title), ("售價", &price), ("重量", &weight), ("庫存", &inventory)]
        .into_iter()
        .filter_map(|(field, r)| r.as_ref().err().map(|why| failed_field(field, why)))
        .collect();

    let seo = |idx: usize| Some(field_61_value(product, idx)).filter(|v| !v.is_empty());
    let payload = FillPayload {
        title: title.ok(),
        html: Some(effective_html(product)),
        price: price.ok(),
        weight: weight.ok(),
        inventory: inventory.ok(),
        seo_title: seo(FIELD_SEO_TITLE),
        seo_description: seo(FIELD_SEO_DESC),
        handle: seo(FIELD_HANDLE),
        vendor: seo(FIELD_VENDOR),
        product_type: seo(FIELD_TYPE),
        tags: split_tags(&field_61_value(product, FIELD_TAGS)),
        status: Some(STATUS_DRAFT.to_owned()),
    };
    (payload, precheck_failed)
}

/// 把 `(arg) => {...};` 形式的 JS 檔包成立即呼叫的運算式；`arg` 以 JSON 傳入
fn call_js(src: &str, arg: &impl Serialize) -> Result<String> {
    let func = src.trim_end().trim_end_matches(';');
    let arg = serde_json::to_string(arg).context("序列化 JS 參數失敗")?;
    Ok(format!("({})({})", func, arg))
}

#[derive(Debug, Deserialize)]
struct ProbeState {
    state: String,
    href: String,
    #[serde(default)]
    detail: Option<String>,
}

async fn eval_json<T: DeserializeOwned>(page: &Page, expr: &str) -> Result<T> {
    // FILL_JS 是 async（等 SEO 區塊展開），要 awaitPromise 才拿得到回傳字串
    let params = chromiumoxide::cdp::js_protocol::runtime::EvaluateParams::builder()
        .expression(expr)
        .await_promise(true)
        .return_by_value(true)
        .build()
        .map_err(|e| anyhow!(e))?;
    let res = timeout(EVAL_TIMEOUT, page.evaluate_expression(params))
        .await
        .context("頁面 JS 執行逾時")?
        .context("頁面 JS 執行失敗")?;
    let raw: String = res.into_value().context("頁面 JS 未回傳字串")?;
    serde_json::from_str(&raw).with_context(|| format!("頁面 JS 回傳格式錯誤：{}", raw))
}

/// 錯誤訊息與證據只留網址的 origin＋路徑，去掉查詢字串與 fragment（S1 質詢 4：可能含 token 類參數）
fn redact_url(href: &str) -> &str {
    href.split(['?', '#']).next().unwrap_or(href)
}

/// 輪詢直到新增商品頁就緒；未登入、被導到其他頁面或逾時回傳錯誤（不嘗試登入）
async fn wait_new_product_page_ready(page: &Page, url: &str) -> Result<()> {
    let probe = call_js(PROBE_JS, &url)?;
    let started = Instant::now();
    let mut unexpected_since: Option<Instant> = None;
    // 2026-12-11：逾時時帶上最後一次 probe 的診斷（title／editor 各是否成立），
    // 下次再逾時不用靠手動 Console 來猜。detail 只來自頁面 DOM 布林值，不含 token。
    let mut last_detail = String::from("無 probe 回應");
    loop {
        // 導向途中 JS context 可能被銷毀，單次執行失敗視為仍在載入
        if let Ok(st) = eval_json::<ProbeState>(page, &probe).await {
            if let Some(d) = &st.detail {
                last_detail = d.clone();
            }
            let href = redact_url(&st.href);
            match st.state.as_str() {
                "ready" => return Ok(()),
                "login" => return Err(anyhow!("{}（目前網址：{}）", MSG_NOT_LOGGED_IN, href)),
                "unexpected" => {
                    let since = *unexpected_since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= UNEXPECTED_PAGE_GRACE {
                        return Err(anyhow!("{}（目前網址：{}）", MSG_UNEXPECTED_PAGE, href));
                    }
                }
                _ => unexpected_since = None,
            }
        }
        if started.elapsed() >= PAGE_READY_TIMEOUT {
            return Err(anyhow!("{}（最後狀態：{}）", MSG_PAGE_TIMEOUT, last_detail));
        }
        sleep(PROBE_INTERVAL).await;
    }
}

/// 填寫進度（顯示在狀態列的 uv 式進度條；2026-12-03 使用者要求）
#[derive(Debug, Clone, PartialEq)]
pub struct FillProgress {
    pub step: String,
    pub done: usize,
    /// 0 表示這一步沒有張數（只顯示步驟名稱）
    pub total: usize,
}

pub type Progress<'a> = &'a (dyn Fn(FillProgress) + Send + Sync);

fn step(name: &str) -> FillProgress {
    FillProgress { step: name.to_owned(), done: 0, total: 0 }
}

/// 「圖片清理」欄名（S2b：未儲存時刪除檔案庫裡這次上傳的圖）
const CLEANUP_FIELD: &str = "圖片清理";
/// P3：建立前檢查的說明（改了網址代碼、舊商品 ID 已不在）
const GUARD_FIELD: &str = "建立前檢查";
/// 廠商提醒（不擋）列在結果裡的欄名（P1：尚未核對店名、手動值含假名等）
const VENDOR_CHECK_FIELD: &str = "廠商檢查";

/// 上傳圖片的清理設定：待清理清單放哪、等多久
struct CleanupConfig {
    cache_dir: PathBuf,
    timing: CleanupTiming,
    /// 新增商品頁網址（由設定檔的商店代號組成）
    new_product_url: String,
}

/// 填寫結果，加上背景清理工作（有上傳圖片且已記錄時才有）
#[derive(Debug)]
struct FillOutcome {
    report: FillReport,
    cleanup: Option<JoinHandle<Result<CleanupReport>>>,
    /// 既有標籤：存好後用 Admin API 補（完成時回傳狀態列文字與是否捨棄）
    tag_patch: Option<JoinHandle<tag_patch::Later>>,
}

/// FILL_JS 回傳的一欄；標籤欄可能帶頁面加不進去的既有標籤
#[derive(Debug, Deserialize)]
struct RawFieldResult {
    field: String,
    ok: bool,
    detail: String,
    #[serde(default)]
    manual_tags: Vec<String>,
}

/// 網頁填完後的結果：逐欄報告，加上背景補標籤工作（完成時回傳要顯示在狀態列的文字）
pub struct FillDone {
    pub report: FillReport,
    pub later: Option<JoinHandle<tag_patch::Later>>,
    /// P3：網址代碼撞名改成 -2、-3（或去掉了編號）時的新值；呼叫端要寫回 #01 覆寫，存檔時才會記到正確的網址代碼
    pub handle_override: Option<String>,
}

/// P3 建立前檢查的結果：調整過網址代碼的商品（撞名 -2、去掉編號時寫進 #01 覆寫）與說明
pub struct ListingChecked {
    pub product: ListedProduct,
    pub handle_override: Option<String>,
    pub note: Option<String>,
}

/// 「建立」與新匯出 CSV 前的檢查（P3；P0 決定 5）：建立過就擋，網址代碼撞名改 -2、-3，不含編號
pub async fn guard_new_listing(product: &ListedProduct) -> std::result::Result<ListingChecked, String> {
    let asin = crate::models::asin_from_url(&product.amazon_url);
    let current = field_61_value(product, FIELD_HANDLE);
    let base_handle = crate::models::source_free_handle(&current, asin.as_deref());
    let (handle, note) = match dup_guard::check_before_create(product, &base_handle).await {
        dup_guard::Gate::Allow { handle, note } => (handle, note),
        dup_guard::Gate::Block(why) => return Err(why),
    };
    let handle_override = (handle != current).then(|| handle.clone());
    let product = match &handle_override {
        Some(h) => {
            let mut overrides = product.shopify_field_overrides.clone();
            overrides.insert(FIELD_HANDLE, h.clone());
            ListedProduct { shopify_field_overrides: overrides, ..product.clone() }
        }
        None => product.clone(),
    };
    Ok(ListingChecked { product, handle_override, note })
}

/// 新匯出 CSV 前的同一套檢查；T4：被擋時改用匯出用語（判斷不變）
pub async fn guard_new_csv(product: &ListedProduct) -> std::result::Result<ListingChecked, String> {
    guard_new_listing(product).await.map_err(|why| dup_guard::csv_wording(&why))
}

/// web-fill：先把商品圖片存進 `image_cache/`，再開新分頁到 Shopify「新增商品」頁，
/// 填標題、描述、售價、重量（S1），上傳圖片（S2），並在背景清理沒被使用的上傳圖片（S2b）。
/// 未登入時分頁停在登入頁讓使用者自行登入，回傳 MSG_NOT_LOGGED_IN；
/// 任一欄失敗不影響其餘欄位，逐欄列在 FillReport。
pub async fn fill_new_product_page(
    browser: &Browser,
    product: &ListedProduct,
    progress: Progress<'_>,
) -> Result<FillDone> {
    let ready = prepare_new_listing(product, progress).await?;
    open_and_fill(browser, ready, progress).await
}

/// 填網頁前的檢查結果（P4 送出前檢查 → P1 廠商 → P3 防重複 → 換網址代碼後再查一次）
pub(super) struct ReadyListing {
    vendor_warnings: Vec<String>,
    checked: ListingChecked,
}

/// 開分頁之前的全部檢查；P4 送出前檢查不連線、最先跑，擋下時對 Shopify 0 次呼叫
pub(super) async fn prepare_new_listing(product: &ListedProduct, progress: Progress<'_>) -> Result<ReadyListing> {
    progress(step("送出前檢查"));
    presend_web::presend_web(product).map_err(|why| anyhow!(why))?;
    // P1：廠商檢查沒通過就不開網頁（留空時 Shopify 會自動帶入店名）；和 61 欄 #04 用同一份值
    progress(step("檢查廠商"));
    let vendor_warnings = super::vendor_gate(product, &seo_inputs(product), &product.shopify_field_overrides)
        .await
        .map_err(|why| anyhow!(why))?;
    // P3：建立前先查有沒有建立過、網址代碼有沒有撞名（撞名改 -2、-3）；網址代碼不含編號
    progress(step("檢查是否建立過"));
    let checked = guard_new_listing(product).await.map_err(|why| anyhow!(why))?;
    // 網址代碼可能改成 -2：用實際要送的商品再查一次（不連線）
    presend_web::presend_web(&checked.product).map_err(|why| anyhow!(why))?;
    Ok(ReadyListing { vendor_warnings, checked })
}

async fn open_and_fill(browser: &Browser, ready: ReadyListing, progress: Progress<'_>) -> Result<FillDone> {
    let ReadyListing { vendor_warnings, checked } = ready;
    let guard_note = checked.note.clone();
    let handle_override = checked.handle_override.clone();
    let product = &checked.product;
    progress(step("準備圖片（有快取就不重新下載）"));
    // P6：使用者上傳的翻譯圖取代原圖，順序不變
    let replacements = crate::image_replace::replacements_for(&product.amazon_url).context("讀取上傳的翻譯圖失敗")?;
    let images = download_images_cached(&product.image_urls)
        .await
        .map(|imgs| crate::image_replace::apply_replacements(imgs, &replacements));
    progress(step("開啟 Shopify 新增商品頁"));
    // 正式流程不關分頁：填好留給使用者按儲存；未登入時停在登入頁讓使用者登入
    let new_url = new_product_url()?;
    let page = open_tab(browser, CreateTargetParams::new(new_url.clone())).await?;
    let config = CleanupConfig {
        cache_dir: PathBuf::from(IMAGE_CACHE_DIR),
        timing: cleanup::DEFAULT_TIMING,
        new_product_url: new_url,
    };
    let mut outcome = fill_page(&page, product, &images, &config, progress).await?;
    for note in vendor_warnings {
        outcome.report.fields.push(failed_field(VENDOR_CHECK_FIELD, &note));
    }
    if let Some(note) = guard_note {
        outcome.report.fields.push(FieldFillResult { field: GUARD_FIELD.to_owned(), ok: true, detail: note });
    }
    // 不等背景清理：放掉 JoinHandle 不會中止它，清理在分頁儲存／離開後自行完成，
    // 結果寫進 image_cache/upload_cleanup.log，筆數由 pending_cleanup_count 顯示
    drop(outcome.cleanup);
    Ok(FillDone { report: outcome.report, later: outcome.tag_patch, handle_override })
}

async fn open_tab(browser: &Browser, params: CreateTargetParams) -> Result<Page> {
    timeout(NEW_TAB_TIMEOUT, browser.new_page(params))
        .await
        .context("開啟 Shopify 新增商品分頁逾時")?
        .context("開啟 Shopify 新增商品分頁失敗")
}

/// 第 `index` 張圖（從 1 起算）的替代文字：第 1 張可由 #ALT 欄覆寫
fn alt_for(product: &ListedProduct, seo_in: &crate::models::SeoInputs, index: usize) -> String {
    if index == 1 {
        if let Some(ov) = override_of(product, FIELD_ALT) {
            return ov.to_owned();
        }
    }
    image_alt_text(&product.title, seo_in.image_titles.get(index - 1).and_then(|t| t.as_deref()), index)
}

/// 等自開分頁就緒後填寫（實機測試另行開分頁，結束時自行關閉）
async fn fill_page(
    page: &Page,
    product: &ListedProduct,
    images: &Result<Vec<CachedImage>>,
    config: &CleanupConfig,
    progress: Progress<'_>,
) -> Result<FillOutcome> {
    // 補既有標籤前要確認儲存的商品是這次建的（建立時間晚於這裡；L1 r1 問題 1）
    let started = chrono::Local::now().fixed_offset();
    wait_new_product_page_ready(page, &config.new_product_url).await?;
    progress(step("填寫標題、描述、售價、重量、庫存"));

    let (raw_payload, mut fields) = build_fill_payload(product);
    let seo_in = seo_inputs(product);
    let raw_alts: Vec<String> = match images {
        Ok(imgs) => imgs
            .iter()
            .filter(|img| img.result.is_ok())
            .map(|img| alt_for(product, &seo_in, img.index))
            .collect(),
        Err(_) => vec![],
    };
    // P3 決定 3：送到 Shopify 的文字去掉編號與 Amazon 字樣（本機資料不改）
    let asin = crate::models::asin_from_url(&product.amazon_url);
    let (payload, alts, scrub_note) = scrub_payload::scrub_payload(raw_payload, raw_alts, asin.as_deref());
    fields.extend(scrub_note);
    // 填寫順序（SEO 規格第 6 節）：基本欄位 → 圖片 → SEO 區塊，SEO 失敗不影響前面
    let basic = FillPayload {
        seo_title: None, seo_description: None, handle: None,
        vendor: None, product_type: None, tags: vec![], ..payload.clone()
    };
    let filled: Vec<FieldFillResult> = eval_json(page, &call_js(FILL_JS, &basic)?).await?;
    fields.extend(filled);
    let handle = payload.handle.clone().unwrap_or_else(|| "jp-item".to_owned());
    let upload = match images {
        Ok(images) => Some(images::upload_images(page, images, &handle, &alts, progress).await),
        Err(e) => {
            fields.push(failed_field(images::FIELD, &format!("圖片快取失敗：{:#}", e)));
            None
        }
    };
    // SEO 區塊與廠商/類型/標籤在圖片之後填；JS 失敗也逐欄列出，不擋其他欄位
    progress(step("填寫廠商、類型、標籤與 SEO 區塊"));
    let seo_only = FillPayload {
        title: None, html: None, price: None, weight: None, inventory: None,
        seo_title: payload.seo_title.clone(),
        seo_description: payload.seo_description.clone(),
        handle: payload.handle.clone(),
        vendor: payload.vendor.clone(),
        product_type: payload.product_type.clone(),
        tags: payload.tags.clone(),
        status: None,
    };
    let mut manual_tags = Vec::new();
    match eval_json::<Vec<RawFieldResult>>(page, &call_js(FILL_JS, &seo_only)?).await {
        Ok(seo_fields) => {
            for f in seo_fields {
                manual_tags.extend(f.manual_tags);
                fields.push(FieldFillResult { field: f.field, ok: f.ok, detail: f.detail });
            }
        }
        Err(e) => fields.push(failed_field("SEO", &format!("SEO 區塊填寫失敗：{:#}", e))),
    }
    // P2：每次都盯儲存（要記商品 ID）；既有標籤與使用者確認的類別也在存好後用 Admin API 補
    // P2 r1 質詢 2：頁面狀態沒改成草稿，存好後用 Admin API 改回草稿
    let ensure_draft = !status_set_to_draft(&fields);
    let job = tag_patch::Job { tags: manual_tags, category: seo_in.category.clone(), listed_id: product.id.clone(), ensure_draft };
    let target = tag_patch::Target { handle: handle.clone(), started };
    let tag_patch = Some(tag_patch::spawn(page.clone(), config.new_product_url.clone(), job, target));
    let Some(upload) = upload else {
        return Ok(FillOutcome { report: FillReport { fields }, cleanup: None, tag_patch });
    };
    fields.push(upload.field.clone());
    if let Some(alt) = &upload.alt_field {
        fields.push(alt.clone());
    }
    let (cleanup_field, cleanup) = start_cleanup(page, &upload, config).await;
    fields.extend(cleanup_field);
    Ok(FillOutcome { report: FillReport { fields }, cleanup, tag_patch })
}

/// 記下這次上傳的檔案並在背景盯住分頁；回傳「圖片清理」欄（沒有上傳就不列）
async fn start_cleanup(
    page: &Page,
    upload: &images::UploadOutcome,
    config: &CleanupConfig,
) -> (Option<FieldFillResult>, Option<JoinHandle<Result<CleanupReport>>>) {
    if upload.attempted == 0 {
        return (None, None);
    }
    let mut problems: Vec<String> = upload.id_problem.iter().cloned().collect();
    let mut handle = None;
    if !upload.file_ids.is_empty() {
        match cleanup::register(
            page.clone(),
            config.cache_dir.clone(),
            upload.file_ids.clone(),
            config.new_product_url.clone(),
            config.timing,
        )
        .await
        {
            Ok(h) => handle = Some(h),
            Err(e) => problems.push(format!("無法記錄待清理檔案：{:#}", e)),
        }
    }
    if let Err(e) = admin_api::credentials_from_env() {
        // S3 已接上啟動補清：檔案留在待清理清單，設好環境變數後下次啟動會補清（S2b r1 質詢 4）
        let next = if handle.is_some() { "，設好後下次啟動程式時會補清" } else { "" };
        problems.push(format!("{:#}，這次上傳的圖現在無法自動刪除{}", e, next));
    }
    let field = if problems.is_empty() {
        FieldFillResult {
            field: CLEANUP_FIELD.to_owned(),
            ok: true,
            detail: format!(
                "已記錄 {} 個上傳檔案；存好或按捨棄後，沒被使用的會自動從檔案庫刪除（直接關分頁的，下次啟動程式時才清）",
                upload.file_ids.len()
            ),
        }
    } else {
        failed_field(
            CLEANUP_FIELD,
            &format!("{}；未儲存時，檔案庫裡這次上傳的圖可能需要手動刪除", problems.join("；")),
        )
    };
    (Some(field), handle)
}

#[cfg(test)]
#[path = "web_fill_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "web_fill_s3_tests.rs"]
mod s3_tests;

#[cfg(test)]
#[path = "web_fill_layout_tests.rs"]
mod layout_tests;

#[cfg(test)]
#[path = "web_fill/listing_resend_tests.rs"]
mod listing_resend_tests;
