use crate::db::{
    clear_all_scrape_cache, delete_product, get_all_products, get_cached_rate,
    get_scrape_cache_count, upsert_product,
};
use crate::models::{build_shopify_61_fields, calc_total_twd, ListedProduct, ScrapedProduct};
use eframe::egui;
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender};

mod clipboard_image;
mod image_list;
mod image_viewer;
mod md_preview;
mod review;
mod review_images;
mod review_rerender;
mod review_retranslate;
mod scrape_guard;
mod scrape_input;
mod source_label;
mod status_bar;
mod translate_buttons;
mod translate_state;
mod threads_panel;
mod xpost_options;
mod xpost_panel;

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
    /// 建立：開 Shopify 新增商品頁填寫（S3）
    CreateShopify { product: ListedProduct },
    /// 建立（備用）：匯出 CSV
    ExportCsv { product: ListedProduct },
    RelistShopify { product: ListedProduct },
    /// 開自己的 X 分頁逐字填入團購文並附圖，填完就停、絕不發佈（x-post-spec P3）
    FillXPost { product_key: String, text: String, images: Vec<String>, max_image_bytes: u64 },
    /// 開自己的 Threads 分頁逐則填入串文、第一則附圖，填完就停、絕不發佈（threads-post-spec 第二階段）
    FillThreadsPost { product_key: String, chunks: Vec<String>, images: Vec<String>, max_image_bytes: u64 },
}

pub enum WorkerMsg {
    Connected(bool, String),
    RateFetched(Result<(f64, bool), String>),
    Status(String),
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
}

/// 貼網址那一列的輸入框與按鈕字級（使用者要求 20px）
const URL_ROW_FONT: f32 = 20.0;
/// 全程式最小字級（點；使用者裁示 46「應用程式的最小字體改為20px」）
pub const MIN_FONT_SIZE: f32 = 20.0;

#[derive(PartialEq)]
enum ActiveTab {
    NewListing,
    ListedItems,
    /// 翻譯審閱（translation-spec P6，使用者裁示第三個分頁）
    Review,
}

pub struct ShopifyListerApp {
    cmd_tx: Sender<WorkerCmd>,
    msg_rx: Receiver<WorkerMsg>,

    active_tab: ActiveTab,
    chrome_connected: bool,
    status_text: String,
    is_busy: bool,
    /// 背景翻譯進行中（抓取成功後自動開始，或按「重翻」）
    is_translating: bool,
    /// 正在跑哪一種翻譯（按鈕三態，裁示 40）；與 is_translating 同時設定、同時清掉
    translate_job: Option<translate_state::TranslateJob>,
    /// 按鈕三態用的翻譯進度（讀 DB 的結果；網址或圖片清單變了、翻譯結束、重新抓取時重讀）
    translate_progress: Option<translate_buttons::TranslateProgress>,
    /// 上傳圖片待清理筆數；None＝尚未讀取
    pending_cleanup: Option<Result<usize, String>>,
    /// 網頁填寫進行中的進度（填完清掉）
    fill_progress: Option<crate::shopify::FillProgress>,

    cache_count: usize,
    last_loaded_from_cache: bool,

    amazon_url: String,
    last_auto_scraped_url: String,
    edited_title: String,
    description_text: String,
    price_jpy: f64,
    jpy_to_twd_rate: f64,
    rate_input: String,
    rate_status: String,
    multiplier: f64,
    multiplier_input: String,
    weight_kg: f64,
    forwarding_fee_twd: f64,
    forwarding_input: String,
    domestic_shipping_twd: f64,
    shipping_input: String,
    image_urls: Vec<String>,
    /// 抓取／載入時的完整圖片清單（「還原全部圖片」用）；image_urls 是移除錯圖後要上傳的清單
    original_image_urls: Vec<String>,

    /// 61 欄 Shopify 欄位可編輯覆寫表（key = 1..=61 欄位編號）
    shopify_field_overrides: BTreeMap<usize, String>,
    show_only_populated_61: bool,

    editing_id: Option<String>,
    original_title_for_delete: Option<String>,

    listed_products: Vec<ListedProduct>,
    search_filter: String,

    /// 翻譯審閱分頁的狀態（None＝要重新從 DB 載入）
    review: Option<review::ReviewState>,
    /// 審閱頁背景重畫中的工作（規格裁示 10）；放在 app 而不是 ReviewState，重新載入時不會遺失
    rerender_job: Option<review_rerender::RerenderJob>,
    /// 抓取暫停中（分頁保留）時給使用者的說明；有值時顯示「再等一下／放棄」（規格裁示 22）
    scrape_paused: Option<String>,
    /// 載入商品當下的資料，用來判斷有沒有未存的修改（裁示 28）
    loaded_snapshot: Option<scrape_guard::ProductSnapshot>,
    /// 有未存的修改時，等使用者確認的抓取（網址、是否強制重抓）
    confirm_scrape: Option<(String, bool)>,
    /// 載入商品當下的網址：確認框取消時改回這個（P8d r1 質詢 2）
    loaded_url: Option<String>,
    /// 抓取進行中（按 Enter／強制重抓／再等一下 到抓完、暫停或放棄）：鎖住網址欄、商品欄位與其他分頁（使用者裁示 31）
    scraping: bool,
    /// 背景工作做完時叫醒畫面用
    egui_ctx: egui::Context,
    /// 文字有使用者修改時，「重翻」先確認（值為要重翻的網址）
    confirm_retranslate: Option<String>,
    /// 圖片全部翻過時，「翻譯圖片」先確認整批重翻（網址, 圖片清單）
    confirm_image_retranslate: Option<(String, Vec<String>)>,
    /// 審閱頁「🔁 重翻這張」等確認的那張圖（裁示 55）
    confirm_one_image: Option<review_retranslate::OneImage>,
    /// 正在單張重翻的圖片 id：做完留在圖片分頁、結果標在那張圖上
    retranslating_image: Option<i64>,
    /// 來源標籤：目前編輯中商品的 `source_site`（P6 #1）
    source_label: Option<String>,
    /// 來源標籤：已上架商品 id → `source_site`（P6 #2）
    listed_sites: std::collections::HashMap<String, String>,
    /// 「填入 X 發文」預覽視窗（x-post-spec P2；None＝沒開）
    x_post: Option<xpost_panel::XPostState>,
    /// 「填入 Threads 發文」預覽視窗（threads-post-spec T2；None＝沒開）
    threads_post: Option<threads_panel::ThreadsPostState>,
    /// 「填入 X 發文」按鍵啟用條件的快取
    x_post_gate: Option<xpost_panel::GateCache>,
    /// 正在填入 X（防重複觸發：填入中按鍵停用）
    x_filling: bool,
    /// 正在填入 Threads（防重複觸發：填入中按鍵停用）
    threads_filling: bool,
}

