//! 「填入 X 發文」／「填入 Threads 發文」的 commands：啟用條件、預覽產生、選項按鍵、確認與填入。
//! 與舊 egui 預覽視窗相同：同一份商品資料、同一份 PostInput／範本、同一套啟用條件；
//! 填入只填不發佈，確認框送出的是按下填入鍵當下的快照。

use shopify_lister::bridge::WorkerCmd;
use crate::dto::abs_path;
use crate::AppState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use shopify_lister::db::image_text_store::{list_images, load_blocks};
use shopify_lister::db::translation_store::{load_sections, SectionRow};
use shopify_lister::db::x_posts_store::{duplicate_notice, prior_fills, PriorFills};
use shopify_lister::db::listed_handle_store::handle_for_product_key;
use shopify_lister::db::{open_db, DB_PATH};
use shopify_lister::shopify::store_config;
use shopify_lister::models::normalize_amazon_url;
use shopify_lister::ui_logic::xpost_logic::{
    confirm_message, dispatch_fill, dispatch_threads_fill, filled_status, threads_confirm_message,
    PendingFill, ThreadsPendingFill,
};
use shopify_lister::xpost::config::XPostConfig;
use shopify_lister::xpost::extras::{
    cycle_price, price_button_label, shipping_disabled_reason, shipping_enabled, toggle_shipping,
    PriceTerms, Shipping, Term, SHIPPING_ITEMS,
};
use shopify_lister::xpost::gate::{
    button_gate, candidate_images, default_selection, fill_blockers, fill_image_count_blocker, toggle, Candidates, ImageSource,
};
use shopify_lister::xpost::prefill::prefill;
use shopify_lister::xpost::template::{evaluate, finalize, render, PostInput};
use shopify_lister::xpost::threads::{link_count, threads_len, THREADS_LIMIT, THREADS_MAX_IMAGES, THREADS_MAX_LINKS};
use shopify_lister::xpost::threads_fill::{links_over, over_limit};
use shopify_lister::xpost::threads_link::{product_url, split_threads_with_link, NO_LINK_NOTICE};
use std::path::{Path, PathBuf};
use tauri::State;

/// 按鍵啟用條件的快取：網址、圖片清單、狀態列文字沒變就不重查 DB
pub struct GateCache {
    key: (String, Vec<String>, String),
    result: Result<(), String>,
}

fn db_dir() -> PathBuf {
    Path::new(DB_PATH)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 從 DB 讀這件商品的譯文段落與翻譯好的圖
fn load_product(url: &str, image_urls: &[String]) -> anyhow::Result<(Vec<SectionRow>, Candidates)> {
    let conn = open_db(Path::new(DB_PATH))?;
    let key = normalize_amazon_url(url);
    let sections = load_sections(&conn, &key)?;
    let stored = list_images(&conn, &key, image_urls)?;
    let blocks = load_blocks(&conn, &stored)?;
    Ok((sections, candidate_images(&stored, &blocks)))
}

fn load_prior(product_key: &str) -> Result<Option<PriorFills>, String> {
    open_db(Path::new(DB_PATH))
        .and_then(|conn| prior_fills(&conn, product_key))
        .map_err(|e| format!("讀取 X 填入紀錄失敗：{e:#}"))
}

fn section_text(sections: &[SectionRow], name: &str) -> String {
    sections.iter().find(|s| s.section == name).map(|s| s.effective().to_owned()).unwrap_or_default()
}

/// X／Threads 按鍵啟用條件（全部譯文 approved＋有翻譯好的圖）；不能按時回傳原因
#[tauri::command]
pub fn post_gate(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    status_text: String,
) -> Value {
    let key = (url.clone(), image_urls.clone(), status_text);
    if let Ok(cache) = state.gate_cache.lock() {
        if let Some(c) = cache.as_ref().filter(|c| c.key == key) {
            return gate_json(&c.result);
        }
    }
    let result = load_product(&url, &image_urls)
        .map_err(|e| format!("讀取商品資料失敗：{e:#}"))
        .and_then(|(sections, candidates)| button_gate(&sections, &candidates));
    if let Ok(mut cache) = state.gate_cache.lock() {
        *cache = Some(GateCache { key, result: result.clone() });
    }
    gate_json(&result)
}

fn gate_json(result: &Result<(), String>) -> Value {
    match result {
        Ok(()) => json!({ "ok": true }),
        Err(reason) => json!({ "ok": false, "reason": reason }),
    }
}

/// 預覽欄位（PostInput 的 JSON 形狀；price_terms：0 未選、1 含、2 不含）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostInputDto {
    pub emoji: String,
    pub title_spec: String,
    pub name: String,
    pub price_twd: String,
    pub features: String,
    pub specs: String,
    pub image_text: String,
    pub scenario: String,
    /// 開場白（裁示 72）；舊前端沒帶時當空白
    #[serde(default)]
    pub opener: String,
    pub price_terms: [i32; 4],
    pub shipping: [bool; 3],
}

