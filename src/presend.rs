//! 上架欄位 P4：送出前檢查（不連線的純判斷）。網頁填寫、CSV 匯出在連到 Shopify 之前都要經過這裡。
//!
//! - 廠商空白或禁止值、類別沒選 → 擋下並標示欄位。
//! - 來源字樣（P4 決定 1）：先照 P3 自動刪；刪完送出的內容仍含來源編號或字樣，或原文有
//!   Amazon 網址的圖片／連結（刪掉會留下壞掉的 `src=""`）→ 擋下並列出欄位與位置。
//! - 條碼檢查碼不對 → 清空並提醒，不擋（只有 CSV 會送條碼）。
//! - 標題、SEO 標題（T2）與說明、SEO 描述、標籤、圖片替代文字（T3）有假名 → 擋下並列出位置。
//! - 一次列出全部問題。

use crate::category::Category;
use crate::source_scrub::has_source;

/// T2 裁示 4：標題、SEO 標題有假名就擋（沒有中文標題時 61 欄是日文原標題）
pub const TITLE_FIELDS: [&str; 4] = ["標題", "SEO 標題", "CSV Title", "CSV SEO Title"];

/// 平假名、片假名（含長音「ー」與半形片假名）；中點「・」不算
pub fn has_kana(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '\u{3041}'..='\u{309F}' | '\u{30A0}'..='\u{30FA}' | '\u{30FC}'..='\u{30FF}' | '\u{FF66}'..='\u{FF9F}'))
}

fn kana_title_problem(t: &SentText) -> Option<String> {
    if !TITLE_FIELDS.contains(&t.field.as_str()) || !has_kana(&t.sent) {
        return None;
    }
    let head: String = t.sent.chars().take(30).collect();
    Some(format!(
        "「{}」還是日文（{}…），中文標題沒產生成功：請到「翻譯審閱」按「重翻」，或手動填 61 欄 #02 標題與 #44 SEO 標題",
        t.field, head
    ))
}

/// T3 決定 2：顧客看得到的內文欄位（網頁欄名完全相同；CSV 看欄名結尾，含第 N 張圖那幾列）
const BODY_FIELDS_WEB: [&str; 3] = ["描述", "SEO 描述", "標籤"];
const BODY_CSV_HEADERS: [&str; 4] = ["Body (HTML)", "SEO Description", "Tags", "Image Alt Text"];
const KANA_SPOTS_SHOWN: usize = 3;
const KANA_SPOT_MAX_CHARS: usize = 30;

fn is_body_field(field: &str) -> bool {
    BODY_FIELDS_WEB.contains(&field)
        || (field.starts_with("第 ") && field.ends_with("張圖的替代文字"))
        || (field.starts_with("CSV ") && BODY_CSV_HEADERS.iter().any(|h| field.ends_with(h)))
}

/// 以空白與 HTML 標記的 `<`、`>` 切段，含假名的每一段算一處；太長只留前 30 字
fn kana_spots(s: &str) -> Vec<String> {
    s.split(|c: char| c.is_whitespace() || c == '<' || c == '>')
        .filter(|seg| has_kana(seg))
        .map(|seg| {
            let head: String = seg.chars().take(KANA_SPOT_MAX_CHARS).collect();
            if seg.chars().count() > KANA_SPOT_MAX_CHARS { format!("{}…", head) } else { head }
        })
        .collect()
}

fn kana_body_problem(t: &SentText) -> Option<String> {
    if !is_body_field(&t.field) || !has_kana(&t.sent) {
        return None;
    }
    let spots = kana_spots(&t.sent);
    let shown: Vec<String> = spots.iter().take(KANA_SPOTS_SHOWN).map(|s| format!("「{}」", s)).collect();
    Some(format!(
        "「{}」還是日文（共 {} 處：{}），說明沒換成中文：請到「翻譯審閱」，已翻好但沒送出就按「送出」；沒翻好就按「重翻」再按「送出」",
        t.field,
        spots.len(),
        shown.join("、")
    ))
}

/// 一個要送出的文字欄位：`raw` 是清理前、`sent` 是清理後實際送出的值
#[derive(Debug, Clone, PartialEq)]
pub struct SentText {
    pub field: String,
    pub raw: String,
    pub sent: String,
}

/// 檢查結果；`blocks` 不是空的就不送出
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Presend {
    pub blocks: Vec<String>,
    pub warnings: Vec<String>,
}