impl ShopifyListerApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        cmd_tx: Sender<WorkerCmd>,
        msg_rx: Receiver<WorkerMsg>,
    ) -> Self {
        setup_cjk_fonts_and_style(&cc.egui_ctx);
        // 圖片清單預覽縮圖：從圖片網址載入（egui_extras http＋image 載入器）
        egui_extras::install_image_loaders(&cc.egui_ctx);

        let (init_rate, init_rate_status) = if let Some((r, ts)) = get_cached_rate() {
            (r, format!("⚡ 快取匯率：1 JPY = {:.4} TWD（{}）", r, ts))
        } else {
            let _ = cmd_tx.send(WorkerCmd::FetchRate { force_refresh: false });
            (0.215, "正在取得即時日幣匯率...".to_owned())
        };

        Self {
            cmd_tx,
            msg_rx,
            active_tab: ActiveTab::NewListing,
            chrome_connected: false,
            status_text: "正在連接 127.0.0.1:9222 Chrome...".to_owned(),
            is_busy: false,
            pending_cleanup: None,
            fill_progress: None,
            cache_count: get_scrape_cache_count(),
            last_loaded_from_cache: false,
            is_translating: false,
            translate_job: None,
            translate_progress: None,
            amazon_url: String::new(),
            last_auto_scraped_url: String::new(),
            edited_title: String::new(),
            description_text: String::new(),
            price_jpy: 0.0,
            jpy_to_twd_rate: init_rate,
            rate_input: format!("{:.4}", init_rate),
            rate_status: init_rate_status,
            multiplier: 1.3,
            multiplier_input: "1.3".to_owned(),
            weight_kg: 0.5,
            forwarding_fee_twd: 500.0,
            forwarding_input: "500".to_owned(),
            domestic_shipping_twd: 68.0,
            shipping_input: "68".to_owned(),
            image_urls: Vec::new(),
            original_image_urls: Vec::new(),
            shopify_field_overrides: BTreeMap::new(),
            show_only_populated_61: false,
            editing_id: None,
            original_title_for_delete: None,
            listed_products: get_all_products().unwrap_or_default(),
            search_filter: String::new(),
            review: None,
            rerender_job: None,
            scrape_paused: None,
            loaded_snapshot: None,
            confirm_scrape: None,
            loaded_url: None,
            scraping: false,
            egui_ctx: cc.egui_ctx.clone(),
            confirm_retranslate: None,
            confirm_image_retranslate: None,
            confirm_one_image: None,
            retranslating_image: None,
            source_label: None,
            listed_sites: crate::db::listed_source_sites(),
            x_post: None,
            threads_post: None,
            x_post_gate: None,
            x_filling: false,
            threads_filling: false,
        }
    }

    fn trigger_scrape(&mut self, url: String, force_refresh: bool) {
        self.is_busy = true;
        self.scraping = true;
        self.last_auto_scraped_url = url.clone();
        if force_refresh {
            self.status_text = "⏳ 正在重新讀取 Amazon 商品頁（有進度就一直等，完全沒進度滿 90 秒才暫停）...".to_owned();
        } else {
            self.status_text = "⏳ 正在查詢本機快取 / Amazon 商品資料...".to_owned();
        }
        let _ = self.cmd_tx.send(WorkerCmd::Scrape { url, force_refresh });
    }

    fn current_base_twd(&self) -> f64 {
        self.price_jpy * self.jpy_to_twd_rate * self.multiplier
    }

    fn current_total_twd(&self) -> f64 {
        calc_total_twd(
            self.price_jpy,
            self.jpy_to_twd_rate,
            self.multiplier,
            self.weight_kg,
            self.forwarding_fee_twd,
            self.domestic_shipping_twd,
        )
    }

    /// 新商品的紀錄（以目前時間當編號）
    fn build_new_listed_product(&self) -> ListedProduct {
        self.build_listed_product(format!("{}", chrono::Local::now().timestamp()))
    }

    /// 狀態列旁：上傳圖片待清理筆數（S2b r3 質詢 1）；0 筆不顯示
    fn render_pending_cleanup(&self, ui: &mut egui::Ui) {
        let (text, color) = match &self.pending_cleanup {
            None | Some(Ok(0)) => return,
            Some(Ok(n)) => (
                format!("🧹 上傳圖片待清理 {} 筆（關掉的分頁會在下次啟動時清）", n),
                egui::Color32::from_rgb(200, 130, 20),
            ),
            Some(Err(e)) => (
                format!("⚠️ 讀不到待清理清單：{}", e),
                egui::Color32::from_rgb(218, 54, 51),
            ),
        };
        ui.add_space(24.0);
        ui.colored_label(color, text);
    }

    fn build_listed_product(&self, id: String) -> ListedProduct {
        ListedProduct {
            id,
            amazon_url: self.amazon_url.trim().to_owned(),
            title: self.edited_title.trim().to_owned(),
            description_text: self.description_text.clone(),
            price_jpy: self.price_jpy,
            jpy_to_twd_rate: self.jpy_to_twd_rate,
            multiplier: self.multiplier,
            weight_kg: self.weight_kg,
            forwarding_fee_twd: self.forwarding_fee_twd,
            domestic_shipping_twd: self.domestic_shipping_twd,
            final_price_twd: self.current_total_twd(),
            image_urls: self.image_urls.clone(),
            shopify_field_overrides: self.shopify_field_overrides.clone(),
            updated_at: ListedProduct::now_timestamp(),
        }
    }

    fn load_into_editor(&mut self, item: &ListedProduct) {
        self.amazon_url = item.amazon_url.clone();
        self.last_auto_scraped_url = item.amazon_url.clone();
        self.edited_title = item.title.clone();
        self.description_text = item.description_text.clone();
        self.price_jpy = item.price_jpy;
        self.jpy_to_twd_rate = item.jpy_to_twd_rate;
        self.rate_input = format!("{:.4}", item.jpy_to_twd_rate);
        self.multiplier = item.multiplier;
        self.multiplier_input = format!("{}", item.multiplier);
        self.weight_kg = item.weight_kg;
        self.forwarding_fee_twd = item.forwarding_fee_twd;
        self.forwarding_input = format!("{:.0}", item.forwarding_fee_twd);
        self.domestic_shipping_twd = item.domestic_shipping_twd;
        self.shipping_input = format!("{:.0}", item.domestic_shipping_twd);
        self.image_urls = item.image_urls.clone();
        self.original_image_urls = item.image_urls.clone();
        self.shopify_field_overrides = item.shopify_field_overrides.clone();
        self.last_loaded_from_cache = true;

        self.editing_id = Some(item.id.clone());
        self.original_title_for_delete = Some(item.title.clone());
        self.source_label = self.listed_sites.get(&item.id).cloned();
        self.review = None;
        self.remember_loaded_product();
        self.active_tab = ActiveTab::NewListing;
        self.status_text = format!(
            "📝 已從資料庫載入「{}」（0ms 秒開），修改後請點擊下方「重新上架」。",
            item.title
        );
    }

    fn reset_editor(&mut self) {
        self.amazon_url.clear();
        self.last_auto_scraped_url.clear();
        self.edited_title.clear();
        self.description_text.clear();
        self.price_jpy = 0.0;
        self.multiplier = 1.3;
        self.multiplier_input = "1.3".to_owned();
        self.weight_kg = 0.5;
        self.forwarding_fee_twd = 500.0;
        self.forwarding_input = "500".to_owned();
        self.domestic_shipping_twd = 68.0;
        self.shipping_input = "68".to_owned();
        self.image_urls.clear();
        self.original_image_urls.clear();
        self.shopify_field_overrides.clear();
        self.last_loaded_from_cache = false;
        self.editing_id = None;
        self.original_title_for_delete = None;
        self.source_label = None;
        self.review = None;
        self.forget_loaded_product();
    }
}

