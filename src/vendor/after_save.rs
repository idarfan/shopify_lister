//! 上架欄位 P4 決定 3（P0 決定、P1 決定 3 第 3 點）：儲存後用 API 讀回商店裡的廠商再核對一次。
//! 使用者可能在網頁上改過廠商，所以看的是商店裡的值，不是程式填的值。
//! - 空白、固定禁止值、等於店名 → ⛔，商品維持草稿。
//! - 店名沒核對過（讀不到、本機也沒有紀錄）或讀不到廠商 → 不顯示「可上架」，商品維持草稿。
//! - 其餘 → 通過。「可上架」不在這裡說：P4 審查 r1 裁示 1，要等儲存後全部步驟都成功才由 `tag_patch` 顯示。

use super::check::{ShopName, FORBIDDEN_VENDORS, MSG_SHOP_UNVERIFIED};
use super::script::compare_key;

#[derive(Debug, Clone, PartialEq)]
pub enum AfterSave {
    Block(String),
    Unverified(String),
    Ok(String),
}

impl AfterSave {
    pub fn message(&self) -> &str {
        match self {
            AfterSave::Block(m) | AfterSave::Unverified(m) | AfterSave::Ok(m) => m,
        }
    }

    /// 只有核對通過才可以讓商品上架
    pub fn may_go_live(&self) -> bool {
        matches!(self, AfterSave::Ok(_))
    }
}

fn same(a: &str, b: &str) -> bool {
    compare_key(a) == compare_key(b)
}

fn block(vendor: &str, why: &str) -> AfterSave {
    AfterSave::Block(format!("⛔ 儲存後核對：商店裡的廠商「{}」{}；商品維持草稿，請到 Shopify 後台把廠商改成品牌名", vendor, why))
}

/// `vendor` 是商店讀回的廠商；讀不到時給 Err（原因）
pub fn after_save(vendor: Result<&str, &str>, shop: &ShopName) -> AfterSave {
    let v = match vendor {
        Ok(v) => v.trim(),
        Err(why) => {
            return AfterSave::Unverified(format!("⚠️ 儲存後讀不到商店裡的廠商（{}），沒辦法核對；商品維持草稿，請自行確認廠商欄", why))
        }
    };
    if v.is_empty() {
        return block(v, "是空白");
    }
    if FORBIDDEN_VENDORS.iter().any(|f| same(v, f)) {
        return block(v, "是店名預設值，不是品牌");
    }
    match shop {
        ShopName::Fresh(name) | ShopName::Cached(name) if same(v, name) => block(v, "和商店名稱相同，不是品牌"),
        ShopName::Fresh(_) | ShopName::Cached(_) => {
            AfterSave::Ok(format!("✅ 儲存後核對：廠商「{}」通過", v))
        }
        ShopName::Unknown | ShopName::Skip => {
            AfterSave::Unverified(format!("⚠️ 儲存後核對：{}（目前是「{}」）；商品維持草稿", MSG_SHOP_UNVERIFIED, v))
        }
    }
}

#[cfg(test)]
#[path = "after_save_tests.rs"]
mod tests;
