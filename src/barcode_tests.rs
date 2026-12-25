use super::*;

#[test]
fn asin_is_never_a_barcode() {
    // 規格 P3 驗證：輸入 B0CW1S7JL9 → 留空
    assert_eq!(check_digit("B0CW1S7JL9"), None);
    assert_eq!(barcode_or_blank("B0CW1S7JL9"), "");
}

#[test]
fn jan_4573564248615_check_digit_worked_out() {
    // 規格 P3 驗證：4573564248615 依檢查碼決定。計算過程：
    // 不含檢查碼 457356424861，由右往左 1 6 8 4 2 4 6 5 3 7 5 4，權重 ×3 ×1 交替：
    // 3+6+24+4+6+4+18+5+9+7+15+4 = 105；檢查碼 = (10 - 105 % 10) % 10 = 5；最後一碼是 5 → 正確，保留
    assert_eq!(check_digit("4573564248615"), Some(CheckDigit { weighted_sum: 105, expected: 5, actual: 5 }));
    assert_eq!(barcode_or_blank(" 4573564248615 "), "4573564248615");
}

#[test]
fn wrong_check_digit_is_blank() {
    assert_eq!(barcode_or_blank("4573564248614"), "");
}

#[test]
fn other_gtin_lengths() {
    assert!(is_valid_gtin("49123456"), "EAN-8：由右往左 5 4 3 2 1 9 4 → 15+4+9+2+3+9+12=54 → 6");
    assert!(is_valid_gtin("036000291452"), "UPC-A");
    assert!(is_valid_gtin("10012345678902"), "GTIN-14");
    assert!(!is_valid_gtin("1234567"), "7 碼不收");
    assert!(!is_valid_gtin("45735642486１5"), "全形數字不收");
    assert_eq!(barcode_or_blank(""), "");
}
