use super::*;

#[test]
fn confirm_says_one_call_and_what_gets_overwritten() {
    let [first, second] = confirm_lines(3);
    assert!(first.contains("只重翻圖 3") && first.contains("呼叫 Claude 一次") && first.contains("其他圖不動"), "{first}");
    assert!(second.contains("覆蓋") && second.contains("已上傳的翻譯圖保留"), "{second}");
}