impl Presend {
    /// 擋下時的狀態列文字（全部問題一次列出）
    pub fn block_message(&self) -> Option<String> {
        if self.blocks.is_empty() {
            return None;
        }
        let list: Vec<String> = self.blocks.iter().enumerate().map(|(i, b)| format!("{}. {}", i + 1, b)).collect();
        Some(format!("⛔ 送出前檢查沒通過，沒有連到 Shopify（共 {} 項）：{}", self.blocks.len(), list.join("　")))
    }

    pub fn into_result(self) -> Result<Vec<String>, String> {
        match self.block_message() {
            Some(msg) => Err(msg),
            None => Ok(self.warnings),
        }
    }
}

const MSG_NO_CATEGORY: &str = "類別沒選：請在 61 欄 #05「Product Category」搜尋並選一個最末端的類別";
const URL_MARKS: [&str; 2] = ["amazon", "amzn"];
const LINK_ATTRS: [&str; 2] = ["src=", "href="];
const SNIPPET_CHARS: usize = 24;

/// 網頁填寫用：使用者選的類別（P2）
pub fn has_category(category: Option<&Category>) -> bool {
    category.is_some_and(|c| !c.id.trim().is_empty())
}

/// 第幾個字（從 1 起算）
fn char_pos(text: &str, byte: usize) -> usize {
    text[..byte].chars().count() + 1
}

fn snippet(text: &str, byte: usize) -> String {
    text[byte..].chars().take(SNIPPET_CHARS).collect::<String>().replace(['\n', '\r'], " ")
}

/// 原文裡網址是 Amazon 的圖片／連結屬性（刪掉網址後會變成壞圖或空連結）
fn source_links(raw: &str) -> Vec<usize> {
    let lower = raw.to_ascii_lowercase();
    let mut out = vec![];
    for attr in LINK_ATTRS {
        let mut from = 0;
        while let Some(i) = lower[from..].find(attr) {
            let at = from + i;
            let value_start = at + attr.len();
            let value: String = lower[value_start..]
                .trim_start_matches(['"', '\''])
                .chars()
                .take_while(|c| !matches!(c, '"' | '\'' | ' ' | '>'))
                .collect();
            if URL_MARKS.iter().any(|m| value.contains(m)) {
                out.push(at);
            }
            from = value_start;
        }
    }
    out.sort_unstable();
    out
}

/// 清理後仍留著的第一個來源字樣位置（找不到確切位置回 None）
fn first_leftover(sent: &str, asin: Option<&str>) -> Option<usize> {
    let lower = sent.to_lowercase();
    if lower.len() != sent.len() {
        return None;
    }
    let mut needles: Vec<String> = ["amazon", "アマゾン", "亞馬遜", "亚马逊"].iter().map(|s| s.to_string()).collect();
    needles.extend(asin.map(str::to_lowercase));
    needles.iter().filter_map(|n| lower.find(n.as_str())).min()
}

/// 一個欄位的來源問題（P4 決定 1）
pub fn source_problems(t: &SentText, asin: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = source_links(&t.raw)
        .into_iter()
        .map(|b| {
            format!(
                "「{}」第 {} 字有 Amazon 網址的圖片或連結（{}…），刪掉網址會變成壞圖：請拿掉這段或換成自己的圖",
                t.field,
                char_pos(&t.raw, b),
                snippet(&t.raw, b)
            )
        })
        .collect();
    if has_source(&t.sent, asin) {
        out.push(match first_leftover(&t.sent, asin) {
            Some(b) => format!("「{}」第 {} 字仍有來源字樣（{}…）", t.field, char_pos(&t.sent, b), snippet(&t.sent, b)),
            None => format!("「{}」清理後仍有來源編號或來源網站字樣", t.field),
        });
    }
    out
}

/// 組合檢查：廠商（不連線那一輪的擋下原因）、類別、每個送出的文字欄位、條碼提醒
pub fn check(vendor_blocks: Vec<String>, category_chosen: bool, texts: &[SentText], asin: Option<&str>, barcode_dropped: Option<&str>) -> Presend {
    let mut out = Presend { blocks: vendor_blocks, warnings: vec![] };
    if !category_chosen {
        out.blocks.push(MSG_NO_CATEGORY.to_owned());
    }
    for t in texts {
        out.blocks.extend(source_problems(t, asin));
        out.blocks.extend(kana_title_problem(t));
        out.blocks.extend(kana_body_problem(t));
    }
    if let Some(code) = barcode_dropped {
        out.warnings.push(format!("條碼「{}」檢查碼不對，CSV 已留空（61 欄 #29）", code));
    }
    out
}

#[cfg(test)]
#[path = "presend_tests.rs"]
mod tests;