impl eframe::App for ShopifyListerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 重畫在任何分頁都要收結果、更新狀態列（P7 r1 質詢 1，使用者裁示：全部分頁都停用）
        self.poll_rerender(ctx);
        while let Ok(msg) = self.msg_rx.try_recv() {
            match msg {
                WorkerMsg::Connected(ok, text) => {
                    self.chrome_connected = ok;
                    self.status_text = text;
                }
                WorkerMsg::RateFetched(res) => match res {
                    Ok((rate, from_cache)) => {
                        self.jpy_to_twd_rate = rate;
                        self.rate_input = format!("{:.4}", rate);
                        self.rate_status = if from_cache {
                            format!("⚡ 快取匯率：1 JPY = {:.4} TWD", rate)
                        } else {
                            format!("🟢 最新即時匯率：1 JPY = {:.4} TWD", rate)
                        };
                    }
                    Err(e) => {
                        self.rate_status = format!("⚠️ {}（目前預設 {:.4}）", e, self.jpy_to_twd_rate);
                    }
                },
                WorkerMsg::Status(text) => {
                    self.status_text = text;
                }
                WorkerMsg::XFilled { product_key, res } => {
                    self.x_filling = false;
                    if res.is_ok() {
                        self.refresh_x_prior(&product_key);
                    }
                    self.status_text = xpost_panel::filled_status(&product_key, res, self.amazon_url.trim());
                }
                WorkerMsg::ThreadsFilled { product_key, res } => {
                    self.threads_filling = false;
                    self.status_text = threads_panel::filled_status(&product_key, res, self.amazon_url.trim());
                }
                WorkerMsg::Translated(res) => {
                    self.is_translating = false;
                    self.translate_job = None;
                    self.translate_progress = None;
                    self.status_text = res.unwrap_or_else(|e| e);
                    // 審閱分頁重新載入新譯文；單張重翻則留在圖片分頁（裁示 55）
                    self.review = self.review_after_translate(&self.status_text.clone());
                }
                WorkerMsg::ScrapePaused(msg) => {
                    self.is_busy = false;
                    self.scraping = false;
                    self.status_text = format!("⚠ 抓取暫停：{msg}");
                    self.scrape_paused = Some(msg);
                    self.clear_product_data();
                }
                WorkerMsg::ScrapeAbandoned => {
                    self.is_busy = false;
                    self.scraping = false;
                    self.scrape_paused = None;
                    self.clear_product_data();
                    self.status_text = scrape_input::ABANDONED_STATUS.to_owned();
                }
                WorkerMsg::Scraped { res, cache_count } => {
                    self.is_busy = false;
                    self.scraping = false;
                    self.scrape_paused = None;
                    self.cache_count = cache_count;
                    match res {
                        Ok((p, cached_at_opt, notes)) => {
                            // worker 接著在背景翻譯，結束時送 Translated
                            self.is_translating = true;
                            self.translate_job = Some(translate_state::TranslateJob::Text);
                            self.translate_progress = None;
                            self.review = None;
                            self.source_label = crate::db::scrape_source_site(&self.amazon_url);
                            self.edited_title = p.title;
                            self.description_text = p.description_text;
                            self.price_jpy = p.price_jpy;
                            self.weight_kg = p.weight_kg;
                            self.original_image_urls = p.image_urls.clone();
                            self.image_urls = p.image_urls;
                            self.shopify_field_overrides.clear();
                            self.editing_id = None;
                            self.original_title_for_delete = None;
                            self.remember_loaded_product();
                            if let Some(cached_at) = cached_at_opt {
                                self.last_loaded_from_cache = true;
                                self.status_text = format!(
                                    "⚡ 命中本機快取秒開（快取時間：{}，共 {} 張圖）！若要重抓最新網頁請按「強制重抓」。",
                                    cached_at,
                                    self.image_urls.len()
                                );
                            } else {
                                self.last_loaded_from_cache = false;
                                self.status_text = format!(
                                    "✅ 線上抓取成功並已寫入本機快取（共 {} 張圖片）！下次貼上同網址將 0 秒載入。",
                                    self.image_urls.len()
                                );
                            }
                            if !notes.is_empty() {
                                self.status_text = format!("{}　⚠️ {}", self.status_text, notes.join("；"));
                            }
                        }
                        Err(e) => {
                            self.clear_product_data();
                            self.status_text = format!("❌ 抓取失敗：{}", e);
                        }
                    }
                }
                WorkerMsg::Created(res) => {
                    self.is_busy = false;
                    // 填完保留最後的圖片進度條（像 uv 跑完留下結果）；沒有張數的步驟才清掉
                    self.fill_progress = self.fill_progress.take().filter(|p| p.total > 0);
                    match res {
                        Ok((saved_item, msg)) => {
                            let _ = upsert_product(&saved_item);
                            // 記下實際送出的那份為已存（裁示 28、36）
                            self.remember_saved_product(&saved_item);
                            self.listed_products = get_all_products().unwrap_or_default();
                            self.listed_sites = crate::db::listed_source_sites();
                            self.status_text = msg;
                        }
                        Err(e) => self.status_text = format!("❌ 上架失敗：{}", e),
                    }
                }
                WorkerMsg::PendingCleanup(count) => {
                    self.pending_cleanup = Some(count);
                }
                WorkerMsg::FillProgress(p) => {
                    self.status_text = format!("正在{}", p.step);
                    // 上傳之後的步驟沒有張數：保留圖片進度條，不被蓋掉
                    let keep_upload = p.total == 0 && self.fill_progress.as_ref().is_some_and(|q| q.total > 0);
                    if !keep_upload {
                        self.fill_progress = Some(p);
                    }
                }
                WorkerMsg::Relisted(res) => {
                    self.is_busy = false;
                    match res {
                        Ok((updated_item, msg)) => {
                            let _ = upsert_product(&updated_item);
                            self.listed_products = get_all_products().unwrap_or_default();
                            self.listed_sites = crate::db::listed_source_sites();
                            self.editing_id = None;
                            self.original_title_for_delete = None;
                            // 重新上架成功：記下實際送出的那份為已存（P8d r1 質詢 1、裁示 36）
                            self.remember_saved_product(&updated_item);
                            self.status_text = msg;
                        }
                        Err(e) => self.status_text = format!("❌ 重新上架失敗：{}", e),
                    }
                }
            }
            ctx.request_repaint();
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            // 字級 20 後頂端列可能放不下：放不下就換行（裁示 46 審查 r1 質詢 2，使用者選「放不下就換行」）
            ui.horizontal_wrapped(|ui| {
                // 裁示 50：拿掉「Amazon.co.jp →」，讓「清除快取」與分頁同一行
                ui.heading("Shopify 自動上架系統");
                ui.add_space(24.0);
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::NewListing,
                    egui::RichText::new("  📦 新增 / 編輯上架  ").size(22.0),
                );
                ui.add_space(10.0);
                // 抓取中不能切到其他分頁（裁示 31）：避免載入別的商品或用新網址配舊商品
                if self.scraping {
                    ui.disable();
                }
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::ListedItems,
                    egui::RichText::new(format!(
                        "  📋 已上架商品 ({})  ",
                        self.listed_products.len()
                    ))
                    .size(22.0),
                );
                ui.add_space(10.0);
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::Review,
                    egui::RichText::new("  🌐 翻譯審閱  ").size(22.0),
                );
                ui.add_space(16.0);
                ui.label(
                    egui::RichText::new(format!("⚡ 網址快取：{} 筆", self.cache_count))
                        .size(crate::ui::MIN_FONT_SIZE)
                        .color(egui::Color32::from_rgb(35, 130, 90)),
                );
                if self.cache_count > 0 && ui.button("🗑 清除快取").clicked() {
                    if let Ok(deleted) = clear_all_scrape_cache() {
                        self.cache_count = 0;
                        self.last_loaded_from_cache = false;
                        self.status_text =
                            format!("🧹 已清除 {} 筆商品抓取快取，下次將重新連線抓取。", deleted);
                    }
                }
            });

            ui.add_space(8.0);
            // 狀態列：uv 式 done／warning／error／running 標示，字體 22px（2026-12-03 使用者要求）
            // 裁示 49：翻譯審閱分頁不顯示一般狀態列與匯率（審閱頁自有翻譯中／重畫中／送出結果提示）；警告、錯誤照常顯示
            let reviewing = self.active_tab == ActiveTab::Review;
            if reviewing {
                if status_bar::show_on_tab(true, status_bar::classify(&self.status_text)) {
                    self.render_status_bar(ui, |_| {});
                }
                // 審閱分頁：待清理有東西才佔一行，不留空白列
                self.render_pending_cleanup(ui);
            } else {
                // 裁示 50：狀態、待清理、匯率併成一行（放不下自動換行）
                self.render_status_bar(ui, |ui| {
                    self.render_pending_cleanup(ui);
                    ui.add_space(24.0);
                    ui.label(
                        egui::RichText::new(&self.rate_status)
                            .size(crate::ui::MIN_FONT_SIZE)
                            .color(egui::Color32::from_rgb(40, 120, 200)),
                    );
                });
            }
            ui.separator();
            ui.add_space(10.0);

            match self.active_tab {
                ActiveTab::NewListing => self.render_new_listing_tab(ui),
                ActiveTab::ListedItems => self.render_listed_items_tab(ui),
                ActiveTab::Review => self.render_review_tab(ui),
            }
        });
        self.render_translate_confirms(ctx);
        self.render_one_image_confirm(ctx);
        self.render_scrape_confirm(ctx);
        self.render_x_post_window(ctx);
        self.render_threads_window(ctx);
    }
}

