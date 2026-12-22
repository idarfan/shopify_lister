//! 開場白（x-post-spec 裁示 72，P50）：文字翻譯成功後，請 Claude 依譯好的標題、特色、規格
//! 寫 2～3 句「人話」，放在 X／Threads 團購文最上面。寫出來的先用 `check_opener` 檢查，不合格不存。

use super::cli::{call, CliConfig};
use super::text::source_hash;
use super::validate::{check_kana_pub, normalize, Finding, Rule};
use crate::db::opener_store::{auto_decision, load_opener, save_generated, AutoDecision};
use serde::Deserialize;
use std::path::Path;

pub const OPENER_SCHEMA: &str =
    r#"{"type":"object","properties":{"opener":{"type":"string"}},"required":["opener"],"additionalProperties":false}"#;
pub const MIN_CHARS: usize = 30;
pub const MAX_CHARS: usize = 120;
/// 誇大詞（裁示 72）：「最怕」這類描述情境的「最」不在內
pub const EXAGGERATIONS: [&str; 9] = ["最強", "最好", "最佳", "最便宜", "最划算", "第一", "保證", "神器", "100%"];
/// 固定擋下的字串（另加設定檔的 forbidden_words）
pub const BANNED: [&str; 4] = ["http", "NT$", "團購", "#"];

/// 寫開場白的輸入：都用使用者改過後的版本；不含價格
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OpenerInput {
    pub title_zh: String,
    pub features: String,
    pub specs: String,
}

impl OpenerInput {
    pub fn hash(&self) -> String {
        source_hash(&format!("{}\n\u{1f}\n{}\n\u{1f}\n{}", self.title_zh, self.features, self.specs))
    }

    pub fn is_empty(&self) -> bool {
        self.features.trim().is_empty() && self.specs.trim().is_empty()
    }
}

