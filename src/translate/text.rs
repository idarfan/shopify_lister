//! 商品文字翻譯（translation-spec P4）：一件商品一次呼叫，處理商品特色、商品規格、商品說明三段。
//! 流程：檢查 ASIN → 寫入識別值 → 查快取（原文 hash＋識別值，D3）→ 需要時呼叫 Claude →
//! P2 驗證 → 一回來就存進 `translations`（D4）。有 error 標 failed，否則 draft。

use super::cli::{call, CliConfig};
use super::cli_classify::ErrorKind;
use super::prompt::wrap_source;
use super::schema::{parse_text_output, TextOutput};
use super::validate::{normalize, validate_text, Finding, Rule};
use crate::db::translation_store::{self as store, TranslationRecord};
use crate::models::{asin_from_url, normalize_amazon_url, ProductIds};
use anyhow::Context;
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::path::Path;

/// P7 裁示 1：自動重翻遇到使用者改過的段落時的提醒（審閱頁「⚠️ 提醒」顯示；使用者再改或還原時清掉）
pub(crate) const KEPT_EDIT_NOTE: &str = "這段重新翻譯了（原文有變動或上次沒翻完），畫面仍用你的修改；請比對新的機器譯文，要改用新譯文請按「↩ 還原機器譯文」";

/// 給 `--json-schema`：三段譯文＋五個 SEO 欄位，不可多也不可少
pub const TEXT_SCHEMA: &str = r#"{"type":"object","properties":{"features":{"type":"string"},"specs":{"type":"string"},"description":{"type":"string"},"title_zh":{"type":"string"},"seo_title":{"type":"string"},"seo_description":{"type":"string"},"handle_keywords":{"type":"string"},"tags":{"type":"array","items":{"type":"string"}}},"required":["features","specs","description","title_zh","seo_title","seo_description","handle_keywords","tags"],"additionalProperties":false}"#;

const INSTRUCTIONS: &str = "把下面三個資料區段裡的日文商品資料，翻成台灣慣用的繁體中文，分別放進 JSON 的 features、specs、description。
規則：
1. 用台灣慣用詞（例：影片，不寫視頻）；只用繁體字，不可出現簡體字；「万」一律寫成「萬」。
2. 保留 Markdown 結構：清單符號「- 」、粗體「**…**」、標題層級、行的數量與順序都照原文。
3. 數字、型號（英數字串）、英文單位維持原樣，不換算、不省略、不四捨五入；全形英數可改成半形。
   原文的阿拉伯數字一律保留為阿拉伯數字，不可改寫成國字（例：「１個」寫「1 個」，不寫「一個」）。
4. 品牌、商品名稱的片假名要譯成中文，或改用該品牌的英文原名；譯文不可留下任何平假名或片假名。
5. 空白的區段回傳空字串。只輸出譯文，不加任何說明。
另外依 title 區段的原標題與三段原文，產出五個 SEO 欄位：
6. title_zh：繁中商品標題，60 字以內。開頭放台灣一般消費者搜尋這類商品時最常打的叫法（通用品名或俗稱，例：「一氧化碳偵測器」，不寫日文直譯的「一酸化碳檢測器」；「化妝刷」不寫生造詞），後面接關鍵規格或用途。品牌可有可無：不是台灣人會拿來搜尋的品牌就不必放，要放也放在品名後面。
7. seo_title：搜尋結果標題，同樣以一般消費者慣用的叫法開頭，60 字以內，不可與 title_zh 整句相同（可多帶一個規格或用途詞）。
8. seo_description：一到兩句完整句子（是什麼、給誰用、一個具體規格），70～160 字，不含價格與運費。要自然帶到同一商品的另一個常見叫法，讓兩種搜尋詞都涵蓋（例：標題用「一氧化碳偵測器」，描述就寫到「一氧化碳警報器」）；這段也會放在商品說明開頭。
9. handle_keywords：3～6 個小寫英文字以 - 連接（品牌英文名可用）。規格字（例：12v、25a、300ml）也算一個字，合計不可超過 6 個；優先放品牌和品名。
10. tags：5～8 個繁中標籤（品類、用途、材質、產地），每個 20 字以內、不重複。
SEO 規則：只能用原文事實重組，不可新增功效宣稱；用台灣人搜尋的詞（例：「化妝刷」不用生造詞）；不可出現進貨來源字樣（Amazon、樂天等）；不可留假名或簡體字。";