impl ShopifyListerApp {
    fn render_new_listing_tab(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some(old_title) = &self.original_title_for_delete.clone() {
                egui::Frame::group(ui.style())
                    .fill(egui::Color32::from_rgb(60, 45, 20))
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(
                                egui::Color32::from_rgb(255, 200, 80),
                                format!("✏️ 正在修改已上架商品：「{}」", old_title),
                            );
                            ui.add_space(20.0);
                            if ui.button("取消修改（切回全新上架）").clicked() {
                                self.reset_editor();
                                self.status_text = "已切回全新商品上架模式。".to_owned();
                            }
                        });
                    });
                ui.add_space(12.0);
            }

            let bright_orange = egui::Color32::from_rgb(255, 140, 0);
            let orange_bg = egui::Color32::from_rgb(255, 243, 224);

            egui::Frame::none()
                .fill(orange_bg)
                .stroke(egui::Stroke::new(3.0_f32, bright_orange))
                .rounding(8.0)
                .inner_margin(egui::Margin::symmetric(16.0, 14.0))
                .show(ui, |ui| {
                    let (trimmed_url, is_valid_amazon_url) = ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("🔗 貼上 Amazon 網址後按 Enter（有快取 0 秒載入）：")
                                .strong()
                                .size(22.0)
                                .color(egui::Color32::from_rgb(200, 85, 0)),
                        );

                        let input_width = (ui.available_width() - 210.0).max(340.0);
                        // 抓取中網址欄改灰底＋文字變灰，看得出被鎖住（裁示 32）
                        ui.visuals_mut().extreme_bg_color = scrape_input::url_field_bg(self.scraping);
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.amazon_url)
                                .hint_text("貼上完整的 https://www.amazon.co.jp/dp/... 後按 Enter（已抓過的商品直接秒讀快取）")
                                .desired_width(input_width)
                                .font(egui::FontId::proportional(URL_ROW_FONT))
                                .text_color(scrape_input::url_field_text(self.scraping))
                                // 抓取中網址欄鎖住（裁示 31）
                                .interactive(!self.scraping),
                        );
                        let resp = if self.scraping { resp.on_hover_text(scrape_input::SCRAPING_LOCK_NOTE) } else { resp };

                        let trimmed_url = self.amazon_url.trim().to_owned();
                        let is_valid_amazon_url = (trimmed_url.starts_with("http://")
                            || trimmed_url.starts_with("https://"))
                            && (trimmed_url.contains("amazon.co.jp")
                                || trimmed_url.contains("amzn."));

                        // 裁示 23：貼上完整網址並按 Enter 才抓（不再內容一變就抓）
                        if scrape_input::enter_pressed(ui, &resp) && !self.is_busy {
                            match scrape_input::url_submit_check(&trimmed_url) {
                                Ok(()) => self.request_scrape(trimmed_url.clone(), false),
                                Err(msg) => self.status_text = format!("⚠ {msg}"),
                            }
                        }

                        // P8 r1 質詢 1（使用者裁示 25）：強制重抓也要完整網址
                        let url_check = scrape_input::url_submit_check(&trimmed_url);
                        let can_refetch = self.chrome_connected && !self.is_busy && url_check.is_ok();
                        let refetch_btn = egui::Button::new(
                            egui::RichText::new("🔄 強制重抓")
                                .size(URL_ROW_FONT)
                                .strong()
                                .color(egui::Color32::WHITE),
                        )
                        .fill(bright_orange)
                        .min_size(egui::vec2(150.0, 44.0));

                        let refetch_resp = ui.add_enabled(can_refetch, refetch_btn);
                        let refetch_resp = match &url_check {
                            Err(msg) => refetch_resp.on_disabled_hover_text(msg.as_str()),
                            Ok(()) => refetch_resp,
                        };
                        if refetch_resp.clicked() {
                            self.request_scrape(trimmed_url.clone(), true);
                        }

                        (trimmed_url, is_valid_amazon_url)
                    })
                    .inner;
                    // P4／P5 的翻譯按鈕放第二列：放同一列會被擠出視窗右邊（P6 實機發現）
                    ui.add_space(8.0);
                    // 抓取中一定要看得到「抓取中、已鎖定」的提示（使用者裁示 32）
                    scrape_input::render_scraping_lock_note(ui, self.scraping);
                    self.render_translate_buttons(ui, trimmed_url, is_valid_amazon_url);
                    self.render_scrape_pause(ui);
                });

            ui.add_space(16.0);
            // 抓取中商品欄位全部鎖住（裁示 31）：抓完會被新商品蓋掉，改了也是白改
            if self.scraping {
                ui.disable();
            }

            egui::Frame::group(ui.style())
                .inner_margin(egui::Margin::same(18.0))
                .show(ui, |ui| {
                    let field_width = (ui.available_width() * 0.58).max(520.0);

                    egui::Grid::new("pricing_grid")
                        .num_columns(3)
                        .spacing([24.0, 16.0])
                        .striped(true)
                        .show(ui, |ui| {
                            ui.label("商品標題");
                            // P6 #1：標題正上方顯示來源標籤；NULL 時不顯示、不留空白
                            ui.vertical(|ui| {
                                source_label::show(ui, self.source_label.as_deref());
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.edited_title)
                                        .desired_width(field_width),
                                );
                            });
                            ui.label("同步產生 Handle 與 SEO 標題");
                            ui.end_row();

                            ui.label("產品描述 (Markdown)\n自動帶入品牌/尺寸/重量等規格 + 特色\n支援 # 標題 / **粗體** / - 條列");
                            ui.add(
                                egui::TextEdit::multiline(&mut self.description_text)
                                    .desired_width(field_width)
                                    .desired_rows(9)
                                    .hint_text("抓取後會自動帶入 ## 商品規格（品牌、尺寸、重量等）與 ## 商品特色；支援 Markdown 語法"),
                            );
                            ui.label("資料庫保存原始 Markdown\n送 Shopify 自動轉語意 HTML");
                            ui.end_row();

                            ui.label("Amazon 原價 (JPY)");
                            ui.add(
                                egui::DragValue::new(&mut self.price_jpy)
                                    .speed(10.0)
                                    .prefix("¥ "),
                            );
                            ui.label(format!(
                                "折合台幣約 {:.1} TWD",
                                self.price_jpy * self.jpy_to_twd_rate
                            ));
                            ui.end_row();

                            ui.label("日幣即時匯率");
                            ui.horizontal(|ui| {
                                let rate_resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.rate_input)
                                        .desired_width(120.0),
                                );
                                if rate_resp.changed() {
                                    if let Ok(val) = self.rate_input.trim().parse::<f64>() {
                                        if val > 0.0 {
                                            self.jpy_to_twd_rate = val;
                                        }
                                    }
                                }
                                ui.add_space(10.0);
                                if ui.button("🔄 更新即時匯率").clicked() {
                                    self.rate_status = "⏳ 正在取得最新匯率...".to_owned();
                                    let _ = self
                                        .cmd_tx
                                        .send(WorkerCmd::FetchRate { force_refresh: true });
                                }
                            });
                            ui.label(format!("1 JPY = {:.4} TWD", self.jpy_to_twd_rate));
                            ui.end_row();

                            ui.label("日幣計價倍率");
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(
                                        (self.multiplier - 1.3).abs() < 0.0001,
                                        "  × 1.3  ",
                                    )
                                    .clicked()
                                {
                                    self.multiplier = 1.3;
                                    self.multiplier_input = "1.3".to_owned();
                                }
                                ui.add_space(8.0);
                                if ui
                                    .selectable_label(
                                        (self.multiplier - 1.4).abs() < 0.0001,
                                        "  × 1.4  ",
                                    )
                                    .clicked()
                                {
                                    self.multiplier = 1.4;
                                    self.multiplier_input = "1.4".to_owned();
                                }
                                ui.add_space(14.0);
                                ui.label("自由輸入倍數：");
                                let mult_resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.multiplier_input)
                                        .desired_width(110.0),
                                );
                                if mult_resp.changed() {
                                    if let Ok(val) = self.multiplier_input.trim().parse::<f64>() {
                                        if val >= 0.0 {
                                            self.multiplier = val;
                                        }
                                    }
                                }
                            });
                            ui.label(format!(
                                "¥{:.0} × {:.4} × {} = {:.1} TWD",
                                self.price_jpy,
                                self.jpy_to_twd_rate,
                                self.multiplier,
                                self.current_base_twd()
                            ));
                            ui.end_row();

                            ui.label("商品重量 (kg)");
                            ui.add(
                                egui::DragValue::new(&mut self.weight_kg)
                                    .speed(0.05)
                                    .range(0.01..=500.0)
                                    .suffix(" kg"),
                            );
                            ui.label(format!("海運 170/kg = {:.1} TWD", self.weight_kg * 170.0));
                            ui.end_row();

                            ui.label("轉運國內處理費");
                            ui.horizontal(|ui| {
                                let drag_resp = ui.add(
                                    egui::DragValue::new(&mut self.forwarding_fee_twd)
                                        .speed(10.0)
                                        .range(0.0..=100_000.0)
                                        .suffix(" TWD"),
                                );
                                if drag_resp.changed() {
                                    self.forwarding_input =
                                        format!("{:.0}", self.forwarding_fee_twd);
                                }
                                ui.add_space(12.0);
                                ui.label("直接輸入：");
                                let fwd_resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.forwarding_input)
                                        .desired_width(110.0),
                                );
                                ui.label("元");
                                if fwd_resp.changed() {
                                    if let Ok(val) = self.forwarding_input.trim().parse::<f64>() {
                                        if val >= 0.0 {
                                            self.forwarding_fee_twd = val;
                                        }
                                    }
                                }
                            });
                            ui.label(format!("目前設定：{:.0} TWD（可拖動或直接輸入）", self.forwarding_fee_twd));
                            ui.end_row();

                            ui.label("台灣端配送運費");
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label("小件全家：");
                                    for &fee in &[68.0, 72.0, 78.0] {
                                        if ui
                                            .selectable_label(
                                                (self.domestic_shipping_twd - fee).abs() < 0.1,
                                                format!(" {:.0} 元 ", fee),
                                            )
                                            .clicked()
                                        {
                                            self.domestic_shipping_twd = fee;
                                            self.shipping_input = format!("{:.0}", fee);
                                        }
                                        ui.add_space(6.0);
                                    }
                                    ui.add_space(14.0);
                                    ui.label("自由輸入運費：");
                                    let ship_resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.shipping_input)
                                            .desired_width(110.0),
                                    );
                                    ui.label("元");
                                    if ship_resp.changed() {
                                        if let Ok(val) = self.shipping_input.trim().parse::<f64>() {
                                            if val >= 0.0 {
                                                self.domestic_shipping_twd = val;
                                            }
                                        }
                                    }
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label("中件快調(80~200)：");
                                    ui.spacing_mut().slider_width = 280.0;
                                    let slider_resp = ui.add(
                                        egui::Slider::new(
                                            &mut self.domestic_shipping_twd,
                                            68.0..=200.0,
                                        )
                                        .step_by(1.0)
                                        .suffix(" TWD"),
                                    );
                                    if slider_resp.changed() {
                                        self.shipping_input =
                                            format!("{:.0}", self.domestic_shipping_twd);
                                    }
                                });
                            });
                            ui.label(format!("目前選擇：{:.0} TWD", self.domestic_shipping_twd));
                            ui.end_row();

                            ui.label("已抓取圖片");
                            ui.label(format!("{} 張高解析度圖片（已啟用本機快取）", self.image_urls.len()));
                            ui.label("已下載圖片免重抓");
                            ui.end_row();

                            ui.label(
                                egui::RichText::new("最終 Shopify 售價")
                                    .strong()
                                    .size(24.0),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "NT$ {:.0}",
                                    self.current_total_twd()
                                ))
                                .strong()
                                .size(32.0)
                                .color(egui::Color32::from_rgb(255, 165, 0)),
                            );
                            ui.label("無條件進位");
                            ui.end_row();
                        });
                });

            ui.add_space(16.0);

            egui::Frame::none()
                .fill(egui::Color32::from_rgb(252, 252, 250))
                .stroke(egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(70, 145, 110)))
                .rounding(8.0)
                .inner_margin(egui::Margin::same(16.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("📝 產品描述 Markdown 排版即時預覽（前台呈現效果）")
                                .strong()
                                .size(22.0)
                                .color(egui::Color32::from_rgb(25, 100, 65)),
                        );
                        ui.add_space(16.0);
                        ui.label(
                            egui::RichText::new("儲存時保留原始 Markdown，寫入 Shopify 時自動編譯為乾淨 HTML")
                                .size(crate::ui::MIN_FONT_SIZE)
                                .color(egui::Color32::from_rgb(90, 90, 90)),
                        );
                    });
                    ui.separator();
                    ui.add_space(8.0);
                    render_markdown_preview(ui, &self.description_text);
                });

            ui.add_space(16.0);

            let fields_61 = build_shopify_61_fields(
                &self.edited_title,
                &self.description_text,
                self.current_total_twd(),
                self.weight_kg,
                &self.image_urls,
                &self.amazon_url,
                &self.shopify_field_overrides,
            );
            let populated_count = fields_61.iter().filter(|r| !r.value.is_empty()).count();
            let overridden_count = self.shopify_field_overrides.len();

            let mut reset_override_idx: Option<usize> = None;
            let mut clear_all_overrides = false;

            egui::Frame::none()
                .fill(egui::Color32::from_rgb(240, 247, 255))
                .stroke(egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(45, 125, 210)))
                .rounding(8.0)
                .inner_margin(egui::Margin::same(16.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "📋 Shopify 商品完整 {} 欄位預填 / 編輯總覽（已賦值 {} 欄 / 已自訂 {} 欄）",
                                fields_61.len(),
                                populated_count,
                                overridden_count
                            ))
                            .strong()
                            .size(22.0)
                            .color(egui::Color32::from_rgb(20, 80, 150)),
                        );
                        ui.add_space(16.0);
                        ui.checkbox(
                            &mut self.show_only_populated_61,
                            egui::RichText::new("僅顯示有值欄位")
                                .color(egui::Color32::from_rgb(20, 60, 120)),
                        );
                        if overridden_count > 0 {
                            ui.add_space(12.0);
                            if ui.button("↩ 還原全部為自動帶入值").clicked() {
                                clear_all_overrides = true;
                            }
                        }
                    });
                    ui.separator();
                    ui.add_space(6.0);

                    let edit_box_width = (ui.available_width() * 0.44).max(340.0);
                    ui.visuals_mut().extreme_bg_color = egui::Color32::WHITE;

                    egui::Grid::new("shopify_61_fields_grid")
                        .num_columns(5)
                        .spacing([14.0, 8.0])
                        .striped(true)
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("#").strong().color(egui::Color32::BLACK));
                            ui.label(egui::RichText::new("所屬區塊").strong().color(egui::Color32::BLACK));
                            ui.label(egui::RichText::new("Shopify 欄位名稱").strong().color(egui::Color32::BLACK));
                            ui.label(egui::RichText::new("可編輯內容（直接修改即生效）").strong().color(egui::Color32::BLACK));
                            ui.label(egui::RichText::new("狀態").strong().color(egui::Color32::BLACK));
                            ui.end_row();

                            for row in &fields_61 {
                                if self.show_only_populated_61 && row.value.is_empty() {
                                    continue;
                                }

                                ui.label(
                                    egui::RichText::new(format!("{:02}", row.index))
                                        .size(crate::ui::MIN_FONT_SIZE)
                                        .color(egui::Color32::from_rgb(70, 70, 70)),
                                );
                                ui.label(
                                    egui::RichText::new(row.group)
                                        .size(crate::ui::MIN_FONT_SIZE)
                                        .color(egui::Color32::from_rgb(50, 80, 120)),
                                );
                                ui.label(
                                    egui::RichText::new(row.field_name)
                                        .size(crate::ui::MIN_FONT_SIZE)
                                        .strong()
                                        .color(egui::Color32::from_rgb(20, 20, 20)),
                                );

                                let mut draft_val = row.value.clone();
                                let edit_resp = ui.add(
                                    egui::TextEdit::singleline(&mut draft_val)
                                        .desired_width(edit_box_width)
                                        .hint_text("（留空，點擊可輸入自訂內容）")
                                        .text_color(if row.is_overridden {
                                            egui::Color32::from_rgb(165, 55, 0)
                                        } else if row.value.is_empty() {
                                            egui::Color32::from_rgb(90, 90, 90)
                                        } else if row.is_custom {
                                            egui::Color32::from_rgb(150, 55, 0)
                                        } else {
                                            egui::Color32::from_rgb(15, 85, 45)
                                        }),
                                );

                                if edit_resp.changed() {
                                    if draft_val == row.default_value {
                                        self.shopify_field_overrides.remove(&row.index);
                                    } else {
                                        self.shopify_field_overrides.insert(row.index, draft_val);
                                    }
                                }

                                if row.is_overridden {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new("已自訂")
                                                .size(crate::ui::MIN_FONT_SIZE)
                                                .strong()
                                                .color(egui::Color32::from_rgb(190, 75, 0)),
                                        );
                                        if ui.small_button("還原").clicked() {
                                            reset_override_idx = Some(row.index);
                                        }
                                    });
                                } else if row.value.is_empty() {
                                    ui.label(
                                        egui::RichText::new("留空")
                                            .size(crate::ui::MIN_FONT_SIZE)
                                            .color(egui::Color32::from_rgb(130, 130, 130)),
                                    );
                                } else {
                                    ui.label(
                                        egui::RichText::new("自動帶入")
                                            .size(crate::ui::MIN_FONT_SIZE)
                                            .color(egui::Color32::from_rgb(25, 110, 65)),
                                    );
                                }
                                ui.end_row();
                            }
                        });

                    self.render_image_list(ui);
                });

            if clear_all_overrides {
                self.shopify_field_overrides.clear();
            }
            if let Some(idx) = reset_override_idx {
                self.shopify_field_overrides.remove(&idx);
            }

            ui.add_space(20.0);

            // 網址改了還沒按 Enter：上架會把錯的網址存進商品資料（P8f r1 質詢 2，裁示 31）
            let url_changed = self.url_changed_since_load();
            let can_submit = !self.is_busy && !url_changed && !self.edited_title.trim().is_empty();
            if url_changed {
                ui.colored_label(egui::Color32::from_rgb(170, 110, 0), scrape_guard::URL_CHANGED_NOTE);
            }

            ui.horizontal(|ui| {
                if let (Some(edit_id), Some(old_title)) = (
                    self.editing_id.clone(),
                    self.original_title_for_delete.clone(),
                ) {
                    let relist_btn = egui::Button::new(
                        egui::RichText::new("📥 重新匯出 Shopify CSV（匯入時勾選覆寫同 Handle 商品）")
                            .strong()
                            .size(22.0),
                    )
                    .fill(egui::Color32::from_rgb(180, 90, 20))
                    .min_size(egui::vec2(540.0, 56.0));

                    if ui.add_enabled(can_submit, relist_btn).clicked() {
                        self.is_busy = true;
                        self.status_text = format!(
                            "⏳ 正在 Shopify 搜尋「{}」取得編號並刪除後重新上架...",
                            old_title
                        );
                        let updated = self.build_listed_product(edit_id);
                        let _ = self
                            .cmd_tx
                            .send(WorkerCmd::RelistShopify { product: updated });
                    }
                } else {
                    // S3：建立新商品改走網頁填寫（只填不存）；CSV 匯出保留為備用
                    let create_btn = egui::Button::new(
                        egui::RichText::new("🛒 確認運費並開 Shopify 新增商品頁自動填寫")
                            .strong()
                            .size(22.0),
                    )
                    .min_size(egui::vec2(500.0, 56.0));
                    let csv_btn = egui::Button::new(
                        egui::RichText::new("📥 匯出 CSV（備用）").size(crate::ui::MIN_FONT_SIZE),
                    )
                    .min_size(egui::vec2(200.0, 56.0));

                    if ui.add_enabled(can_submit, create_btn).clicked() {
                        self.is_busy = true;
                        self.status_text =
                            "⏳ 正在開 Shopify 新增商品頁填寫...".to_owned();
                        let item = self.build_new_listed_product();
                        self.fill_progress = None;
                        // 立刻換掉舊訊息，避免填寫期間還顯示上一次的結果（S3 實測回饋）
                        self.status_text = format!(
                            "正在開 Shopify 新增商品頁並填寫、上傳 {} 張圖片（圖多時約 1～3 分鐘），請稍候…",
                            item.image_urls.len()
                        );
                        let _ = self
                            .cmd_tx
                            .send(WorkerCmd::CreateShopify { product: item });
                    }
                    ui.add_space(12.0);
                    if ui.add_enabled(can_submit, csv_btn).clicked() {
                        self.is_busy = true;
                        self.status_text =
                            "⏳ 正在生成 Shopify 官方標準 CSV 檔案...".to_owned();
                        let item = self.build_new_listed_product();
                        let _ = self.cmd_tx.send(WorkerCmd::ExportCsv { product: item });
                    }
                }
            });

            ui.add_space(20.0);
        });
    }

    fn render_listed_items_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("搜尋已上架商品：");
            ui.add(
                egui::TextEdit::singleline(&mut self.search_filter)
                    .hint_text("輸入商品關鍵字過濾...")
                    .desired_width(420.0),
            );
            if !self.search_filter.is_empty() && ui.button("清除搜尋").clicked() {
                self.search_filter.clear();
            }
        });

        ui.add_space(14.0);

        if self.listed_products.is_empty() {
            ui.label("目前尚無已上架紀錄。當你在「新增 / 編輯上架」填入 Shopify 後，商品會自動保存在 SQLite 資料庫中。");
            return;
        }

        let filter_lower = self.search_filter.trim().to_lowercase();
        let mut item_to_load: Option<ListedProduct> = None;
        let mut index_to_remove: Option<usize> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            for (idx, item) in self.listed_products.iter().enumerate() {
                if !filter_lower.is_empty()
                    && !item.title.to_lowercase().contains(&filter_lower)
                {
                    continue;
                }

                egui::Frame::group(ui.style())
                    .inner_margin(egui::Margin::same(16.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width((ui.available_width() - 360.0).max(400.0));
                                // P6 #2：卡片標題正上方的來源標籤
                                source_label::show(ui, self.listed_sites.get(&item.id).map(String::as_str));
                                ui.label(egui::RichText::new(&item.title).strong().size(22.0));
                                ui.add_space(4.0);
                                ui.label(format!(
                                    "售價：NT$ {:.0}  |  原價：¥{:.0} × {:.4} × {}  |  重量：{:.2}kg  |  台灣運費：{:.0}元",
                                    item.final_price_twd,
                                    item.price_jpy,
                                    item.jpy_to_twd_rate,
                                    item.multiplier,
                                    item.weight_kg,
                                    item.domestic_shipping_twd
                                ));
                                ui.label(format!("最後更新：{}", item.updated_at));
                            });

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new("🗑 移除紀錄")
                                            .min_size(egui::vec2(120.0, 46.0)),
                                    )
                                    .clicked()
                                {
                                    index_to_remove = Some(idx);
                                }
                                ui.add_space(10.0);
                                if ui
                                    .add(
                                        egui::Button::new("📝 載入修改 / 重新上架")
                                            .min_size(egui::vec2(220.0, 46.0)),
                                    )
                                    .clicked()
                                {
                                    item_to_load = Some(item.clone());
                                }
                            });
                        });
                    });
                ui.add_space(10.0);
            }
        });

        if let Some(item) = item_to_load {
            self.load_into_editor(&item);
        }

        if let Some(idx) = index_to_remove {
            let removed_id = self.listed_products[idx].id.clone();
            let _ = delete_product(&removed_id);
            self.listed_products = get_all_products().unwrap_or_default();
                            self.listed_sites = crate::db::listed_source_sites();
            self.status_text = "已從 SQLite 資料庫移除該筆紀錄。".to_owned();
        }
    }
}