pub fn build_prompt(input: &OpenerInput, forbidden: &[String]) -> String {
    let forbidden = if forbidden.is_empty() { "（無）".to_owned() } else { forbidden.join("、") };
    format!(
        "你是台灣的團購小編。請依下面的商品資料，替這件商品的團購貼文寫一段開場白。開場白放在貼文最上面，要讓滑到的人想停下來看。

規則：
1. 2～3 句，合計 {MIN_CHARS}～{MAX_CHARS} 字。
2. 依序寫：一個使用情境（什麼時候會用到、沒有它會遇到什麼麻煩）；一個從「商品特色」或「商品規格」挑出的具體賣點；最後一句問讀者的問句，用全形「？」結尾（不要用半形 ?）。
3. 台灣口語，只用繁體字。不用 emoji，不用 # 或 ＃ 主題標籤。
4. 只寫商品資料裡有的事：不編功效、不編數字。數字只能用商品資料裡出現過的。
5. 不寫價格、「NT$」、「元」、「團購」，不放網址。
6. 不用誇大詞：{exag}。「最怕」這類描述情境的說法可以用。
7. 不用下列詞：{forbidden}
8. 不可出現平假名或片假名。

範例（只示範口氣，內容要依這件商品的資料寫，不可照抄）：
停電時最怕手電筒剛好沒電。這顆三菱的露營燈 3 號、4 號電池都能用，家裡剩哪種電池就塞哪種，不用另外囤專用電池。你家防災包裡現在放的是幾號電池？

商品名稱：{title}

商品特色：
{features}

商品規格：
{specs}

只回傳 JSON：{{\"opener\": \"開場白\"}}",
        exag = EXAGGERATIONS.join("、"),
        title = input.title_zh.trim(),
        features = input.features.trim(),
        specs = input.specs.trim(),
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenerOutput {
    opener: String,
}

pub fn parse_opener_output(json: &str) -> Result<String, Finding> {
    serde_json::from_str::<OpenerOutput>(json)
        .map(|o| o.opener.trim().to_owned())
        .map_err(|e| Finding::new(Rule::Schema, format!("開場白結果格式不符：{}", e)))
}

/// 裁示 72 的機器檢查；不合格回傳第一條原因。
/// 禁用字串比對前先 NFKC（全形 `＃`、`ＮＴ＄`、`１００％` 一起擋）；問號用原文判斷（半形 `?` 刻意擋下）。
pub fn check_opener(text: &str, input: &OpenerInput, forbidden: &[String]) -> Result<(), String> {
    let text = text.trim();
    let chars = text.chars().filter(|c| *c != '\n' && *c != '\r').count();
    if !(MIN_CHARS..=MAX_CHARS).contains(&chars) {
        return Err(format!("字數 {chars}，要 {MIN_CHARS}～{MAX_CHARS} 字"));
    }
    if !text.ends_with('？') {
        return Err("最後一句要用全形「？」結尾".to_owned());
    }
    let norm = normalize(text);
    let lower = norm.to_lowercase();
    let listed = BANNED.iter().chain(EXAGGERATIONS.iter()).map(|s| s.to_string()).chain(forbidden.iter().map(|w| normalize(w)));
    for word in listed {
        if !word.is_empty() && lower.contains(&word.to_lowercase()) {
            return Err(format!("不可出現「{word}」"));
        }
    }
    if yuan_after_digits(&norm) {
        return Err("不可寫價格（數字接「元」）".to_owned());
    }
    if let Some(c) = text.chars().find(|c| crate::xpost::threads::is_emoji(*c)) {
        return Err(format!("不可用 emoji（{c}）"));
    }
    if let Some(f) = check_kana_pub(text) {
        return Err(f.message);
    }
    let known = digit_runs(&normalize(&format!("{}\n{}\n{}", input.title_zh, input.features, input.specs)));
    if let Some(n) = digit_runs(&norm).into_iter().find(|n| !known.contains(n)) {
        return Err(format!("數字「{n}」在商品資料裡找不到"));
    }
    Ok(())
}

/// 每一段連續的阿拉伯數字（`3.5` → `3`、`5`）；呼叫端先 NFKC
fn digit_runs(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

/// 「元」前面（跳過空白與逗號）是數字；「元素」「單元」不算
fn yuan_after_digits(norm: &str) -> bool {
    let chars: Vec<char> = norm.chars().collect();
    chars.iter().enumerate().filter(|(_, c)| **c == '元').any(|(i, _)| {
        chars[..i].iter().rev().find(|c| !matches!(c, ' ' | ',' | '，')).is_some_and(|c| c.is_ascii_digit())
    })
}

/// 裁示 72：這次真的有譯出新段落、而且呼叫沒失敗，才在翻譯後自動寫開場白（快取命中、舊商品不自動補寫）
pub fn should_write_opener(outcome: &super::text::TextOutcome) -> bool {
    outcome.drafts > 0 && outcome.cli_error.is_none()
}

/// 產生開場白的結果（狀態列用）
#[derive(Debug, PartialEq)]
pub enum OpenerOutcome {
    Saved(String),
    /// 輸入沒變，沒有重寫
    Unchanged,
    /// 使用者改過或清空過，沒有重寫
    KeptEdited,
    /// 沒有譯好的特色與規格
    NoInput,
    /// 檢查不合格（原因），沒有存
    Rejected(String),
    /// 呼叫 Claude 失敗（原因）
    Failed(String),
}

impl OpenerOutcome {
    /// 接在翻譯狀態列後面的提示；None＝不用提
    pub fn note(&self) -> Option<String> {
        match self {
            Self::Saved(_) => Some("✍️ 已寫好開場白".to_owned()),
            Self::Unchanged | Self::NoInput => None,
            Self::KeptEdited => Some("ℹ️ 開場白是你改過的，沒有重寫".to_owned()),
            Self::Rejected(why) | Self::Failed(why) => Some(format!("⚠️ 開場白沒寫成：{}", why)),
        }
    }

    pub fn is_warning(&self) -> bool {
        matches!(self, Self::Rejected(_) | Self::Failed(_))
    }
}

/// 讀這件商品寫開場白的輸入（特色、規格用 effective()，標題取 product_seo.title_zh）
pub fn load_input(conn: &rusqlite::Connection, product_key: &str) -> anyhow::Result<OpenerInput> {
    let sections = crate::db::translation_store::load_sections(conn, product_key)?;
    let text = |name: &str| sections.iter().find(|s| s.section == name).map(|s| s.effective().to_owned()).unwrap_or_default();
    let title_zh = crate::db::product_seo_store::load_product_seo(conn, product_key)?.map(|s| s.title_zh).unwrap_or_default();
    Ok(OpenerInput { title_zh, features: text("features"), specs: text("specs") })
}

/// `force`＝使用者按按鈕（不看 auto_decision，確認框由前端處理）；否則是翻譯後的自動產生
pub async fn generate_opener(
    db_path: &Path,
    config: &CliConfig,
    product_key: &str,
    forbidden: &[String],
    force: bool,
) -> Result<OpenerOutcome, String> {
    let open = || crate::db::open_db(db_path).map_err(|e| format!("❌ 開啟資料庫失敗：{:#}", e));
    let (input, decision) = {
        let conn = open()?;
        let input = load_input(&conn, product_key).map_err(|e| format!("❌ 讀取開場白資料失敗：{:#}", e))?;
        let stored = load_opener(&conn, product_key).map_err(|e| format!("❌ {:#}", e))?;
        (input.clone(), auto_decision(stored.as_ref(), &input.hash()))
    };
    if input.is_empty() {
        return Ok(OpenerOutcome::NoInput);
    }
    if !force {
        match decision {
            AutoDecision::Unchanged => return Ok(OpenerOutcome::Unchanged),
            AutoDecision::KeepEdited => return Ok(OpenerOutcome::KeptEdited),
            AutoDecision::Generate => {}
        }
    }
    let text = match call(config, &build_prompt(&input, forbidden), Some(OPENER_SCHEMA), parse_opener_output).await {
        Ok(ok) => ok.value,
        Err(fail) => return Ok(OpenerOutcome::Failed(format!("{}（{}）", fail.kind.hint(), fail.message))),
    };
    if let Err(why) = check_opener(&text, &input, forbidden) {
        return Ok(OpenerOutcome::Rejected(format!("{}；Claude 寫的是「{}」", why, text)));
    }
    let conn = open()?;
    save_generated(&conn, product_key, &input.hash(), &text, &config.model).map_err(|e| format!("❌ {:#}", e))?;
    Ok(OpenerOutcome::Saved(text))
}

#[cfg(test)]
#[path = "opener_tests.rs"]
mod tests;
