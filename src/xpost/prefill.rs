//! 開 X／Threads 預覽時帶入品名規格、品名、台幣售價（裁示 68）。
//! 只讀編輯畫面的「商品名稱」與算好的「售價 NT$」，不做任何換算；
//! 售價取整數與編輯畫面顯示一致（四捨五入）。沒有值就留空，讓使用者手填。

use crate::xpost::template::PostInput;

/// 回傳帶入後的新 PostInput（不改動傳入的 base）
pub fn prefill(base: &PostInput, title: &str, total_twd: f64) -> PostInput {
    let title = title.trim().to_owned();
    PostInput {
        title_spec: title.clone(),
        name: title,
        price_twd: price_text(total_twd),
        ..base.clone()
    }
}

fn price_text(total_twd: f64) -> String {
    if total_twd.is_finite() && total_twd > 0.0 {
        format!("{}", total_twd.round() as i64)
    } else {
        String::new()
    }
}
