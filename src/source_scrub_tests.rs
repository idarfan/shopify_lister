use super::*;

#[test]
fn own_asin_removed_case_insensitive() {
    let s = scrub("三菱 LED 露營燈 b07wpddkgt 防水", Some("B07WPDDKGT"));
    assert_eq!(s.text, "三菱 LED 露營燈 防水");
    assert_eq!(s.removed, vec!["商品編號 B07WPDDKGT".to_owned()]);
}

#[test]
fn other_b0_codes_removed_only_on_word_boundary() {
    let s = scrub("型號 B0CW1S7JL9 與 XB0CW1S7JL9Y", None);
    assert_eq!(s.text, "型號 與 XB0CW1S7JL9Y", "前後是英數字的不算");
    assert!(s.removed.contains(&"B0 開頭的商品編號".to_owned()));
    assert!(!has_source("B0CW1S7JL", None), "9 碼不算");
}

#[test]
fn amazon_words_and_urls_removed() {
    let s = scrub("Amazon限定（アマゾン）款，詳見 https://www.amazon.co.jp/dp/B0HFJBNHFL?th=1 亞馬遜", None);
    assert_eq!(s.text, "限定款，詳見");
    for want in ["來源網址", "「amazon」字樣", "「アマゾン」字樣", "「亞馬遜」字樣"] {
        assert!(s.removed.iter().any(|r| r == want), "{want} 不在 {:?}", s.removed);
    }
    assert_eq!(scrub("<a href=\"https://amzn.asia/d/x\">連結</a>", None).text, "<a href=\"\">連結</a>");
}

#[test]
fn other_urls_and_clean_text_untouched() {
    let text = "說明  請看 https://example.com/a  （保留兩個空白）";
    let s = scrub(text, Some("B0DGLNL2H1"));
    assert_eq!(s.text, text, "沒有要刪的就原樣，不動空白");
    assert!(s.removed.is_empty());
}

#[test]
fn line_breaks_survive_tidy() {
    let s = scrub("第一行 B0G2HHNF2D\n第二行", Some("B0G2HHNF2D"));
    assert_eq!(s.text, "第一行\n第二行");
}
