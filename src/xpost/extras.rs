//! 預覽的選項按鍵（使用者裁示 14～16、20，2026-12-08）：
//! - 價格 4 鍵（國際運費、稅金、全家店到店運費、郵局寄送費用）：未選→含→不含循環，組成一行價格說明，
//!   放在「售價」那行底下；全部未選就不出這行。
//! - 寄送 3 鍵：按一下加入、再按移除，預設不帶；插在範本最後一行（「✋ 要跟團…」）上面，
//!   順序固定：全家店到店 → 郵局 → EZ WAY。
//! - 連動規則見 `shipping_enabled`、`toggle_shipping`、`cycle_price`。
//!
//! 舊設定檔的範本若還有固定的寄送行，渲染時拿掉，改由按鍵決定。

/// 價格項目的狀態
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Term {
    #[default]
    Unset,
    Include,
    Exclude,
}

impl Term {
    /// 按一下：未選 → 含 → 不含 → 未選
    pub fn next(self) -> Self {
        match self {
            Term::Unset => Term::Include,
            Term::Include => Term::Exclude,
            Term::Exclude => Term::Unset,
        }
    }
}

/// 價格項目數
pub const PRICE_COUNT: usize = 4;
/// 價格項目（順序就是按鍵與文字的順序；使用者裁示：國際運費 → 稅金 → 全家 → 郵局）
pub const PRICE_ITEMS: [&str; PRICE_COUNT] = ["國際運費", "稅金", "全家店到店運費", "郵局寄送費用"];
const TAX: &str = "稅金";
/// 價格鍵：全家店到店運費、郵局寄送費用的位置
const FAMILY_FEE: usize = 2;
const POST_FEE: usize = 3;

pub type PriceTerms = [Term; PRICE_COUNT];
pub type Shipping = [bool; 3];

/// 寄送 3 項：（按鍵名稱, 插入貼文的文字）；順序固定（使用者裁示）
pub const SHIPPING_ITEMS: [(&str, &str); 3] = [
    ("全家店到店寄送", "🏪 採用全家店到店寄送"),
    ("郵局寄送", "📦 台灣國內採郵局寄送，請務必提供郵局收件地址"),
    ("EZ WAY 申報", "📲 需以個人名義申報通關，你必須安裝並設定好 EZ WAY 易利委"),
];
const FAMILY: usize = 0;
const POST: usize = 1;
const EZWAY: usize = 2;

/// 按鍵上顯示的文字
pub fn price_button_label(idx: usize, term: Term) -> String {
    let item = PRICE_ITEMS[idx];
    match term {
        Term::Unset => format!("{item}：未選"),
        Term::Include => format!("✔ 含{item}"),
        // ✘ 在 egui 字型沒有字形（實測顯示成方框），用審閱頁已在用的 ✖
        Term::Exclude => format!("✖ 不含{item}"),
    }
}

fn phrase(idx: usize, term: Term) -> Option<String> {
    // 稅金在句子裡寫「含稅／不含稅」比較自然
    let item = if PRICE_ITEMS[idx] == TAX { "稅" } else { PRICE_ITEMS[idx] };
    match term {
        Term::Unset => None,
        Term::Include => Some(format!("含{item}")),
        Term::Exclude => Some(format!("不含{item}")),
    }
}

/// 價格說明行；全部未選回 None
pub fn price_note(terms: &PriceTerms) -> Option<String> {
    let parts: Vec<String> = terms.iter().enumerate().filter_map(|(i, t)| phrase(i, *t)).collect();
    (!parts.is_empty()).then(|| format!("此價格{}", parts.join("、")))
}

/// 按第 `idx` 個價格鍵（使用者裁示 20）：
/// - 「含全家運費」與「含郵局寄送費用」只能有一個（「不含」不受限）：按到「含」時，另一個若是「含」改回未選。
/// - 按到「含全家運費」→ 取消寄送的郵局、EZ WAY；按到「含郵局寄送費用」→ 取消寄送的全家。
pub fn cycle_price(terms: &PriceTerms, shipping: &Shipping, idx: usize) -> (PriceTerms, Shipping) {
    let mut t = *terms;
    let mut s = *shipping;
    let Some(cur) = terms.get(idx) else { return (t, s) };
    t[idx] = cur.next();
    if t[idx] == Term::Include {
        match idx {
            FAMILY_FEE => {
                if t[POST_FEE] == Term::Include {
                    t[POST_FEE] = Term::Unset;
                }
                s[POST] = false;
                s[EZWAY] = false;
            }
            POST_FEE => {
                if t[FAMILY_FEE] == Term::Include {
                    t[FAMILY_FEE] = Term::Unset;
                }
                s[FAMILY] = false;
            }
            _ => {}
        }
    }
    (t, s)
}

/// 寄送鍵能不能按（使用者裁示 16、20）：
/// - 全家與郵局二選一：都可以按，按一邊就自動取消另一邊。
/// - EZ WAY 只跟郵局連動：郵局開著才可按（開郵局不自動帶上）；關郵局時一起關。
/// - 價格選了「含全家運費」→ 郵局、EZ WAY 停用；選了「含郵局寄送費用」→ 全家停用。
pub fn shipping_enabled(on: &Shipping, terms: &PriceTerms) -> Shipping {
    let family_fee = terms[FAMILY_FEE] == Term::Include;
    let post_fee = terms[POST_FEE] == Term::Include;
    [!post_fee, !family_fee, on[POST] && !family_fee]
}

/// 寄送鍵停用時的說明（滑鼠移上去顯示）
pub fn shipping_disabled_reason(idx: usize, terms: &PriceTerms) -> &'static str {
    match idx {
        FAMILY if terms[POST_FEE] == Term::Include => "價格選了「含郵局寄送費用」：要改全家店到店，請先把那個價格鍵改掉",
        POST | EZWAY if terms[FAMILY_FEE] == Term::Include => "價格選了「含全家店到店運費」：要改郵局，請先把那個價格鍵改掉",
        EZWAY => "EZ WAY 只跟郵局寄送一起用：請先選郵局寄送",
        _ => "",
    }
}

/// 按下第 `idx` 個寄送鍵後的新狀態；停用中的鍵按了不變
pub fn toggle_shipping(on: &Shipping, terms: &PriceTerms, idx: usize) -> Shipping {
    if !shipping_enabled(on, terms).get(idx).copied().unwrap_or(false) {
        return *on;
    }
    let mut next = *on;
    next[idx] = !on[idx];
    match idx {
        FAMILY if next[FAMILY] => {
            next[POST] = false;
            next[EZWAY] = false;
        }
        POST if next[POST] => next[FAMILY] = false,
        // 只按郵局可以不帶 EZ WAY；取消郵局時 EZ WAY 一起取消（沒有郵局就不能有 EZ WAY）
        POST => next[EZWAY] = false,
        _ => {}
    }
    next
}

/// 勾選的寄送行（依固定順序）
pub fn shipping_lines(on: &Shipping) -> Vec<&'static str> {
    SHIPPING_ITEMS.iter().zip(on).filter(|(_, o)| **o).map(|((_, text), _)| *text).collect()
}

/// 範本裡原本固定的寄送行（舊設定檔）：渲染時拿掉，改由按鍵決定
pub fn is_fixed_shipping_line(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty() && SHIPPING_ITEMS.iter().any(|(_, text)| *text == t)
}
