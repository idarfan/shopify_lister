use super::*;

fn allowed(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let b = breaks(&chars);
    chars.iter().zip(&b).map(|(c, ok)| if *ok { format!("|{c}") } else { c.to_string() }).collect()
}

#[test]
fn words_are_not_split() {
    let s = allowed("想輕鬆吃點東西的時候");
    assert!(!s.contains("東|西"), "{s}");
    assert!(s.contains("|東西"), "{s}");
    let s = allowed("關懷摯愛之人健康的貼心禮物");
    assert!(!s.contains("健|康"), "{s}");
}

#[test]
fn closing_brackets_never_start_a_line_and_opening_never_end_one() {
    let s = allowed("在禮品訊息欄中輸入【雕刻內容】後確定訂單。");
    assert!(!s.contains("|】"), "{s}");
    assert!(!s.contains("|。"), "{s}");
    assert!(!s.contains("【|"), "{s}");
}

#[test]
fn ascii_words_stay_whole() {
    let s = allowed("例：「Happy Birthday」");
    assert!(!s.contains("Ha|ppy"), "{s}");
}

#[test]
fn short_bracketed_text_stays_on_one_line() {
    let s = allowed("在禮品訊息欄中輸入【雕刻內容】後確定訂單。");
    assert!(s.contains("【雕刻內容】"), "{s}");
}

/// P7i img140：「300mm～400mm」不從範圍符號兩邊換行；範圍前面可以換行
#[test]
fn number_range_stays_on_one_line() {
    let s = allowed("耐水壓300mm～400mm");
    assert!(s.contains("300mm～400mm"), "{s}");
    assert!(s.contains("|3"), "範圍前可換行：{s}");
}