fn render_markdown_preview(ui: &mut egui::Ui, md: &str) {
    let dark_text = egui::Color32::from_rgb(25, 25, 25);
    let heading_color = egui::Color32::from_rgb(15, 65, 115);

    if md.trim().is_empty() {
        ui.label(
            egui::RichText::new("（尚無產品描述內容，抓取商品或在上方輸入 Markdown 後會即時排版顯示）")
                .color(egui::Color32::from_rgb(120, 120, 120)),
        );
        return;
    }

    for raw_line in md.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            ui.add_space(8.0);
            continue;
        }
        if trimmed == "---" || trimmed == "***" {
            ui.separator();
            continue;
        }
        if let Some(h3) = trimmed.strip_prefix("### ") {
            ui.label(
                egui::RichText::new(h3.trim())
                    .strong()
                    .size(21.0)
                    .color(heading_color),
            );
            ui.add_space(2.0);
            continue;
        }
        if let Some(h2) = trimmed.strip_prefix("## ") {
            ui.label(
                egui::RichText::new(h2.trim())
                    .strong()
                    .size(23.0)
                    .color(heading_color),
            );
            ui.add_space(4.0);
            continue;
        }
        if let Some(h1) = trimmed.strip_prefix("# ") {
            ui.label(
                egui::RichText::new(h1.trim())
                    .strong()
                    .size(26.0)
                    .color(heading_color),
            );
            ui.add_space(6.0);
            continue;
        }

        let bullet_txt = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("・"));

        if let Some(item) = bullet_txt {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(14.0);
                ui.label(egui::RichText::new("•").strong().color(heading_color));
                render_inline_bold_line(ui, item.trim(), MIN_FONT_SIZE, dark_text);
            });
            ui.add_space(3.0);
        } else {
            ui.horizontal_wrapped(|ui| {
                render_inline_bold_line(ui, trimmed, MIN_FONT_SIZE, dark_text);
            });
            ui.add_space(4.0);
        }
    }
}