fn term_of(n: i32) -> Term {
    match n {
        1 => Term::Include,
        2 => Term::Exclude,
        _ => Term::Unset,
    }
}

fn term_num(t: Term) -> i32 {
    match t {
        Term::Unset => 0,
        Term::Include => 1,
        Term::Exclude => 2,
    }
}

impl From<&PostInputDto> for PostInput {
    fn from(d: &PostInputDto) -> Self {
        PostInput {
            emoji: d.emoji.clone(),
            title_spec: d.title_spec.clone(),
            name: d.name.clone(),
            price_twd: d.price_twd.clone(),
            features: d.features.clone(),
            specs: d.specs.clone(),
            image_text: d.image_text.clone(),
            scenario: d.scenario.clone(),
            opener: d.opener.clone(),
            price_terms: d.price_terms.map(term_of),
            shipping: d.shipping,
        }
    }
}

impl From<&PostInput> for PostInputDto {
    fn from(i: &PostInput) -> Self {
        Self {
            emoji: i.emoji.clone(),
            title_spec: i.title_spec.clone(),
            name: i.name.clone(),
            price_twd: i.price_twd.clone(),
            features: i.features.clone(),
            specs: i.specs.clone(),
            image_text: i.image_text.clone(),
            scenario: i.scenario.clone(),
            opener: i.opener.clone(),
            price_terms: i.price_terms.map(term_num),
            shipping: i.shipping,
        }
    }
}

/// 開預覽時讀設定並記住（渲染、檢查、填入都用同一份，與舊版相同）
fn open_config(state: &State<'_, AppState>) -> Result<XPostConfig, String> {
    let config = XPostConfig::load_or_create(&db_dir()).map_err(|e| format!("讀取 X 發文設定檔失敗：{e:#}"))?;
    if let Ok(mut slot) = state.post_config.lock() {
        *slot = Some(config.clone());
    }
    Ok(config)
}

fn current_config(state: &State<'_, AppState>) -> Result<XPostConfig, String> {
    if let Ok(slot) = state.post_config.lock() {
        if let Some(c) = slot.as_ref() {
            return Ok(c.clone());
        }
    }
    open_config(state)
}

/// 欄位預設：emoji、譯文段落，加上編輯畫面的商品名稱與售價（裁示 68）
/// 預覽欄位的初值，加上開場白的按鈕狀態（裁示 72：預填存好的開場白，X 與 Threads 共用）
fn initial_input(config: &XPostConfig, sections: &[SectionRow], title: &str, total_twd: f64, product_key: &str) -> (PostInput, Value) {
    let (opener, opener_state) = crate::opener_cmds::opener_for(product_key);
    let base = PostInput {
        emoji: config.default_emoji.clone(),
        features: section_text(sections, "features"),
        specs: section_text(sections, "specs"),
        image_text: section_text(sections, "image_text"),
        opener,
        ..PostInput::default()
    };
    (prefill(&base, title, total_twd), opener_state)
}

fn images_json(images: &[shopify_lister::xpost::gate::PostImage]) -> Value {
    json!(images
        .iter()
        .map(|i| json!({
            "idx": i.idx,
            "path": i.path,
            "abs_path": abs_path(&i.path),
            "source_label": i.source.label(),
            "photo": i.source == ImageSource::Photo,
        }))
        .collect::<Vec<_>>())
}