/// 商品說明的三個段落（標題由爬蟲產生，本身已是中文，不送去翻譯）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Features,
    Specs,
    Description,
}

impl Section {
    pub const ALL: [Section; 3] = [Section::Features, Section::Specs, Section::Description];

    /// `translations.section` 的值，也是 JSON 欄位名
    pub fn key(self) -> &'static str {
        match self {
            Section::Features => "features",
            Section::Specs => "specs",
            Section::Description => "description",
        }
    }

    fn heading(self) -> &'static str {
        match self {
            Section::Features => "## 商品特色",
            Section::Specs => "## 商品規格",
            Section::Description => "## 商品說明",
        }
    }

    fn pick(self, output: &TextOutput) -> &str {
        match self {
            Section::Features => &output.features,
            Section::Specs => &output.specs,
            Section::Description => &output.description,
        }
    }
}

/// 依爬蟲的三個標題切段（`amazon::parse::build_description`）；空的段落不列出
pub fn split_sections(description_text: &str) -> Vec<(Section, String)> {
    let mut parts: Vec<(Section, Vec<&str>)> = Vec::new();
    for line in description_text.lines() {
        match Section::ALL.iter().find(|s| line.trim() == s.heading()) {
            Some(section) => parts.push((*section, Vec::new())),
            None => {
                if let Some((_, lines)) = parts.last_mut() {
                    lines.push(line);
                }
            }
        }
    }
    parts
        .into_iter()
        .map(|(section, lines)| (section, lines.join("\n").trim().to_owned()))
        .filter(|(_, body)| !body.is_empty())
        .collect()
}

/// 原文 NFKC 正規化後的 sha256（P1 `source_hash`）
pub fn source_hash(text: &str) -> String {
    Sha256::digest(normalize(text).as_bytes()).iter().map(|b| format!("{:02x}", b)).collect()
}

/// 一件商品的翻譯工作；`ids` 為 None 表示沒有重新抓頁面（快取命中或重翻），不比對識別值
#[derive(Debug, Clone)]
pub struct TextJob {
    pub source_url: String,
    /// 抓到的日文原標題（SEO 產出 title_zh 的來源）
    pub title: String,
    pub description_text: String,
    pub ids: Option<ProductIds>,
    /// 重翻：忽略快取
    pub force: bool,
}

/// 結果摘要（狀態列用）
#[derive(Debug, Default, PartialEq)]
pub struct TextOutcome {
    /// 有沒有呼叫 Claude
    pub called: bool,
    pub reused: usize,
    pub drafts: usize,
    pub failed: usize,
    /// 和上次翻譯時不同的識別值
    pub mismatches: Vec<&'static str>,
    /// SEO 產出不合格的項目與原因（全部合格或未呼叫時 None）；只有那幾項走備援（T2）
    pub seo_error: Option<String>,
    /// SEO 產出自動修正的說明（網址關鍵字截成前 6 個字）
    pub seo_notes: Vec<String>,
    /// 三段都沿用、只補產生中文標題與 SEO
    pub seo_only: bool,
    /// 缺 SEO，但今天自動補產生已失敗過：不再自動試（使用者 2026-12-17 裁示），要按「重翻」
    pub seo_skipped_today: bool,
    /// 呼叫失敗時的錯誤種類與訊息
    pub cli_error: Option<(ErrorKind, String)>,
    /// Claude 執行次數（含重試）與額度換算金額（Pro 方案不另收費）
    pub attempts: u32,
    pub cost_usd: f64,
}

