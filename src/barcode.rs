//! 條碼檢查（上架欄位 P3；使用者 2026-12-25 決定 2：只檢查 #29 手填值，檢查碼正確才輸出，否則留空）。
//!
//! 接受 GTIN-8（EAN-8）、GTIN-12（UPC-A）、GTIN-13（JAN／EAN-13）、GTIN-14，
//! 全部是數字且最後一碼檢查碼正確。檢查碼：由右往左（不含檢查碼）奇數位 ×3、偶數位 ×1，
//! 加總後補到 10 的倍數的差就是檢查碼。

/// 合法的 GTIN 長度
const GTIN_LENGTHS: [usize; 4] = [8, 12, 13, 14];

/// 檢查碼計算過程（測試與說明用）
#[derive(Debug, PartialEq)]
pub struct CheckDigit {
    /// 不含檢查碼的各位數乘上權重後的加總
    pub weighted_sum: u32,
    /// 算出來應該是的檢查碼
    pub expected: u32,
    /// 實際最後一碼
    pub actual: u32,
}

/// 算檢查碼；不是 8／12／13／14 碼純數字回 None
pub fn check_digit(code: &str) -> Option<CheckDigit> {
    let code = code.trim();
    if !GTIN_LENGTHS.contains(&code.len()) || !code.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let digits: Vec<u32> = code.chars().filter_map(|c| c.to_digit(10)).collect();
    let (body, last) = digits.split_at(digits.len() - 1);
    let weighted_sum: u32 = body
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| if i % 2 == 0 { d * 3 } else { *d })
        .sum();
    Some(CheckDigit { weighted_sum, expected: (10 - weighted_sum % 10) % 10, actual: last[0] })
}

/// 檢查碼正確的 GTIN
pub fn is_valid_gtin(code: &str) -> bool {
    check_digit(code).is_some_and(|c| c.expected == c.actual)
}

/// 合法就回傳去掉前後空白的值，否則空字串（編號、亂碼一律不輸出）
pub fn barcode_or_blank(code: &str) -> String {
    if is_valid_gtin(code) { code.trim().to_owned() } else { String::new() }
}

#[cfg(test)]
#[path = "barcode_tests.rs"]
mod tests;