/// 開 X 預覽：欄位預設（含商品名稱、售價）、預覽、附圖（預設勾前 N 張）、重複提醒
#[tauri::command]
pub fn xpost_open(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    title: String,
    total_twd: f64,
) -> Value {
    let opened = (|| -> Result<Value, String> {
        let config = open_config(&state)?;
        let (sections, candidates) =
            load_product(&url, &image_urls).map_err(|e| format!("讀取商品資料失敗：{e:#}"))?;
        button_gate(&sections, &candidates)?;
        let Candidates { images, stale_notes } = candidates;
        let product_key = normalize_amazon_url(&url);
        let (input, opener_state) = initial_input(&config, &sections, &title, total_twd, &product_key);
        let preview = render(&input, &config);
        let selected = default_selection(&images, config.x_max_images);
        let prior = load_prior(&product_key)?;
        Ok(json!({
            "opener": opener_state,
            "product_key": product_key,
            "x_max_images": config.x_max_images,
            "x_image_max_bytes": config.x_image_max_bytes,
            "input": PostInputDto::from(&input),
            "preview": preview,
            "images": images_json(&images),
            "selected": selected,
            "stale_notes": stale_notes,
            "prior_notice": prior.as_ref().map(duplicate_notice),
        }))
    })();
    match opened {
        Ok(v) => json!({ "ok": true, "data": v }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// 依欄位重新產生預覽
#[tauri::command]
pub fn xpost_render(state: State<'_, AppState>, input: PostInputDto) -> Result<Value, String> {
    let config = current_config(&state)?;
    Ok(json!({ "preview": render(&PostInput::from(&input), &config) }))
}

/// 預覽檢查：加權字數、提醒、擋下原因、選項按鍵狀態
#[tauri::command]
pub fn xpost_evaluate(
    state: State<'_, AppState>,
    input: PostInputDto,
    preview: String,
    selected_count: usize,
) -> Result<Value, String> {
    let config = current_config(&state)?;
    let post_input = PostInput::from(&input);
    let final_text = finalize(&preview);
    let eval = evaluate(&final_text, &post_input, &config);
    let blockers = fill_blockers(&eval, selected_count);
    Ok(json!({
        "weighted": eval.weighted,
        "limit": eval.limit,
        "over_limit": eval.over_limit(),
        "notes": eval.notes,
        "blockers": blockers,
        "price_options": price_options_json(&post_input),
        "shipping_options": shipping_options_json(&post_input),
    }))
}

/// 價格說明 4 鍵的狀態（X 與 Threads 預覽共用；Threads 規格 T2）
fn price_options_json(post_input: &PostInput) -> Value {
    json!((0..post_input.price_terms.len()).map(|i| json!({
        "label": price_button_label(i, post_input.price_terms[i]),
        "state": term_num(post_input.price_terms[i]),
    })).collect::<Vec<_>>())
}

/// 寄送方式 3 鍵的狀態（X 與 Threads 預覽共用；Threads 規格 T2）
fn shipping_options_json(post_input: &PostInput) -> Value {
    let enabled = shipping_enabled(&post_input.shipping, &post_input.price_terms);
    json!(SHIPPING_ITEMS.iter().enumerate().map(|(i, (name, _))| json!({
        "name": name,
        "label": if post_input.shipping[i] { format!("✔ {name}") } else { format!("＋ {name}") },
        "on": post_input.shipping[i],
        "enabled": enabled[i],
        "reason": shipping_disabled_reason(i, &post_input.price_terms),
    })).collect::<Vec<_>>())
}

/// 價格鍵切換（未選 → 含 → 不含，含寄送連動）
#[tauri::command]
pub fn xpost_cycle_price(input: PostInputDto, idx: usize) -> Value {
    let mut post_input = PostInput::from(&input);
    let (terms, shipping): (PriceTerms, Shipping) =
        cycle_price(&post_input.price_terms, &post_input.shipping, idx);
    post_input.price_terms = terms;
    post_input.shipping = shipping;
    json!({ "input": PostInputDto::from(&post_input) })
}

/// 寄送鍵切換（加入／移除）
#[tauri::command]
pub fn xpost_toggle_shipping(input: PostInputDto, idx: usize) -> Value {
    let mut post_input = PostInput::from(&input);
    post_input.shipping = toggle_shipping(&post_input.shipping, &post_input.price_terms, idx);
    json!({ "input": PostInputDto::from(&post_input) })
}

/// 附圖勾選切換（超過上限擋下並回報原因）
#[tauri::command]
pub fn xpost_toggle_image(selected: Vec<bool>, idx: usize, max: usize) -> Value {
    match toggle(&selected, idx, max) {
        Ok(next) => json!({ "ok": true, "selected": next }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// 按「填入 X 分頁」：產生確認快照與確認訊息（確認框開著時預覽停用，由前端處理）
#[tauri::command]
pub fn xpost_confirm(product_key: String, preview: String, images: Vec<String>) -> Value {
    let pending = PendingFill { text: finalize(&preview), images };
    let prior = load_prior(&product_key).ok().flatten();
    json!({
        "text": pending.text,
        "images": pending.images,
        "message": confirm_message(&pending, prior.as_ref()),
    })
}

/// 填入成功後重讀重複提醒
#[tauri::command]
pub fn xpost_prior(product_key: String) -> Value {
    match load_prior(&product_key) {
        Ok(prior) => json!({ "ok": true, "prior_notice": prior.as_ref().map(duplicate_notice) }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// 確認後送出填入指令（防重複由前端的 filling 狀態處理，與舊版相同）
#[tauri::command]
pub fn fill_x(
    state: State<'_, AppState>,
    product_key: String,
    text: String,
    images: Vec<String>,
    max_image_bytes: u64,
) -> Value {
    let cmd = WorkerCmd::FillXPost { product_key, text, images, max_image_bytes };
    let (filling, status) = dispatch_fill(&state.cmd_tx, cmd);
    json!({ "filling": filling, "status": status })
}

/// 開 Threads 預覽：同一份範本切成每則 500 字的串文，附圖只放第一則、最多 20 張
#[tauri::command]
pub fn threads_open(
    state: State<'_, AppState>,
    url: String,
    image_urls: Vec<String>,
    title: String,
    total_twd: f64,
) -> Value {
    let opened = (|| -> Result<Value, String> {
        let config = open_config(&state)?;
        let (sections, candidates) =
            load_product(&url, &image_urls).map_err(|e| format!("讀取商品資料失敗：{e:#}"))?;
        button_gate(&sections, &candidates)?;
        // P40：跟 X 一樣列出全部候選、給勾選框；原圖預設不勾，勾選上限 THREADS_MAX_IMAGES
        let images = candidates.images;
        let selected = default_selection(&images, THREADS_MAX_IMAGES);
        let product_key = normalize_amazon_url(&url);
        let (input, opener_state) = initial_input(&config, &sections, &title, total_twd, &product_key);
        let (product_link, link_notice) = threads_product_link(&product_key);
        let chunks = split_threads_with_link(&render(&input, &config), product_link.as_deref());
        Ok(json!({
            "opener": opener_state,
            "product_link": product_link,
            "link_notice": link_notice,
            "product_key": product_key,
            "x_image_max_bytes": config.x_image_max_bytes,
            "input": PostInputDto::from(&input),
            "chunks": chunks_json(&chunks),
            "links_over_index": links_over(&chunks),
            "price_options": price_options_json(&input),
            "shipping_options": shipping_options_json(&input),
            "images": images_json(&images),
            "selected": selected,
            "limits": {
                "limit": THREADS_LIMIT,
                "max_images": THREADS_MAX_IMAGES,
                "max_links": THREADS_MAX_LINKS,
            },
        }))
    })();
    match opened {
        Ok(v) => json!({ "ok": true, "data": v }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// 這件商品的 Shopify 商品網址（裁示 70）：本機存的網址代碼＋商店前台網址。
/// 沒有代碼回提醒；讀不到資料庫或商店設定時也不加連結，提醒裡附原因。
fn threads_product_link(product_key: &str) -> (Option<String>, Option<String>) {
    let found = open_db(Path::new(DB_PATH))
        .and_then(|conn| handle_for_product_key(&conn, product_key))
        .and_then(|h| {
            let Some(h) = h else { return Ok(None) };
            // 前台網址：跟 analytics.rs 一樣由設定檔的商店代號推出（未來換自訂網域要改這裡）
            let base = format!("https://{}.myshopify.com", store_config()?.store_handle);
            Ok(product_url(&base, &h))
        });
    match found {
        Ok(Some(link)) => (Some(link), None),
        Ok(None) => (None, Some(NO_LINK_NOTICE.to_owned())),
        Err(e) => (None, Some(format!("{NO_LINK_NOTICE}（讀取商品網址失敗：{e:#}）"))),
    }
}

fn chunks_json(chunks: &[String]) -> Value {
    json!(chunks
        .iter()
        .map(|c| json!({ "text": c, "len": threads_len(c), "links": link_count(c) }))
        .collect::<Vec<_>>())
}

/// 欄位變動：重新產生串文
#[tauri::command]
pub fn threads_render(
    state: State<'_, AppState>,
    input: PostInputDto,
    product_link: Option<String>,
) -> Result<Value, String> {
    let config = current_config(&state)?;
    let post_input = PostInput::from(&input);
    // 開預覽時查好的商品網址（裁示 70），重新產生串文沿用
    let chunks = split_threads_with_link(&render(&post_input, &config), product_link.as_deref());
    Ok(json!({
        "chunks": chunks_json(&chunks),
        "over_index": over_limit(&chunks),
        "links_over_index": links_over(&chunks),
        "price_options": price_options_json(&post_input),
        "shipping_options": shipping_options_json(&post_input),
    }))
}

/// 手改串文後檢查每則字數與連結數（任一則超標就擋下填入）
#[tauri::command]
pub fn threads_check(chunks: Vec<String>) -> Value {
    json!({
        "chunks": chunks_json(&chunks),
        "over_index": over_limit(&chunks),
        "links_over_index": links_over(&chunks),
    })
}

/// 按「填入 Threads 分頁」：產生確認訊息
#[tauri::command]
pub fn threads_confirm(chunks: Vec<String>, images: Vec<String>) -> Value {
    // 最後一道防線：手改串文若又留下適用情境提示行，確認時整行刪掉
    let chunks = chunks.iter().map(|c| finalize(c)).collect();
    let pending = ThreadsPendingFill { chunks, images };
    json!({ "message": threads_confirm_message(&pending) })
}

/// 確認後送出填入指令
#[tauri::command]
pub fn fill_threads(
    state: State<'_, AppState>,
    product_key: String,
    chunks: Vec<String>,
    images: Vec<String>,
    max_image_bytes: u64,
) -> Value {
    // P40：勾選框之外的最後一道防線，0 張或超過上限都不送出（P47 抽成 gate 純函式補測試）
    if let Some(why) = fill_image_count_blocker(images.len(), THREADS_MAX_IMAGES) {
        return json!({ "filling": false, "status": format!("❌ {why}") });
    }
    // 與 threads_confirm 同一道防線：實際填入的文字也先整理，提示行不進發文框
    let chunks: Vec<String> = chunks.iter().map(|c| finalize(c)).collect();
    // P49：按鈕停用之外的最後一道防線，任一則超過 5 個連結不送出
    if let Some(i) = links_over(&chunks) {
        return json!({
            "filling": false,
            "status": format!("❌ 第 {} 則超過 {THREADS_MAX_LINKS} 個連結，請刪減後再填入", i + 1),
        });
    }
    let cmd = WorkerCmd::FillThreadsPost { product_key, chunks, images, max_image_bytes };
    let (filling, status) = dispatch_threads_fill(&state.cmd_tx, cmd);
    json!({ "filling": filling, "status": status })
}

/// 填入結束的狀態列文字（換了商品時註明是哪件，與舊版相同）
#[tauri::command]
pub fn post_filled_status(product_key: String, ok: bool, text: String, current_url: String) -> Value {
    let res = if ok { Ok(text) } else { Err(text) };
    json!({ "status": filled_status(&product_key, res, &current_url) })
}