impl TextOutcome {
    pub fn status_line(&self) -> String {
        let changed = if self.mismatches.is_empty() {
            String::new()
        } else {
            format!("（{} 與上次不同，已重翻）", self.mismatches.join("、"))
        };
        if let Some((kind, message)) = &self.cli_error {
            return match kind {
                ErrorKind::Offline => format!("⚠️ 目前無法連線，商品文字待翻譯（已存成 pending）：{}", message),
                _ => format!("❌ 翻譯失敗{}：{}", changed, message),
            };
        }
        if !self.called && self.seo_skipped_today {
            return format!(
                "♻️ 沿用既有翻譯 {} 段；今天補產生中文標題與 SEO 已失敗過，不再自動試，要再試請按「重翻」",
                self.reused
            );
        }
        if !self.called {
            return format!("♻️ 沿用既有翻譯 {} 段（原文與識別值都沒變，未呼叫 Claude）", self.reused);
        }
        // T2：只有不合格的那幾項改用備援，其他照用；網址關鍵字截短也要說
        let mut seo_note = match &self.seo_error {
            Some(e) => format!("（SEO 這幾項不合格、改用備援，其他照用：{}）", e),
            None => String::new(),
        };
        for n in &self.seo_notes {
            seo_note.push_str(&format!("（{}）", n));
        }
        if self.seo_only {
            let head = if self.seo_error.is_some() { "⚠️ 補產生中文標題與 SEO 有項目未成功" } else { "✅ 已補產生中文標題與 SEO" };
            return format!(
                "{}{}；沿用既有翻譯 {} 段，未改動（Claude 執行 {} 次，額度約 US${:.2}，Pro 方案不另收費）",
                head, seo_note, self.reused, self.attempts, self.cost_usd
            );
        }
        if self.failed > 0 {
            return format!(
                "❌ 翻譯驗證未通過 {} 段、待審 {} 段{}{}（原因已存檔，可按「重翻」）",
                self.failed, self.drafts, changed, seo_note
            );
        }
        // T2：SEO 有項目改用備援時標 ⚠️，不再看起來像全部成功
        let head = if self.seo_error.is_some() { "⚠️ 已翻成繁中並存檔，但 SEO 有項目沒產生成功" } else { "✅ 已翻成繁中並存檔" };
        format!(
            "{}：待審 {} 段、沿用 {} 段{}{}（Claude 執行 {} 次，額度約 US${:.2}，Pro 方案不另收費）",
            head, self.drafts, self.reused, changed, seo_note, self.attempts, self.cost_usd
        )
    }
}

/// 需要翻的段落
struct Todo {
    section: Section,
    source: String,
    hash: String,
    /// 舊翻譯仍有效（只是被要求重翻）：呼叫失敗時保留舊翻譯，不覆蓋
    keep_on_failure: bool,
    /// P7 裁示 1：自動重翻（不是「重翻」按鈕）遇到使用者改過的段落，保留修改；這裡是那段修改
    kept_edit: Option<String>,
}

struct Plan {
    product_key: String,
    todo: Vec<Todo>,
    reused: usize,
    mismatches: Vec<&'static str>,
    /// 三段都沿用、但這件商品還沒有中文標題／SEO：只請 Claude 補產生 SEO，三段譯文不動
    seo_only: bool,
    /// seo_only 時給 Claude 當產 SEO 依據的原文（不存檔）
    seo_context: Vec<(Section, String)>,
    seo_skipped_today: bool,
}

/// 補產生 SEO 失敗紀錄（app_kv_cache，值＝當地日期）；同一件商品當天只自動試一次
fn seo_fail_key(product_key: &str) -> String {
    format!("seo_only_failed:{}", product_key)
}

fn seo_failed_today(conn: &Connection, product_key: &str) -> anyhow::Result<bool> {
    let hit = conn
        .query_row(
            "SELECT 1 FROM app_kv_cache WHERE k = ?1 AND v = date('now', 'localtime')",
            [seo_fail_key(product_key)],
            |_| Ok(()),
        )
        .optional()?;
    Ok(hit.is_some())
}

fn record_seo_result(conn: &Connection, product_key: &str, failed: bool) -> anyhow::Result<()> {
    if failed {
        conn.execute(
            "INSERT INTO app_kv_cache (k, v, updated_at) VALUES (?1, date('now', 'localtime'), datetime('now'))
             ON CONFLICT(k) DO UPDATE SET v = excluded.v, updated_at = excluded.updated_at",
            [seo_fail_key(product_key)],
        )?;
    } else {
        conn.execute("DELETE FROM app_kv_cache WHERE k = ?1", [seo_fail_key(product_key)])?;
    }
    Ok(())
}

/// 網址 ASIN 與頁面 ASIN 都有、又不同時報錯，不翻譯（D3）
fn check_asin(source_url: &str, ids: Option<&ProductIds>) -> Result<Option<String>, String> {
    let url_asin = asin_from_url(source_url);
    match (url_asin.as_deref(), ids.and_then(|i| i.asin.as_deref())) {
        (Some(u), Some(p)) if u != p => Err(format!("❌ 網址 ASIN {} 與頁面 ASIN {} 不同，不翻譯；請確認網址", u, p)),
        _ => Ok(url_asin),
    }
}

