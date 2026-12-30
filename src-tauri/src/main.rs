#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod category_cmds;
mod dto;
mod opener_cmds;
mod post_cmds;
mod review_cmds;

use dto::{listed_list_json, ButtonLookDto, SnapshotDto};
use serde_json::{json, Value};
use shopify_lister::bridge::{spawn_worker, WorkerCmd, WorkerMsg};
use shopify_lister::db::{
    clear_all_scrape_cache, delete_product, get_all_products, get_cached_rate,
    get_scrape_cache_count, listed_source_sites, open_db, scrape_source_site, upsert_product,
    DB_PATH,
};
use shopify_lister::models::{build_shopify_61_fields_with_seo, calc_total_twd, normalize_amazon_url, ListedProduct};
use shopify_lister::ui_logic::chrome_link::ChromeLink;
use shopify_lister::ui_logic::scrape_guard::{has_unsaved_edits, url_after_cancel, url_changed, ProductSnapshot};
use shopify_lister::ui_logic::scrape_input::url_submit_check;
use shopify_lister::ui_logic::status_bar::{cell_color, classify, display_text, should_show, BAR_CELLS};
use shopify_lister::ui_logic::translate_state::{image_look, running_hint, text_look, ImageProgress, TranslateJob, REVIEW_RGB};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

pub struct AppState {
    pub cmd_tx: Sender<WorkerCmd>,
    /// X／Threads 按鍵啟用條件的快取：網址、圖片清單、狀態列文字沒變就不重查 DB（與舊版相同）
    pub gate_cache: Mutex<Option<post_cmds::GateCache>>,
    /// X／Threads 預覽開啟時讀的設定（填入要用 x_image_max_bytes，渲染要用範本）
    pub post_config: Mutex<Option<shopify_lister::xpost::config::XPostConfig>>,
    /// 審閱頁背景重畫中的工作
    pub rerender: Mutex<Option<shopify_lister::ui_logic::rerender::RerenderJob>>,
    /// 最後一次 9222 Chrome 連線結果（S4 裁示 7：視窗晚開始收訊息時補查）
    pub chrome_link: ChromeLink,
}

fn send(state: &State<'_, AppState>, cmd: WorkerCmd) {
    let _ = state.cmd_tx.send(cmd);
}

/// 啟動時前端要的初始資料（與舊版 ShopifyListerApp::new 相同）
#[tauri::command]
fn initial_state() -> Value {
    let cached = get_cached_rate().map(|(rate, ts)| json!({ "rate": rate, "ts": ts }));
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "cache_count": get_scrape_cache_count(),
        "cached_rate": cached,
        "listed_products": listed_list_json(&get_all_products().unwrap_or_default()),
        "listed_sites": listed_source_sites(),
        "bar_colors": (0..BAR_CELLS).map(|i| { let c = cell_color(i, BAR_CELLS); json!([c.0, c.1, c.2]) }).collect::<Vec<_>>(),
        "review_rgb": [REVIEW_RGB.0, REVIEW_RGB.1, REVIEW_RGB.2],
        "platform_windows": cfg!(windows),
    })
}

/// 介面開始收訊息後補查一次 Chrome 連線結果；還沒連完回 null，之後照常等 connected 事件
#[tauri::command]
fn chrome_link_state(state: State<'_, AppState>) -> Option<Value> {
    state.chrome_link.payload()
}

#[tauri::command]
fn fetch_rate(state: State<'_, AppState>, force_refresh: bool) {
    send(&state, WorkerCmd::FetchRate { force_refresh });
}

#[tauri::command]
fn scrape(state: State<'_, AppState>, url: String, force_refresh: bool) {
    send(&state, WorkerCmd::Scrape { url, force_refresh });
}

#[tauri::command]
fn scrape_resume(state: State<'_, AppState>) {
    send(&state, WorkerCmd::ScrapeResume);
}

#[tauri::command]
fn scrape_abandon(state: State<'_, AppState>) {
    send(&state, WorkerCmd::ScrapeAbandon);
}

