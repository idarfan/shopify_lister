//! SEO-5 訪客分析分頁：整理好的報表入口（規格 SEO-5 節、Sidekick 附錄）。
//!
//! 資料來源三路，探勘結論（2026-12-13）：
//! - (a) 報表連結入口（本模組）：零憑證、立即可用，點連結在 9222 Chrome 開新分頁，
//!   用使用者已登入的 Shopify／Google 帳號看真數據。程式不抓、不存任何訪客資料。
//! - (b) GA4 Data API／Search Console API：需使用者在 Google Cloud 建專案、啟用 API、
//!   建 OAuth 用戶端並授權，憑證只能存本機。未啟用；介面預留見 `ApiAccess` 說明。
//! - (c) ShopifyQL API：需自訂 App 加 `read_reports` 等權限（現有只有
//!   `write_files`／`read_products`），且 sessions 資料集欄位與後台報表相同，
//!   拉進程式呈現的增益有限。未啟用。
//!
//! 連結只組裝、不驗證對方頁面內容；Shopify／GA4 改版時報表名稱可能變，
//! 每條連結都附「進去後找哪個報表」說明，不假裝深連結直達每一張表。

use crate::shopify::StoreConfig;
use anyhow::{anyhow, Result};
use serde::Serialize;

/// 一條報表連結
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReportLink {
    pub title: String,
    /// 資料來源：Shopify 內建／GA4／Search Console
    pub source: &'static str,
    /// 看什麼
    pub description: String,
    pub url: String,
    /// 進去後找哪個報表、更新頻率與限制
    pub note: String,
}

/// 分頁上的一個分區（對應使用者想看的項目）
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReportSection {
    pub title: &'static str,
    pub links: Vec<ReportLink>,
}

fn link(
    title: &str,
    source: &'static str,
    description: &str,
    url: String,
    note: &str,
) -> ReportLink {
    ReportLink {
        title: title.to_owned(),
        source,
        description: description.to_owned(),
        url,
        note: note.to_owned(),
    }
}

/// GA4 連結：有填資源 ID 就直達該資源，沒填開 GA4 首頁（使用者自己選資源）
fn ga4_url(config: &StoreConfig) -> String {
    let id = config.ga4_property_id.trim();
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
        format!(
            "https://analytics.google.com/analytics/web/#/p{}/reports/reportinghub",
            id
        )
    } else {
        "https://analytics.google.com/analytics/web/".to_owned()
    }
}

/// Search Console 成效報表連結（resource_id 要 URL 編碼）
fn search_console_url(config: &StoreConfig) -> String {
    let site = if config.search_console_site.trim().is_empty() {
        format!("https://{}.myshopify.com/", config.store_handle)
    } else {
        config.search_console_site.trim().to_owned()
    };
    format!(
        "https://search.google.com/search-console/performance/search-analytics?resource_id={}",
        percent_encode(&site)
    )
}

/// 只編碼網址參數裡非 unreserved 的字元（resource_id 用）
fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// 依商店設定組出全部分區與連結（商店代號已由設定檔驗證）
pub fn report_sections(config: &StoreConfig) -> Vec<ReportSection> {
    let reports = format!(
        "https://admin.shopify.com/store/{}/analytics/reports",
        config.store_handle
    );
    let ga4 = ga4_url(config);
    let gsc = search_console_url(config);
    vec![
        ReportSection {
            title: "到訪時間與流量總覽",
            links: vec![
                link(
                    "Shopify 報表：Sessions / Visitors over time",
                    "Shopify 內建",
                    "每天／每小時多少工作階段與訪客、趨勢變化",
                    reports.clone(),
                    "進「分析 → 報表」找 Sessions over time，可改以小時分組。後台數字近即時，完整彙總約延遲數小時。",
                ),
                link(
                    "GA4：報表首頁（即時與獲客總覽）",
                    "GA4",
                    "即時訪客、流量來源總覽、參與度",
                    ga4.clone(),
                    "即時報表看當下訪客；標準報表資料處理約 24–48 小時才完整。與 Shopify 工作階段數字不會完全一致（定義不同）。",
                ),
            ],
        },
        ReportSection {
            title: "裝置／作業系統／瀏覽器",
            links: vec![
                link(
                    "Shopify 報表：Sessions by device",
                    "Shopify 內建",
                    "裝置類型、作業系統與版本、瀏覽器與版本",
                    reports.clone(),
                    "找 Sessions by device，再加作業系統／瀏覽器維度；可另存自訂報表固定下來。手機具體型號 Shopify 看不到。",
                ),
                link(
                    "GA4：科技 → 技術詳情",
                    "GA4",
                    "瀏覽器、作業系統、裝置類別與型號欄位",
                    ga4.clone(),
                    "左側「報表 → 科技 → 技術詳情」，上方維度可切換瀏覽器／作業系統／裝置型號。",
                ),
            ],
        },
        ReportSection {
            title: "逐頁停留與到達頁",
            links: vec![
                link(
                    "Shopify 報表：Sessions by landing page",
                    "Shopify 內建",
                    "訪客先落在哪一頁、平均工作階段時間",
                    reports.clone(),
                    "找 Sessions by landing page。逐頁停留時間軸 Shopify 沒有，要看 GA4。",
                ),
                link(
                    "GA4：參與 → 網頁和畫面",
                    "GA4",
                    "每頁瀏覽次數、平均參與時間、參與率",
                    ga4.clone(),
                    "左側「報表 → 參與 → 網頁和畫面」。這是逐頁停留的主要來源。",
                ),
            ],
        },
        ReportSection {
            title: "搜尋字串",
            links: vec![
                link(
                    "Search Console：成效（查詢）",
                    "Search Console",
                    "Google 搜尋字詞、點擊、曝光、平均排名",
                    gsc,
                    "這是 Google 搜尋字串的唯一完整來源。資料延遲約 2–3 天；低量查詢會被省略，字詞不能對應到個別訪客。",
                ),
                link(
                    "Shopify 報表：Searches by search query",
                    "Shopify 內建",
                    "站內搜尋字詞，含無結果／無點擊的搜尋",
                    reports.clone(),
                    "找 Searches by search query。站內搜尋資料延遲最多 72 小時。",
                ),
            ],
        },
        ReportSection {
            title: "社群／參照來源",
            links: vec![
                link(
                    "Shopify 報表：Sessions by referrer",
                    "Shopify 內建",
                    "社群／網站來源，可加管道、媒介與 UTM 維度",
                    reports,
                    "找 Sessions by referrer，加 UTM 來源／媒介／活動維度。單篇貼文要靠 UTM 連結區分（下方產生器），沒帶 UTM 只看得到平台層級。",
                ),
                link(
                    "GA4：獲客 → 流量開發",
                    "GA4",
                    "來源／媒介、管道群組、活動（UTM）成效",
                    ga4,
                    "左側「報表 → 獲客 → 流量開發」，維度切換工作階段來源／媒介或活動。",
                ),
            ],
        },
    ]
}

