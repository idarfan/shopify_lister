//! 團購文禁止事項（x-post-button-reply.md 二、3）：送到 X 前自動檢查，有問題就不填入。
//! - 進貨來源、賣家名稱（清單在設定檔 `forbidden_words`）
//! - 外部連結（http、https、www）
//! - 「代購」
//! - Markdown 符號：`**`、行首 `# `、行首 `- `（`#團購開始` 這種 hashtag 允許）
//! - 長分隔線：同一個符號連續 10 個以上

/// 長分隔線：同一個符號連續這麼多個就擋
pub const SEPARATOR_RUN: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    SourceName(String),
    Link,
    Daigou,
    Markdown(&'static str),
    Separator(char),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// 第幾行（從 1 起算）
    pub line: usize,
    pub rule: Rule,
    pub excerpt: String,
}

impl Problem {
    /// 給使用者看的說明：哪一行、什麼問題、怎麼修
    pub fn message(&self) -> String {
        let what = match &self.rule {
            Rule::SourceName(w) => format!("出現進貨來源或賣家名稱「{}」，請刪掉", w),
            Rule::Link => "出現外部連結，請刪掉網址".to_owned(),
            Rule::Daigou => "出現「代購」，請改成「團購預購」".to_owned(),
            Rule::Markdown(m) => format!("出現 Markdown 符號「{}」，X 不會轉換，請刪掉", m),
            Rule::Separator(c) => format!("同一個符號「{}」連續 {} 個以上（長分隔線），請縮短", c, SEPARATOR_RUN),
        };
        format!("第 {} 行：{}（{}）", self.line, what, self.excerpt)
    }
}

/// 檢查整篇貼文，回傳所有問題（沒問題＝空）
pub fn check_post(text: &str, forbidden_words: &[String]) -> Vec<Problem> {
    text.lines()
        .enumerate()
        .flat_map(|(i, line)| check_line(i + 1, line, forbidden_words))
        .collect()
}

fn check_line(line_no: usize, line: &str, forbidden_words: &[String]) -> Vec<Problem> {
    let lower = line.to_lowercase();
    let mk = |rule| Problem { line: line_no, rule, excerpt: excerpt(line) };
    let mut found: Vec<Problem> = forbidden_words
        .iter()
        .filter(|w| !w.is_empty() && lower.contains(&w.to_lowercase()))
        .map(|w| mk(Rule::SourceName(w.clone())))
        .collect();
    if ["http://", "https://", "www."].iter().any(|p| lower.contains(p)) {
        found.push(mk(Rule::Link));
    }
    if line.contains("代購") {
        found.push(mk(Rule::Daigou));
    }
    found.extend(markdown_marks(line).into_iter().map(|m| mk(Rule::Markdown(m))));
    if let Some(c) = long_run(line) {
        found.push(mk(Rule::Separator(c)));
    }
    found
}

fn markdown_marks(line: &str) -> Vec<&'static str> {
    let start = line.trim_start();
    let mut marks = Vec::new();
    if line.contains("**") {
        marks.push("**");
    }
    // 只擋「井號＋空格」；#團購開始 這種 hashtag 井號後面直接接字，不擋
    if start.starts_with("# ") || start.starts_with("## ") || start.starts_with("### ") {
        marks.push("# ");
    }
    if start.starts_with("- ") {
        marks.push("- ");
    }
    marks
}

/// 同一個非空白符號連續 SEPARATOR_RUN 個以上時回傳該符號
fn long_run(line: &str) -> Option<char> {
    let mut prev: Option<char> = None;
    let mut run = 0;
    for c in line.chars() {
        run = if Some(c) == prev { run + 1 } else { 1 };
        prev = Some(c);
        if run >= SEPARATOR_RUN && !c.is_whitespace() {
            return Some(c);
        }
    }
    None
}

fn excerpt(line: &str) -> String {
    const MAX: usize = 30;
    let t = line.trim();
    if t.chars().count() > MAX {
        format!("{}…", t.chars().take(MAX).collect::<String>())
    } else {
        t.to_owned()
    }
}
