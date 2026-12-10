use super::check::*;
use super::config::XPostConfig;

fn rules(text: &str) -> Vec<Rule> {
    check_post(text, &XPostConfig::default().forbidden_words).into_iter().map(|p| p.rule).collect()
}

#[test]
fn blocks_source_and_seller_names() {
    assert_eq!(rules("日本 Amazon 熱銷"), vec![Rule::SourceName("Amazon".into())]);
    assert_eq!(rules("樂天第一名"), vec![Rule::SourceName("樂天".into())]);
    assert_eq!(rules("bicCAMERA 限定"), vec![Rule::SourceName("BicCamera".into())], "不分大小寫");
}

#[test]
fn blocks_external_links() {
    for s in ["詳見 https://a.jp", "看 http://b.tw", "www.example.com"] {
        assert_eq!(rules(s), vec![Rule::Link], "{s}");
    }
}

#[test]
fn blocks_daigou() {
    assert_eq!(rules("日本代購"), vec![Rule::Daigou]);
}

#[test]
fn blocks_markdown_marks() {
    assert_eq!(rules("**粗體**"), vec![Rule::Markdown("**")]);
    assert_eq!(rules("# 標題"), vec![Rule::Markdown("# ")]);
    assert_eq!(rules("  - 清單"), vec![Rule::Markdown("- ")]);
}

#[test]
fn hashtag_is_not_markdown() {
    assert!(rules("#團購開始").is_empty());
    assert!(rules("#團購開始 #日本零食").is_empty());
    assert!(rules("・品牌：KAGOME").is_empty());
}

#[test]
fn blocks_long_separator() {
    assert_eq!(rules(&"─".repeat(10)), vec![Rule::Separator('─')]);
    assert_eq!(rules(&"=".repeat(12)), vec![Rule::Separator('=')]);
    assert!(rules(&"─".repeat(9)).is_empty(), "9 個不擋");
    assert!(rules(&format!("a{}b", " ".repeat(12))).is_empty(), "空白不算分隔線");
}

#[test]
fn reports_line_number_and_fix() {
    let p = check_post("第一行\n日本代購", &[]);
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].line, 2);
    assert!(p[0].message().contains("第 2 行") && p[0].message().contains("團購預購"));
}