/// 允許在 9222 Chrome 開啟的分析連結（只准三個官方後台，避免分頁被當任意開網址工具）
pub fn open_link_allowed(url: &str, store_handle: &str) -> bool {
    let shopify_prefix = format!("https://admin.shopify.com/store/{}/analytics", store_handle);
    url.starts_with(&shopify_prefix)
        || url.starts_with("https://analytics.google.com/analytics/web/")
        || url.starts_with("https://search.google.com/search-console/")
}

/// UTM 參數清理：小寫、只留英數與 `-_`，空白與其他字元換 `-`
fn utm_value(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_owned()
}

/// 團購文商店連結（帶 UTM）：只產生連結，不發佈、不寫入貼文範本。
/// `target` 可填商品 Handle（`jp-b0xxxx`）、站內路徑（`/products/...`、`/collections/all`）
/// 或完整本站網址。source 例 threads／x；medium 固定 social 時可留空。
pub fn utm_link(
    config: &StoreConfig,
    target: &str,
    source: &str,
    medium: &str,
    campaign: &str,
    content: &str,
) -> Result<String> {
    let base = format!("https://{}.myshopify.com", config.store_handle);
    let t = target.trim();
    let path = if t.is_empty() {
        "/".to_owned()
    } else if let Some(rest) = t.strip_prefix(&base) {
        if rest.is_empty() {
            "/".to_owned()
        } else {
            rest.to_owned()
        }
    } else if t.starts_with("http://") || t.starts_with("https://") {
        return Err(anyhow!(
            "只能產生本站（{}）的連結，請填商品 Handle 或站內路徑",
            base
        ));
    } else if t.starts_with('/') {
        t.to_owned()
    } else {
        format!("/products/{}", t)
    };
    let source = utm_value(source);
    if source.is_empty() {
        return Err(anyhow!("請填來源（例：threads、x）"));
    }
    let medium = {
        let m = utm_value(medium);
        if m.is_empty() {
            "social".to_owned()
        } else {
            m
        }
    };
    let campaign = utm_value(campaign);
    let content = utm_value(content);
    let sep = if path.contains('?') { '&' } else { '?' };
    let mut url = format!(
        "{}{}{}utm_source={}&utm_medium={}",
        base, path, sep, source, medium
    );
    if !campaign.is_empty() {
        url.push_str(&format!("&utm_campaign={}", campaign));
    }
    if !content.is_empty() {
        url.push_str(&format!("&utm_content={}", content));
    }
    Ok(url)
}

/// (b) 路預留介面說明：GA4 Data API／Search Console API 未啟用。
/// 要啟用需使用者自行申請（程式不內建任何金鑰）：
/// 1. Google Cloud 建專案，啟用 Google Analytics Data API 與 Search Console API。
/// 2. 建 OAuth 2.0 用戶端（桌面應用程式），用商店的 Google 帳號授權唯讀範圍。
/// 3. 用戶端 ID／密鑰與 refresh token 只存本機設定檔（不進版控）。
///
/// 完成後程式才能把逐頁停留、搜尋字串等拉進分頁呈現；在此之前用報表連結看。
pub const API_ACCESS_NOTE: &str = "GA4／Search Console 資料拉進程式呈現（API）尚未啟用：需先在 Google Cloud 建專案、啟用 Analytics Data API 與 Search Console API、建 OAuth 用戶端並授權，憑證只存本機。未申請前用上方連結看真數據即可。";

#[cfg(test)]
#[path = "analytics_tests.rs"]
mod tests;
