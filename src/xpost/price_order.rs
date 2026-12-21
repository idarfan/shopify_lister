//! 售價行的位置（裁示 69，2026-12-18）：X 與 Threads 都把售價行放在賣點後、商品特色前，
//! 讀者第一眼就看到價錢（Threads 也因此落在第 1 則）。
//! 只在產生貼文時重排範本的複本，使用者存的範本設定不改寫。
//! 價格說明行跟著搬過的那個售價行（P32 r1 質詢 1，2026-12-21）：範本有兩個以上售價行時，
//! 錨點是搬到前面的那行，不是重排後的最後一個售價行。沒有搬動時沿用「最後一個售價行」的既有規則。

const PRICE: &str = "{台幣售價}";
const LISTS: [&str; 3] = ["{特色}", "{規格}", "{注意事項}"];

/// 重排後的範本複本；`moved_price_at` 是搬過的售價行在 `text` 裡的行號（0 起算），沒搬就是 None
#[derive(Debug, PartialEq, Eq)]
pub struct PriceFirst {
    pub text: String,
    pub moved_price_at: Option<usize>,
}

/// 只要重排後文字時用（測試與舊呼叫點）
pub fn price_first_template(template: &str) -> String {
    price_first(template).text
}

/// 把最後一個售價行搬到第一個清單（特色／規格／注意事項）的標題行前面。
/// 不搬的情況：範本沒有售價行或沒有清單、清單前面已經有售價行（例如預設範本的「{品名} NT${台幣售價}」）。
pub fn price_first(template: &str) -> PriceFirst {
    let unchanged = || PriceFirst { text: template.to_owned(), moved_price_at: None };
    let lines: Vec<&str> = template.lines().collect();
    let Some(list_at) = lines.iter().position(|l| LISTS.iter().any(|k| l.contains(k))) else {
        return unchanged();
    };
    let insert_at = heading_start(&lines, list_at);
    if lines[..insert_at].iter().any(|l| l.contains(PRICE)) {
        return unchanged();
    }
    let Some(price_at) = lines.iter().rposition(|l| l.contains(PRICE)) else {
        return unchanged();
    };
    let removed = removed_range(&lines, price_at);
    // 插入點前一行是空行（段落分隔）時，售價行自成一段：後面補一個空行再接清單標題
    let block: Vec<&str> = match insert_at.checked_sub(1).map(|p| lines[p].trim().is_empty()) {
        Some(true) => vec![lines[price_at], ""],
        _ => vec![lines[price_at]],
    };
    let rest = lines[insert_at..].iter().enumerate().filter(|(i, _)| !removed.contains(&(insert_at + i))).map(|(_, l)| *l);
    let text = lines[..insert_at].iter().copied().chain(block).chain(rest).collect::<Vec<_>>().join("\n");
    PriceFirst { text, moved_price_at: Some(insert_at) }
}

/// 原位置要拿掉的行：售價行本身；前後都是空行時連後面那個空行一起拿掉，免得留下兩個空行
fn removed_range(lines: &[&str], price_at: usize) -> std::ops::RangeInclusive<usize> {
    let blank = |i: usize| lines.get(i).is_some_and(|l| l.trim().is_empty());
    let before_blank = price_at.checked_sub(1).is_some_and(blank);
    if before_blank && blank(price_at + 1) { price_at..=price_at + 1 } else { price_at..=price_at }
}

/// 清單上一行若是標題（非空、不含佔位符，例如「📌 商品特色」），插入點在標題前面。
fn heading_start(lines: &[&str], list_at: usize) -> usize {
    match list_at.checked_sub(1).map(|p| lines[p]) {
        Some(prev) if !prev.trim().is_empty() && !prev.contains('{') => list_at - 1,
        _ => list_at,
    }
}

#[cfg(test)]
#[path = "price_order_tests.rs"]
mod tests;