fn render_inline_bold_line(
    ui: &mut egui::Ui,
    line: &str,
    size: f32,
    color: egui::Color32,
) {
    ui.spacing_mut().item_spacing.x = 0.0;
    let mut rest = line;
    while let Some(start) = rest.find("**") {
        if start > 0 {
            ui.label(egui::RichText::new(&rest[..start]).size(size).color(color));
        }
        let after = &rest[start + 2..];
        if let Some(end) = after.find("**") {
            ui.label(
                egui::RichText::new(&after[..end])
                    .strong()
                    .size(size)
                    .color(color),
            );
            rest = &after[end + 2..];
        } else {
            ui.label(egui::RichText::new("**").size(size).color(color));
            rest = after;
            break;
        }
    }
    if !rest.is_empty() {
        ui.label(egui::RichText::new(rest).size(size).color(color));
    }
}

fn setup_cjk_fonts_and_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidate_paths = [
        r"C:\Windows\Fonts\msjh.ttc",
        r"C:\Windows\Fonts\mingliu.ttc",
        "/System/Library/Fonts/PingFang.ttc",
    ];

    for path in candidate_paths {
        if let Ok(font_data) = std::fs::read(path) {
            fonts
                .font_data
                .insert("cjk".to_owned(), egui::FontData::from_owned(font_data));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cjk".to_owned());
            break;
        }
    }
    ctx.set_fonts(fonts);
    apply_text_styles(ctx);
}