fn plan(conn: &Connection, job: &TextJob) -> anyhow::Result<Plan> {
    let product_key = normalize_amazon_url(&job.source_url);
    let url_asin = asin_from_url(&job.source_url);
    let mismatches = match (&job.ids, store::load_ids(conn, &product_key)?) {
        (Some(current), Some(stored)) => store::id_mismatches(&stored, current),
        _ => Vec::new(),
    };
    let ids = job.ids.clone().unwrap_or(ProductIds { asin: url_asin, ..ProductIds::default() });
    store::upsert_product(conn, &product_key, &job.source_url, &ids)?;

    let mut todo = Vec::new();
    let mut reused = 0;
    let sections = split_sections(&job.description_text);
    for (section, source) in &sections {
        let hash = source_hash(source);
        let still_valid = store::cached_section(conn, &product_key, section.key())?
            .is_some_and(|c| c.source_hash == hash && (c.status == "draft" || c.status == "approved"))
            && mismatches.is_empty();
        if still_valid && !job.force {
            reused += 1;
        } else {
            let kept_edit = if job.force { None } else { store::edited_translation(conn, &product_key, section.key())? };
            todo.push(Todo { section: *section, source: source.clone(), hash, keep_on_failure: still_valid, kept_edit });
        }
    }
    // 舊快取（SEO-2 之前翻的，或當次 SEO 不合格）沒有中文標題／SEO：三段沿用，另外補產生 SEO
    let seo_missing = todo.is_empty()
        && !sections.is_empty()
        && crate::db::product_seo_store::load_product_seo(conn, &product_key)?.is_none();
    let seo_skipped_today = seo_missing && seo_failed_today(conn, &product_key)?;
    let seo_only = seo_missing && !seo_skipped_today;
    let seo_context = if seo_only { sections } else { Vec::new() };
    Ok(Plan { product_key, todo, reused, mismatches, seo_only, seo_context, seo_skipped_today })
}

fn build_prompt(plan: &Plan, title: &str) -> String {
    let mut blocks = vec![wrap_source("title", title)];
    blocks.extend(Section::ALL.iter().map(|s| {
        let todo = plan.todo.iter().find(|t| t.section == *s).map(|t| t.source.as_str());
        let context = plan.seo_context.iter().find(|(c, _)| c == s).map(|(_, src)| src.as_str());
        wrap_source(s.key(), todo.or(context).unwrap_or(""))
    }));
    format!("{}\n\n{}", INSTRUCTIONS, blocks.join("\n"))
}

fn report_for(source: &str, translation: &str) -> super::validate::Report {
    let mut report = validate_text(source, translation);
    if translation.trim().is_empty() {
        report.errors.push(Finding::new(Rule::Schema, "原文有內容，譯文卻是空的".to_owned()));
    }
    report
}

/// 翻譯回來：每段經 P2 驗證後存檔；SEO 五欄逐項檢查（T2），合格的存 product_seo、不合格的存空字串走備援；
/// 回傳（draft 數, failed 數, SEO 不合格原因, SEO 自動修正說明）
fn save_output(conn: &Connection, plan: &Plan, output: &TextOutput, model: &str) -> anyhow::Result<SavedOutput> {
    let (mut drafts, mut failed) = (0, 0);
    for t in &plan.todo {
        let zh = t.section.pick(output);
        // 保留修改時，畫面用的是使用者的修改：驗證它對新原文，並加一則提醒請使用者比對新譯文
        let mut report = report_for(&t.source, t.kept_edit.as_deref().unwrap_or(zh));
        if t.kept_edit.is_some() {
            report.warnings.push(Finding::new(Rule::Edited, KEPT_EDIT_NOTE.to_owned()));
        }
        let error = report.errors.iter().map(|f| f.message.as_str()).collect::<Vec<_>>().join("；");
        let status = if report.has_errors() { "failed" } else { "draft" };
        if report.has_errors() { failed += 1 } else { drafts += 1 }
        store::save_translation_with(conn, &TranslationRecord {
            product_key: &plan.product_key,
            section: t.section.key(),
            source_hash: &t.hash,
            source_text: &t.source,
            raw_translation: Some(zh),
            status,
            warnings_json: &serde_json::to_string(&report.warnings)?,
            error: (!error.is_empty()).then_some(error.as_str()),
            model,
        }, t.kept_edit.is_some())?;
    }
    let seo = super::seo::check_seo(output);
    if seo.all_dropped() {
        crate::db::product_seo_store::delete_product_seo(conn, &plan.product_key)?;
    } else {
        crate::db::product_seo_store::save_product_seo(conn, &plan.product_key, &crate::db::product_seo_store::ProductSeo {
            title_zh: seo.title_zh.clone(),
            seo_title: seo.seo_title.clone(),
            seo_description: seo.seo_description.clone(),
            handle_keywords: seo.handle_keywords.clone(),
            tags: seo.tags.clone(),
        }, model)?;
    }
    let seo_error = (!seo.dropped.is_empty()).then(|| seo.dropped.join("；"));
    Ok((drafts, failed, seo_error, seo.notes))
}

