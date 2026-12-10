use super::count::*;

#[test]
fn chinese_140_chars_weigh_280() {
    assert_eq!(weighted_len(&"團".repeat(140)), 280);
}

#[test]
fn url_weighs_23_regardless_of_length() {
    assert_eq!(weighted_len("https://example.com/abc"), 23);
    assert_eq!(weighted_len(&format!("https://example.com/{}", "x".repeat(200))), 23);
    assert_eq!(weighted_len("www.example.com"), 23);
    assert_eq!(weighted_len("看 http://a.tw 喔"), 2 + 1 + 23 + 1 + 2);
}

#[test]
fn emoji_weighs_2_including_sequences() {
    assert_eq!(weighted_len("🎉"), 2);
    assert_eq!(weighted_len("✋"), 2);
    assert_eq!(weighted_len("❤️"), 2, "變體選擇符不另計");
    assert_eq!(weighted_len("👍🏽"), 2, "膚色不另計");
    assert_eq!(weighted_len("👨‍👩‍👧"), 2, "ZWJ 家庭組合算一個");
}

#[test]
fn ascii_weighs_1() {
    assert_eq!(weighted_len("NT$2397\n"), 8);
}

/// P0 實測（count-probe-output.txt）：剛好 25,000 的四種組合
#[test]
fn matches_x_compose_box_at_the_limit() {
    assert_eq!(weighted_len(&"測".repeat(12500)), 25000);
    assert_eq!(weighted_len(&"測".repeat(12501)), 25002);
    assert_eq!(weighted_len(&"a".repeat(25001)), 25001);
    let url = format!("https://example.com/{}", "x".repeat(80));
    assert_eq!(weighted_len(&format!("{url} {}", "測".repeat(12488))), 25000);
    assert_eq!(weighted_len(&"👍".repeat(12500)), 25000);
}

#[test]
fn p0_sample_text() {
    // 測試團購文🎉\n商品：蔬菜湯 https://example.com/abc 共16袋👍
    let s = "測試團購文🎉\n商品：蔬菜湯 https://example.com/abc 共16袋👍";
    assert_eq!(weighted_len(s), 5 * 2 + 2 + 1 + 6 * 2 + 1 + 23 + 1 + 2 + 2 + 2 + 2);
}
