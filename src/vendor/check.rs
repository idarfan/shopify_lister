//! 廠商檢查（P1、P1 決定 2／3）：開始填網頁／匯出 CSV 前、審閱畫面都用同一份規則。
//! 擋下（blocks）：空白、固定禁止值、等於店名、等於型號（且不等於品牌）、漢字假名混合的預填值未確認。
//! 提醒（warnings）：手動值含假名、品牌本身就和型號相同、尚未核對店名。

use super::script::{compare_key, has_kana};
use super::{Decision, Rule, VendorInputs};

/// 固定的禁止值（不需要店名，任何時候都擋；店名另外由 API 讀，不寫死）
pub const FORBIDDEN_VENDORS: [&str; 2] = ["我的商店", "My Store"];

pub const MSG_SHOP_UNVERIFIED: &str = "尚未核對店名，請自行確認廠商欄";

/// 比對用的店名從哪裡來（決定 3）
#[derive(Debug, Clone, PartialEq)]
pub enum ShopName {
    /// 這次由 API 讀到
    Fresh(String),
    /// API 讀不到，用上次存在本機的
    Cached(String),
    /// API 讀不到、本機也沒有紀錄
    Unknown,
    /// 先不比對店名（連線前的第一輪檢查、審閱畫面讀不到本機紀錄以外的情況不用這個）
    Skip,
}

impl ShopName {
    fn name(&self) -> Option<&str> {
        match self {
            ShopName::Fresh(n) | ShopName::Cached(n) => Some(n.as_str()),
            ShopName::Unknown | ShopName::Skip => None,
        }
    }

    /// 決定 3 第 3 點：店名有核對過（這次讀到或本機有紀錄）才可以顯示「可上架」（P4 用）
    pub fn verified(&self) -> bool {
        matches!(self, ShopName::Fresh(_) | ShopName::Cached(_))
    }
}

/// 檢查結果；`suggest` 是可以一鍵套用的品牌
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VendorCheck {
    pub blocks: Vec<String>,
    pub warnings: Vec<String>,
    pub suggest: Option<String>,
}

impl VendorCheck {
    /// 擋下時的狀態列文字（一次列出全部原因）
    pub fn block_message(&self) -> Option<String> {
        (!self.blocks.is_empty()).then(|| {
            let hint = self.suggest.as_ref().map(|s| format!("（建議：{}）", s)).unwrap_or_default();
            format!("❌ 廠商檢查沒通過，先不送出：{}{}。請到 61 欄 #04「Vendor (廠商/品牌)」修改。", self.blocks.join("；"), hint)
        })
    }
}

fn same(a: &str, b: &str) -> bool {
    compare_key(a) == compare_key(b)
}

/// 檢查最後要送出的廠商。`overridden`＝#04 是使用者手動填的。
pub fn check(vendor: &str, overridden: bool, decision: &Decision, inp: &VendorInputs, shop: &ShopName) -> VendorCheck {
    let v = vendor.trim();
    let mut out = VendorCheck::default();
    if v.is_empty() {
        out.blocks.push("廠商是空白：請填漢字或英文品牌名（留空時 Shopify 會自動帶入店名）".to_owned());
        return out;
    }
    if let Some(bad) = FORBIDDEN_VENDORS.iter().find(|f| same(v, f)) {
        out.blocks.push(format!("「{}」是店名預設值，不是品牌", bad));
    }
    if let Some(shop_name) = shop.name().filter(|s| same(v, s)) {
        out.blocks.push(format!("「{}」和商店名稱相同，不是品牌", shop_name));
    }
    model_check(v, decision, inp, &mut out);
    if !overridden && decision.rule == Rule::NeedsConfirm && same(v, &decision.value) {
        out.blocks.push(format!("「{}」漢字和假名混在一起，請確認是不是正確的品牌名（按「確認廠商」或改填）", v));
    }
    if overridden && has_kana(v) {
        out.warnings.push(format!("廠商「{}」含假名，建議填漢字或英文品牌名", v));
    }
    if *shop == ShopName::Unknown {
        out.warnings.push(MSG_SHOP_UNVERIFIED.to_owned());
    }
    out
}

/// 決定 2：廠商等於型號、而且不等於品牌 → 擋下並建議品牌；品牌本身就和型號相同 → 只提醒；沒抓到型號 → 略過
fn model_check(v: &str, decision: &Decision, inp: &VendorInputs, out: &mut VendorCheck) {
    let Some(model) = inp.models.iter().find(|m| same(v, m)) else { return };
    let brands = [Some(decision.value.as_str()), inp.raw_brand.as_deref(), inp.zh_brand.as_deref()];
    if brands.iter().flatten().any(|b| same(v, b) || same(v, &super::strip_label(b))) {
        out.warnings.push(format!("品牌「{}」和型號相同，請確認", v));
        return;
    }
    out.blocks.push(format!("廠商「{}」是型號，不是品牌", model));
    out.suggest = Some(decision.value.clone()).filter(|b| !b.is_empty() && !same(b, model));
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