type SavedOutput = (usize, usize, Option<String>, Vec<String>);

/// 呼叫失敗：離線存 pending（等連線恢復），其他存 failed；舊翻譯仍有效的段落不覆蓋
fn save_failure(conn: &Connection, plan: &Plan, kind: ErrorKind, message: &str, model: &str) -> anyhow::Result<()> {
    let status = if kind == ErrorKind::Offline { "pending" } else { "failed" };
    for t in plan.todo.iter().filter(|t| !t.keep_on_failure) {
        if t.kept_edit.is_some() {
            // P7 裁示 6：有使用者修改的段落只標失敗，舊機器譯文與修改都留著（「↩ 還原」回到舊譯文）
            store::mark_call_failed(conn, &plan.product_key, t.section.key(), status, message)?;
            continue;
        }
        store::save_translation(conn, &TranslationRecord {
            product_key: &plan.product_key,
            section: t.section.key(),
            source_hash: &t.hash,
            source_text: &t.source,
            raw_translation: None,
            status,
            warnings_json: "[]",
            error: Some(message),
            model,
        })?;
    }
    Ok(())
}

fn open(db_path: &Path) -> Result<Connection, String> {
    crate::db::open_db(db_path).map_err(|e| format!("❌ 開啟資料庫失敗：{:#}", e))
}

/// 翻譯一件商品的文字。DB 連線只在呼叫 Claude 前後開啟，不跨越等待（背景 task 需要 Send）。
pub async fn translate_text(
    db_path: &Path,
    config: &CliConfig,
    job: &TextJob,
    on_status: impl Fn(String),
) -> Result<TextOutcome, String> {
    check_asin(&job.source_url, job.ids.as_ref())?;
    let plan = {
        let conn = open(db_path)?;
        plan(&conn, job).map_err(|e| format!("❌ 讀寫翻譯快取失敗：{:#}", e))?
    };
    let mut outcome =
        TextOutcome { reused: plan.reused, mismatches: plan.mismatches.clone(), seo_only: plan.seo_only,
        seo_skipped_today: plan.seo_skipped_today,
        ..Default::default()
    };
    if plan.todo.is_empty() && !plan.seo_only {
        return Ok(outcome);
    }
    on_status(if plan.seo_only {
        "⏳ 這件商品還沒有中文標題與 SEO，正在請 Claude 補產生（已翻好的段落不動）...".to_owned()
    } else {
        format!("⏳ 正在請 Claude 翻譯商品文字（{} 段）...", plan.todo.len())
    });
    outcome.called = true;
    let result = call(config, &build_prompt(&plan, &job.title), Some(TEXT_SCHEMA), parse_text_output).await;
    let conn = open(db_path)?;
    let saved = match result {
        Ok(ok) => {
            outcome.attempts = ok.attempts;
            outcome.cost_usd = ok.cost_usd;
            save_output(&conn, &plan, &ok.value, &config.model).map(|(d, f, seo_error, seo_notes)| {
                outcome.drafts = d;
                outcome.failed = f;
                outcome.seo_error = seo_error;
                outcome.seo_notes = seo_notes;
            })
        }
        Err(fail) => {
            outcome.attempts = fail.attempts;
            let message = format!("{}（{}）", fail.kind.hint(), fail.message);
            let saved = save_failure(&conn, &plan, fail.kind, &message, &config.model);
            outcome.cli_error = Some((fail.kind, message));
            saved
        }
    };
    saved.context("翻譯結果存檔失敗").map_err(|e| format!("❌ {:#}", e))?;
    // 斷線沒花額度，不算當天那一次（S2 r1 質詢 4，使用者裁示）
    let offline = matches!(outcome.cli_error, Some((ErrorKind::Offline, _)));
    if !offline && (plan.seo_only || (outcome.cli_error.is_none() && outcome.seo_error.is_none())) {
        let failed = outcome.cli_error.is_some() || outcome.seo_error.is_some();
        record_seo_result(&conn, &plan.product_key, failed)
            .context("補產生 SEO 紀錄存檔失敗")
            .map_err(|e| format!("❌ {:#}", e))?;
    }
    Ok(outcome)
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