/// 網址欄 Enter 檢查（完整 Amazon 商品頁網址才抓）
#[tauri::command]
fn check_url(url: String) -> Value {
    match url_submit_check(&url) {
        Ok(()) => json!({ "ok": true }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// 抓取前檢查：有未存修改、網址已改（判斷在 ui_logic，與舊版相同）
#[tauri::command]
fn scrape_guard_check(
    loaded: Option<SnapshotDto>,
    loaded_url: Option<String>,
    now: SnapshotDto,
    current_url: String,
) -> Value {
    let loaded_snap: Option<ProductSnapshot> = loaded.as_ref().map(ProductSnapshot::from);
    let now_snap = ProductSnapshot::from(&now);
    json!({
        "unsaved": has_unsaved_edits(loaded_snap.as_ref(), &now_snap),
        "url_changed": url_changed(loaded_url.as_deref(), &current_url),
        "url_after_cancel": url_after_cancel(loaded_url.as_deref(), &current_url),
    })
}

#[tauri::command]
fn clear_cache() -> Result<Value, String> {
    let deleted = clear_all_scrape_cache().map_err(|e| format!("{:#}", e))?;
    Ok(json!({ "deleted": deleted, "cache_count": get_scrape_cache_count() }))
}

#[tauri::command]
fn source_site(url: String) -> Option<String> {
    scrape_source_site(&url)
}

/// 翻譯按鍵三態與進度（讀 DB；讀不到當作未翻譯，按鈕仍可按）
#[tauri::command]
fn translate_buttons(url: String, image_urls: Vec<String>, running: Option<String>) -> Value {
    let key = normalize_amazon_url(&url);
    let conn = open_db(Path::new(DB_PATH)).ok();
    let text_done = conn
        .as_ref()
        .and_then(|c| shopify_lister::db::translation_store::text_translation_done(c, &key).ok())
        .unwrap_or(false);
    let images = conn
        .as_ref()
        .and_then(|c| shopify_lister::db::image_text_store::list_images(c, &key, &image_urls).ok())
        .map(|list| ImageProgress {
            stored: list.len(),
            translated: list.iter().filter(|i| i.text_translated).count(),
        })
        .unwrap_or_default();
    let job = match running.as_deref() {
        Some("text") => Some(TranslateJob::Text),
        Some("images") => Some(TranslateJob::Images),
        _ => None,
    };
    json!({
        "text_done": text_done,
        "images_stored": images.stored,
        "images_translated": images.translated,
        "images_all_done": images.all_done(),
        "text_look": ButtonLookDto::from(text_look(job, text_done)),
        "image_look": ButtonLookDto::from(image_look(job, images, image_urls.len())),
        "running_hint": running_hint(job),
    })
}

/// 「🌐 翻譯文字」：文字有使用者修改時要先確認（會覆蓋修改，使用者裁示）。
/// 讀不到 DB、不知道有沒有修改時當成有修改，照樣確認（翻譯規格 P7 裁示 2，不 fail-open）
#[tauri::command]
fn retranslate_needs_confirm(url: String) -> bool {
    shopify_lister::db::translation_store::retranslate_needs_confirm(Path::new(DB_PATH), &normalize_amazon_url(&url))
}

#[tauri::command]
fn start_retranslate(state: State<'_, AppState>, url: String) -> Value {
    send(&state, WorkerCmd::Retranslate { url });
    json!({ "status": "⏳ 正在準備重翻商品文字..." })
}

#[tauri::command]
fn start_image_translate(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    force: bool,
    only: Option<String>,
) -> Value {
    let status = if only.is_some() {
        // 單張重翻的狀態文字由前端帶圖號（「⏳ 正在重翻圖 N...」），這裡不覆蓋
        Value::Null
    } else if force {
        json!("⏳ 正在準備整批重翻圖片文字...")
    } else {
        json!("⏳ 正在準備翻譯圖片文字...")
    };
    send(&state, WorkerCmd::TranslateImages { url, image_urls, force, only });
    json!({ "status": status })
}

/// 售價換算（與舊版相同公式，models::calc_total_twd）
#[tauri::command]
fn pricing(
    price_jpy: f64,
    rate: f64,
    multiplier: f64,
    weight_kg: f64,
    forwarding_fee_twd: f64,
    domestic_shipping_twd: f64,
) -> Value {
    json!({
        "base_twd": price_jpy * rate * multiplier,
        "jpy_twd": price_jpy * rate,
        "sea_freight_twd": weight_kg * 170.0,
        "total_twd": calc_total_twd(price_jpy, rate, multiplier, weight_kg, forwarding_fee_twd, domestic_shipping_twd),
    })
}

/// Shopify 61 欄預填／編輯總覽
#[tauri::command]
#[allow(clippy::too_many_arguments)] // 參數就是前端傳來的欄位，與 models::build_shopify_61_fields_with_seo 同理
fn fields61(
    title: String,
    description: String,
    total_twd: f64,
    weight_kg: f64,
    image_urls: Vec<String>,
    amazon_url: String,
    overrides: BTreeMap<usize, String>,
    listed_id: Option<String>,
) -> Value {
    // SEO 翻譯產出＋圖片標題譯文（與 CSV、網頁填寫同一份，alt 預覽一致）
    let conn = open_db(Path::new(DB_PATH));
    let seo = conn
        .as_ref()
        .map(|c| shopify_lister::db::product_seo_store::seo_inputs(c, &amazon_url, &image_urls))
        .unwrap_or_default();
    // 編輯已上架商品：#01 顯示存下來的網址代碼（與重新上架一致）
    let stored = match (&conn, &listed_id) {
        (Ok(c), Some(id)) => shopify_lister::db::listed_handle_store::listed_handle(c, id).ok().flatten(),
        _ => None,
    };
    // 使用者自己沒覆寫 #01、是套用存下的網址代碼：狀態顯示自動帶入，不出現「還原」（還原也改不掉）
    let stored_applied = stored.is_some() && overrides.get(&1).is_none_or(|v| v.trim().is_empty());
    let overrides = shopify_lister::db::listed_handle_store::overrides_with_stored_handle(&overrides, stored.as_deref());
    let rows = build_shopify_61_fields_with_seo(&title, &description, total_twd, weight_kg, &image_urls, &amazon_url, &overrides, &seo);
    let from_store = |index: usize| stored_applied && index == 1;
    // P1：#04 廠商的選項、套用規則、擋下／提醒（和建立、匯出 CSV 同一份規則；店名用本機存的）
    let vendor_value = rows.iter().find(|r| r.index == 4).map(|r| r.value.clone()).unwrap_or_default();
    let review = shopify_lister::shopify::vendor_review(&vendor_value, overrides.contains_key(&4), &description, &seo);
    // P2：#05 類別選擇器（顯示完整路徑；值只能從選擇器選）
    let category = category_cmds::category_view(&amazon_url);
    json!({
        "vendor": {
            "choices": review.decision.choices.iter().map(|c| json!({ "label": c.label, "value": c.value })).collect::<Vec<_>>(),
            "rule": review.decision.rule.label(),
            "auto": review.decision.value,
            "needs_confirm": review.decision.rule == shopify_lister::vendor::Rule::NeedsConfirm && !review.overridden,
            "blocks": review.check.blocks,
            "warnings": review.check.warnings,
            "suggest": review.check.suggest,
        },
        "category": category,
        "rows": rows.iter().map(|r| json!({
            "index": r.index,
            "group": r.group,
            "field_name": r.field_name,
            "default_value": r.default_value,
            "value": r.value,
            "is_custom": r.is_custom && !from_store(r.index),
            "is_overridden": r.is_overridden && !from_store(r.index),
        })).collect::<Vec<_>>(),
        "populated": rows.iter().filter(|r| !r.value.is_empty()).count(),
    })
}

/// 翻譯產出的 SEO（標題自動帶入用）；沒有產出回 null
#[tauri::command]
fn product_seo(url: String) -> Value {
    let seo = open_db(Path::new(DB_PATH)).ok().and_then(|conn| {
        shopify_lister::db::product_seo_store::load_product_seo(&conn, &normalize_amazon_url(&url))
            .ok()
            .flatten()
    });
    match seo {
        Some(s) => json!({ "title_zh": s.title_zh, "seo_title": s.seo_title,
            "seo_description": s.seo_description, "handle_keywords": s.handle_keywords, "tags": s.tags }),
        None => Value::Null,
    }
}

/// 訪客分析分頁資料（SEO-5）：報表連結分區＋API 未啟用說明；設定檔讀不到就回錯誤原因
#[tauri::command]
fn analytics_data() -> Value {
    match shopify_lister::shopify::store_config() {
        Ok(config) => json!({
            "ok": true,
            "store_handle": config.store_handle,
            "ga4_configured": config.ga4_property_id.chars().all(|c| c.is_ascii_digit())
                && !config.ga4_property_id.is_empty(),
            "sections": shopify_lister::analytics::report_sections(&config),
            "api_note": shopify_lister::analytics::API_ACCESS_NOTE,
        }),
        Err(e) => json!({ "ok": false, "error": format!("{:#}", e) }),
    }
}

/// 在 9222 Chrome 開報表連結（只准三個官方後台，見 analytics::open_link_allowed）
#[tauri::command]
fn open_analytics_link(state: State<'_, AppState>, url: String) -> Value {
    let config = match shopify_lister::shopify::store_config() {
        Ok(c) => c,
        Err(e) => return json!({ "ok": false, "error": format!("{:#}", e) }),
    };
    if !shopify_lister::analytics::open_link_allowed(&url, &config.store_handle) {
        return json!({ "ok": false, "error": "這個連結不在允許開啟的報表清單內" });
    }
    send(&state, WorkerCmd::OpenAnalyticsLink { url });
    json!({ "ok": true })
}

/// 團購文 UTM 連結產生（只產生連結，不發佈）
#[tauri::command]
fn utm_link(target: String, source: String, campaign: String, content: String) -> Value {
    let config = match shopify_lister::shopify::store_config() {
        Ok(c) => c,
        Err(e) => return json!({ "ok": false, "error": format!("{:#}", e) }),
    };
    match shopify_lister::analytics::utm_link(&config, &target, &source, "", &campaign, &content) {
        Ok(url) => json!({ "ok": true, "url": url }),
        Err(e) => json!({ "ok": false, "error": format!("{:#}", e) }),
    }
}

#[tauri::command]
fn create_shopify(state: State<'_, AppState>, product: ListedProduct) {
    send(&state, WorkerCmd::CreateShopify { product });
}

#[tauri::command]
fn export_csv(state: State<'_, AppState>, product: ListedProduct) {
    send(&state, WorkerCmd::ExportCsv { product });
}

#[tauri::command]
fn relist_shopify(state: State<'_, AppState>, product: ListedProduct) {
    send(&state, WorkerCmd::RelistShopify { product });
}

/// 重新上架第一步（只讀）：用網址代碼找商店裡的草稿，給確認框顯示
#[tauri::command]
async fn relist_lookup(product: ListedProduct) -> Value {
    match shopify_lister::shopify::relist_lookup(&product).await {
        Ok(p) => json!({ "ok": true, "gid": p.gid, "title": p.title, "handle": p.handle, "status": p.status }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// 重新上架第二步（使用者按確定後）：草稿改回上架中
#[tauri::command]
async fn relist_activate(id: String, handle: String, gid: String) -> Value {
    match shopify_lister::shopify::relist_activate(&id, &handle, &gid).await {
        Ok(msg) => json!({
            "ok": true, "message": msg,
            "listed_products": listed_list_json(&get_all_products().unwrap_or_default()),
            "listed_sites": listed_source_sites(),
        }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

#[tauri::command]
fn delete_listed(id: String) -> Value {
    let _ = delete_product(&id);
    json!({
        "listed_products": listed_list_json(&get_all_products().unwrap_or_default()),
        "listed_sites": listed_source_sites(),
    })
}

/// 狀態列分類與顯示文字（uv 式標示，ui_logic::status_bar）
#[tauri::command]
fn status_view(text: String) -> Value {
    let level = classify(&text);
    json!({
        "level": level.tag(),
        "display": display_text(&text),
        "show": should_show(&text),
    })
}

/// 點左邊上架用的圖：開大圖視窗（裁示 52）
#[tauri::command]
async fn open_image_viewer(app: AppHandle, path: String, title: String) -> Result<(), String> {
    let label = format!(
        "viewer-{}",
        path.bytes().fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(u64::from(b)))
    );
    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.set_focus();
        return Ok(());
    }
    let url = format!(
        "viewer.html?path={}&title={}",
        urlencoding(&path),
        urlencoding(&title)
    );
    tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App(url.into()))
        .title(&title)
        .inner_size(700.0, 700.0)
        .position(60.0, 40.0)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn urlencoding(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// 背景工作回報 → Tauri event。Created／Relisted 成功先存 DB（與舊版相同，不靠前端），
/// 再把最新已上架清單一起送給前端。
fn forward_worker_msgs(app: AppHandle, msg_rx: std::sync::mpsc::Receiver<WorkerMsg>) {
    std::thread::spawn(move || {
        while let Ok(msg) = msg_rx.recv() {
            let payload = match msg {
                WorkerMsg::Connected(ok, text) => {
                    app.state::<AppState>().chrome_link.remember(ok, &text);
                    json!({ "type": "connected", "ok": ok, "text": text })
                }
                WorkerMsg::RateFetched(Ok((rate, from_cache))) => {
                    json!({ "type": "rate", "ok": true, "rate": rate, "from_cache": from_cache })
                }
                WorkerMsg::RateFetched(Err(e)) => json!({ "type": "rate", "ok": false, "error": e }),
                WorkerMsg::Status(text) => json!({ "type": "status", "text": text }),
                WorkerMsg::FillDiscarded { listed_id, status } => fill_discarded_payload(&listed_id, &status),
                WorkerMsg::Scraped { res, cache_count } => match res {
                    Ok((p, cached_at, notes)) => json!({
                        "type": "scraped", "ok": true, "cache_count": cache_count,
                        "product": {
                            "title": p.title, "price_jpy": p.price_jpy,
                            "description_text": p.description_text, "weight_kg": p.weight_kg,
                            "image_urls": p.image_urls,
                        },
                        "cached_at": cached_at, "notes": notes,
                    }),
                    Err(e) => json!({ "type": "scraped", "ok": false, "cache_count": cache_count, "error": e }),
                },
                WorkerMsg::ScrapePaused(message) => json!({ "type": "scrape_paused", "message": message }),
                WorkerMsg::ScrapeAbandoned => json!({ "type": "scrape_abandoned" }),
                WorkerMsg::Created(res) => created_payload("created", res),
                WorkerMsg::CsvExported(res) => created_payload("csv_exported", res),
                WorkerMsg::Relisted(res) => created_payload("relisted", res),
                WorkerMsg::PendingCleanup(Ok(count)) => {
                    json!({ "type": "pending_cleanup", "ok": true, "count": count })
                }
                WorkerMsg::PendingCleanup(Err(e)) => {
                    json!({ "type": "pending_cleanup", "ok": false, "error": e })
                }
                WorkerMsg::FillProgress(p) => {
                    json!({ "type": "fill_progress", "step": p.step, "done": p.done, "total": p.total })
                }
                WorkerMsg::Translated(res) => {
                    // 舊版：status_text = res.unwrap_or_else(|e| e)，成功失敗都是狀態列文字
                    json!({ "type": "translated", "ok": res.is_ok(), "text": res.unwrap_or_else(|e| e) })
                }
                WorkerMsg::XFilled { product_key, res } => json!({
                    "type": "x_filled", "product_key": product_key,
                    "ok": res.is_ok(), "text": res.unwrap_or_else(|e| e),
                }),
                WorkerMsg::ThreadsFilled { product_key, res } => json!({
                    "type": "threads_filled", "product_key": product_key,
                    "ok": res.is_ok(), "text": res.unwrap_or_else(|e| e),
                }),
                WorkerMsg::OpenerGenerated { product_key, res } => opener_payload(product_key, res),
            };
            let _ = app.emit("worker-msg", payload);
        }
    });
}

/// 按鈕產生開場白的結果：寫成時帶開場白，前端換掉欄位；其他情況只有狀態列文字（裁示 72）
fn opener_payload(product_key: String, res: Result<shopify_lister::translate::opener::OpenerOutcome, String>) -> Value {
    use shopify_lister::translate::opener::OpenerOutcome;
    let (text, status) = match res {
        Ok(OpenerOutcome::Saved(t)) => (Some(t), "✍️ 已寫好開場白".to_owned()),
        Ok(OpenerOutcome::NoInput) => (None, "⚠️ 這件商品還沒有譯好的特色與規格，寫不了開場白".to_owned()),
        Ok(other) => (None, other.note().unwrap_or_else(|| "ℹ️ 開場白沒有變".to_owned())),
        Err(e) => (None, format!("⚠️ 開場白沒寫成：{}", e.trim_start_matches(['❌', ' ']))),
    };
    json!({ "type": "opener_generated", "product_key": product_key, "ok": text.is_some(), "text": text, "status": status })
}

/// P7l：使用者在新增商品頁按了「捨棄」：刪掉這次「建立」寫的本機已上架紀錄（有商品 ID 的不刪），清單跟著更新
fn fill_discarded_payload(listed_id: &str, status: &str) -> Value {
    let removed = shopify_lister::db::open_db(std::path::Path::new(shopify_lister::db::DB_PATH))
        .and_then(|conn| shopify_lister::db::category_store::delete_unsaved_listed(&conn, listed_id));
    let note = match removed {
        Ok(true) => "已移除這次填寫的本機已上架紀錄（沒有儲存到商店）".to_owned(),
        Ok(false) => "本機沒有要移除的紀錄".to_owned(),
        Err(e) => format!("⚠️ 本機已上架紀錄沒移除成功（{:#}），可到「已上架商品」手動刪除", e),
    };
    json!({
        "type": "fill_discarded",
        "text": format!("{}；{}", status, note),
        "listed_products": listed_list_json(&get_all_products().unwrap_or_default()),
        "listed_sites": listed_source_sites(),
    })
}

fn created_payload(kind: &str, res: Result<(ListedProduct, String), String>) -> Value {
    match res {
        Ok((saved, msg)) => {
            let _ = upsert_product(&saved);
            // 記下網址代碼，之後「重新上架」用同一個（已存過不換）
            let msg = match shopify_lister::shopify::remember_listed_handle(&saved) {
                Ok(_) => msg,
                Err(e) => format!("{}　⚠️ 網址代碼沒存成功（重新上架前請先確認）：{:#}", msg, e),
            };
            json!({
                "type": kind, "ok": true,
                "product": dto::listed_json(&saved),
                "message": msg,
                "listed_products": listed_list_json(&get_all_products().unwrap_or_default()),
                "listed_sites": listed_source_sites(),
            })
        }
        Err(e) => json!({ "type": kind, "ok": false, "error": e }),
    }
}

fn main() {
    let (cmd_tx, cmd_rx) = channel::<WorkerCmd>();
    let (msg_tx, msg_rx) = channel::<WorkerMsg>();

    tauri::Builder::default()
        .manage(AppState {
            cmd_tx,
            gate_cache: Mutex::new(None),
            post_config: Mutex::new(None),
            rerender: Mutex::new(None),
            chrome_link: ChromeLink::default(),
        })
        .setup(move |app| {
            // 本機圖片（原圖／換字圖／上傳圖）都在工作目錄的 image_store/（舊資料在 image_cache/）：
            // asset protocol 只開放這兩個資料夾
            if let Ok(cwd) = std::env::current_dir() {
                let scope = app.asset_protocol_scope();
                let _ = scope.allow_directory(cwd.join("image_store"), true);
                let _ = scope.allow_directory(cwd.join("image_cache"), true);
            }
            spawn_worker(cmd_rx, msg_tx);
            forward_worker_msgs(app.handle().clone(), msg_rx);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            initial_state,
            chrome_link_state,
            fetch_rate,
            scrape,
            scrape_resume,
            scrape_abandon,
            check_url,
            scrape_guard_check,
            clear_cache,
            source_site,
            translate_buttons,
            retranslate_needs_confirm,
            start_retranslate,
            start_image_translate,
            pricing,
            fields61,
            product_seo,
            analytics_data,
            open_analytics_link,
            utm_link,
            create_shopify,
            export_csv,
            relist_shopify,
            relist_lookup,
            relist_activate,
            delete_listed,
            status_view,
            open_image_viewer,
            review_cmds::review_load,
            review_cmds::review_edit_text,
            review_cmds::review_edit_block,
            review_cmds::review_include,
            review_cmds::review_accept,
            review_cmds::review_keep_original,
            review_cmds::review_use_original,
            review_cmds::review_cancel_upload,
            review_cmds::review_upload,
            review_cmds::review_pick_upload,
            review_cmds::review_submit,
            review_cmds::approved_description,
            review_cmds::review_rerender,
            review_cmds::copy_image,
            post_cmds::post_gate,
            post_cmds::xpost_open,
            post_cmds::xpost_render,
            post_cmds::xpost_evaluate,
            post_cmds::xpost_cycle_price,
            post_cmds::xpost_toggle_shipping,
            post_cmds::xpost_toggle_image,
            post_cmds::xpost_confirm,
            post_cmds::xpost_prior,
            post_cmds::fill_x,
            post_cmds::threads_open,
            post_cmds::threads_render,
            post_cmds::threads_check,
            category_cmds::category_search,
            category_cmds::category_suggest,
            category_cmds::category_set,
            opener_cmds::opener_save,
            opener_cmds::opener_generate,
            opener_cmds::opener_shop_preview,
            post_cmds::threads_confirm,
            post_cmds::fill_threads,
            post_cmds::post_filled_status,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
