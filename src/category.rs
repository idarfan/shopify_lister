//! P2 類別（category）：Shopify 標準分類的類別，只用 API 查回來的 ID，不自行編造。
//! 這裡只放不碰網路、不碰資料庫的規則：搜尋詞怎麼切、建議怎麼挑、ID 怎麼檢查。
//! 決定（使用者 2026-12-24）：建議用中文標題以空白切詞逐詞搜尋，只取最末端類別，前 3 個；
//! 不用 Claude；使用者確認才套用。

use serde::{Deserialize, Serialize};

/// 類別 GID 的前綴；後面接短 ID（例：`ma-2-2-4`）
pub const GID_PREFIX: &str = "gid://shopify/TaxonomyCategory/";
/// 建議最多幾個（規格 P2 行為 4）
pub const MAX_SUGGESTIONS: usize = 3;
/// 一個標題最多拿幾個詞去搜（每個詞的結果會快取，之後不再呼叫 API）
pub const MAX_TERMS: usize = 6;
/// 一個詞至少要幾個中日文字才拿去搜
const MIN_CJK: usize = 2;

/// Shopify 查回來的類別；名稱是 `Accept-Language: zh-TW` 回傳的繁中，照原樣使用（規格 P2 行為 6）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    /// 完整 GID（`gid://shopify/TaxonomyCategory/ma-2-2-4`）
    pub id: String,
    pub name: String,
    /// 完整路徑（上層 > 下層），畫面上一律顯示這個，避免同名誤選
    pub full_name: String,
    pub is_leaf: bool,
}

impl Category {
    /// CSV「產品類別」欄用的短 ID（Shopify 說明：CSV 可填完整路徑或類別 ID，
    /// https://help.shopify.com/en/manual/products/details/product-category ；實際匯入測試排在 P4，使用者 12-24 裁示）
    pub fn short_id(&self) -> &str {
        short_id(&self.id).unwrap_or("")
    }
}

/// GID → 短 ID；不是合法的類別 GID 回 None
pub fn short_id(gid: &str) -> Option<&str> {
    let rest = gid.strip_prefix(GID_PREFIX)?;
    let mut parts = rest.split('-');
    let head = parts.next()?;
    let head_ok = head.len() == 2 && head.chars().all(|c| c.is_ascii_lowercase());
    let tail_ok = parts.all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    (head_ok && tail_ok).then_some(rest)
}

/// 合法的類別 GID（寫入 Shopify 前與讀回時都檢查）
pub fn is_valid_gid(gid: &str) -> bool {
    short_id(gid).is_some()
}

/// 只選最末端類別（規格 P2 行為 5）：不是最末端、或 ID 不合法都不能選
pub fn selectable(cat: &Category) -> Result<(), String> {
    if !is_valid_gid(&cat.id) {
        return Err(format!("類別 ID 格式不對：{}", cat.id));
    }
    if !cat.is_leaf {
        return Err(format!("「{}」底下還有更細的類別，請選最末端的", cat.full_name));
    }
    Ok(())
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

fn is_separator(c: char) -> bool {
    c.is_whitespace() || "｜|/／・、，,()（）【】[]「」『』+＋&＆:：;；!！?？~～".contains(c)
}

/// 標題 → 搜尋詞：依空白、標點與英數（型號、容量、品牌英文）切開，
/// 剩下至少 2 個中日文字的詞才留；照標題順序、去重，最多 `MAX_TERMS` 個
pub fn suggest_terms(title: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in title.split(|c: char| c.is_ascii() || is_separator(c)) {
        let term = raw.trim_matches(|c: char| !is_cjk(c)).to_owned();
        if term.chars().filter(|c| is_cjk(*c)).count() < MIN_CJK || out.contains(&term) {
            continue;
        }
        out.push(term);
        if out.len() == MAX_TERMS {
            break;
        }
    }
    out
}

/// 每個詞的搜尋結果 → 最多 3 個建議：只取最末端、ID 合法的；輪流從各詞取（每詞第 1 個、再第 2 個…），
/// 讓建議來自不同的詞；同一個類別只出現一次
pub fn pick_suggestions(per_term: &[Vec<Category>]) -> Vec<Category> {
    let leaves: Vec<Vec<&Category>> = per_term
        .iter()
        .map(|list| list.iter().filter(|c| selectable(c).is_ok()).collect())
        .collect();
    let depth = leaves.iter().map(Vec::len).max().unwrap_or(0);
    let mut out: Vec<Category> = Vec::new();
    for round in 0..depth {
        for list in &leaves {
            let Some(cat) = list.get(round) else { continue };
            if out.iter().all(|c| c.id != cat.id) {
                out.push((*cat).clone());
            }
            if out.len() == MAX_SUGGESTIONS {
                return out;
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "category_tests.rs"]
mod tests;