/// 字級與間距
fn apply_text_styles(ctx: &egui::Context) {
    // 裁示 46：淺色、深色佈景都要套用（egui 0.29 的 set_style 只改目前佈景；啟動時判定的佈景跟實際不同，字級曾沒生效、一般字只有 12.5）
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (egui::TextStyle::Small, egui::FontId::new(MIN_FONT_SIZE, egui::FontFamily::Proportional)),
            (egui::TextStyle::Body, egui::FontId::new(MIN_FONT_SIZE, egui::FontFamily::Proportional)),
            (egui::TextStyle::Button, egui::FontId::new(MIN_FONT_SIZE, egui::FontFamily::Proportional)),
            (egui::TextStyle::Monospace, egui::FontId::new(MIN_FONT_SIZE, egui::FontFamily::Monospace)),
            (egui::TextStyle::Heading, egui::FontId::new(28.0, egui::FontFamily::Proportional)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(12.0, 10.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
        style.spacing.interact_size.y = 36.0;
    });
}

#[cfg(test)]
mod text_style_tests {
    use super::{apply_text_styles, MIN_FONT_SIZE};
    use eframe::egui::{self, Theme};

    #[test]
    fn both_themes_get_min_font_size() {
        let ctx = egui::Context::default();
        apply_text_styles(&ctx);
        for theme in [Theme::Light, Theme::Dark] {
            let style = ctx.style_of(theme);
            for ts in [egui::TextStyle::Small, egui::TextStyle::Body, egui::TextStyle::Button, egui::TextStyle::Monospace] {
                assert_eq!(style.text_styles[&ts].size, MIN_FONT_SIZE, "{:?} {:?}", theme, ts);
            }
        }
    }
}
