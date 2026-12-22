//! 由範本產生團購文（x-post-button-reply.md 二、3）。
//! 文字來源：審閱後的譯文（`edited_translation`，沒修改用 `raw_translation`）；
//! 品名、台幣售價使用者尚未指定來源（裁示：之後再說），先由呼叫端帶入參數，預覽時可手填。
//! 本版只做單款（使用者裁示：程式沒有款式資料）。

use super::check::{check_post, Problem};
use super::config::XPostConfig;
use super::count::weighted_len;
use super::extras::{is_fixed_shipping_line, price_note, shipping_lines, PriceTerms, Shipping};
use super::price_order::price_first;

/// 賣點取前幾點
pub const SELLING_POINTS: usize = 3;
/// 賣點之間的分隔
const POINT_SEPARATOR: &str = "｜";
/// 短句在這些標點處截斷
const SENTENCE_END: [char; 5] = ['。', '！', '？', '；', '!'];
const CLAUSE_END: [char; 3] = ['，', '、', ','];
/// 預覽裡 {適用情境} 還沒填時顯示的提示行；送出時仍是這行就刪掉（`finalize`）
pub const SCENARIO_PLACEHOLDER: &str = "（適用情境：在這行填寫，不填就整行刪掉）";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PostInput {
    pub emoji: String,
    /// {品名規格}（標題行用）
    pub title_spec: String,
    /// {品名}
    pub name: String,
    /// {台幣售價}（只填數字，不做任何計算）
    pub price_twd: String,
    /// 翻譯後「商品特色」（Markdown 清單）
    pub features: String,
    /// 翻譯後「商品規格」（Markdown 清單）
    pub specs: String,
    /// 圖片文字翻譯（section `image_text`）；只取其中「### 注意事項」那一段（裁示 38）
    pub image_text: String,
    /// {適用情境}：使用者在預覽填，空白就刪掉那一行
    pub scenario: String,
    /// {開場白}（裁示 72）：空白時那一行連同下面的空白行一起拿掉
    pub opener: String,
    /// 價格 4 鍵（國際運費、稅金、全家店到店運費、郵局寄送費用）
    pub price_terms: PriceTerms,
    /// 寄送 3 鍵（全家店到店、郵局、EZ WAY）
    pub shipping: Shipping,
}

/// 檢查結果：加權字數、是否超過上限、禁止事項、必填欄位缺漏
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    pub weighted: usize,
    pub limit: usize,
    pub problems: Vec<Problem>,
    pub missing: Vec<&'static str>,
    /// 不擋填入的提醒（P5 r1 質詢 1，使用者選 A）
    pub notes: Vec<String>,
    /// 售價有填但不是純數字（P6 r1 質詢 2，使用者裁示：擋下）
    pub price_invalid: bool,
}

impl Evaluation {
    pub fn over_limit(&self) -> bool {
        self.weighted > self.limit
    }

    /// 可以送到 X 分頁填入（介面改用 `gate::fill_blockers` 列出原因；這裡給測試用）
    #[cfg(test)]
    pub fn ok(&self) -> bool {
        !self.over_limit() && self.problems.is_empty() && self.missing.is_empty() && !self.price_invalid
    }
}

/// 依範本組出貼文文字
pub fn render(input: &PostInput, config: &XPostConfig) -> String {
    let points = selling_points(&input.features, config.selling_point_max_chars).join(POINT_SEPARATOR);
    let specs = spec_rows(&input.specs);
    let features = feature_rows(&input.features);
    let cautions = caution_rows(&input.image_text);
    let lists = [(FEATURE, features.as_slice()), (SPEC, specs.as_slice()), (CAUTION, cautions.as_slice())];
    let no_price = input.price_twd.trim().is_empty();
    // 售價行移到賣點後、商品特色前（裁示 69）；只重排複本，設定檔裡的範本不動
    let reordered = price_first(&config.template);
    let lines: Vec<&str> = reordered.text.lines().collect();
    // 價格說明放在搬過的售價行底下，沒搬就放最後一個售價行底下（P32 r1 質詢 1）；
    // 寄送行放在最後一行（「✋ 要跟團…」）上面（使用者裁示 14、15）
    let price_anchor = reordered.moved_price_at.or_else(|| lines.iter().rposition(|l| l.contains(PRICE)));
    let last_line = lines.iter().rposition(|l| !l.trim().is_empty());
    let note = if no_price { None } else { price_note(&input.price_terms) };
    let mut out: Vec<String> = Vec::new();
    let mut skip_blank = false;
    for (i, line) in lines.iter().enumerate() {
        if Some(i) == last_line {
            out.extend(shipping_lines(&input.shipping).into_iter().map(str::to_owned));
        }
        // 開場白空白：那一行和緊接的空白行都不出現，貼文和沒有 {開場白} 時逐字相同（裁示 72）
        if line.contains(OPENER) && input.opener.trim().is_empty() {
            skip_blank = true;
            continue;
        }
        if std::mem::take(&mut skip_blank) && line.trim().is_empty() {
            continue;
        }
        // 固定的價格說明行與寄送行改由按鍵決定（舊設定檔的範本也適用）
        if is_price_note(line, config) || is_fixed_shipping_line(line) {
            continue;
        }
        match lists.iter().copied().find(|(key, _)| line.contains(key)) {
            Some(list) => render_list(line, list, i.checked_sub(1).map(|p| lines[p]), &mut out),
            None => render_line(line, input, &points, no_price, &mut out),
        }
        if Some(i) == price_anchor {
            out.extend(note.clone());
        }
    }
    out.join("\n")
}

const FEATURE: &str = "{特色}";
const SPEC: &str = "{規格}";
const CAUTION: &str = "{注意事項}";

/// 每列展開成一行；沒有任何列時，連同上一行的標題（「📌 商品特色」這類不含 `{` 的行）一起拿掉（裁示 37）
fn render_list(line: &str, (key, rows): (&str, &[String]), prev: Option<&str>, out: &mut Vec<String>) {
    if rows.is_empty() {
        let heading = prev.filter(|p| !p.trim().is_empty() && !p.contains('{'));
        if heading.is_some() && out.last().map(String::as_str) == heading {
            out.pop();
        }
        return;
    }
    out.extend(rows.iter().map(|row| line.replace(key, row)));
}

/// 一行範本 → 0～1 行貼文
fn render_line(line: &str, input: &PostInput, points: &str, no_price: bool, out: &mut Vec<String>) {
    // 售價選填（使用者裁示 11）：沒填就刪掉價格文字
    let dropped = if no_price { drop_price(line) } else { line.to_owned() };
    if no_price && line.contains(PRICE) && dropped.trim().is_empty() {
        return;
    }
    let line = dropped.as_str();
    if line.contains("{適用情境}") && input.scenario.trim().is_empty() {
        out.push(SCENARIO_PLACEHOLDER.to_owned());
        return;
    }
    if line.contains("{賣點}") && points.is_empty() {
        return;
    }
    out.push(
        line.replace("{emoji}", input.emoji.trim())
            .replace("{品名規格}", input.title_spec.trim())
            .replace("{品名}", input.name.trim())
            .replace("{台幣售價}", input.price_twd.trim())
            .replace("{賣點}", points)
            .replace("{適用情境}", input.scenario.trim())
            .replace(OPENER, input.opener.trim()),
    );
}

const PRICE: &str = "{台幣售價}";
pub const OPENER: &str = "{開場白}";

/// 範本裡固定的價格說明行（含設定檔 `price_note_lines` 任一段文字）：
/// 一律拿掉，改由價格 3 鍵產生（使用者裁示 14；P5 時只在沒填售價時拿掉）
fn is_price_note(line: &str, config: &XPostConfig) -> bool {
    !line.contains(PRICE) && config.price_note_lines.iter().any(|k| !k.trim().is_empty() && line.contains(k.as_str()))
}

/// 沒填售價：刪掉範本行裡的價格文字。
/// 「{品名} NT${台幣售價}」→「{品名}」；「🔆 {品名}｜售價: NT${台幣售價}」→「🔆 {品名}」；
/// 「售價：NT${台幣售價}」→ 空字串（呼叫端整行刪掉）。不含 {台幣售價} 的行原樣回傳。
pub fn drop_price(line: &str) -> String {
    let Some(pos) = line.find(PRICE) else { return line.to_owned() };
    let (head, tail) = (&line[..pos], &line[pos + PRICE.len()..]);
    let head = head.trim_end_matches('$').trim_end_matches("NT").trim_end();
    let head = if head.ends_with([':', '：']) {
        // 「…｜售價:」：連同前面的分隔符號一起刪；沒有分隔符號就是整段標籤
        head.rfind(['｜', '|']).map_or("", |i| &head[..i])
    } else {
        head
    };
    format!("{}{}", head.trim_end(), tail)
}

/// 檢查貼文（預覽修改後也用這個重算）；`input` 用來判斷必填欄位。
/// 台幣售價是選填（使用者裁示 11），不列入必填。
pub fn evaluate(text: &str, input: &PostInput, config: &XPostConfig) -> Evaluation {
    let mut missing = Vec::new();
    if input.name.trim().is_empty() || input.title_spec.trim().is_empty() {
        missing.push("品名");
    }
    Evaluation {
        weighted: weighted_len(text),
        limit: config.x_char_limit,
        problems: check_post(text, &config.forbidden_words),
        missing,
        notes: leftover_price_notes(text, input),
        price_invalid: !price_is_valid(&input.price_twd),
    }
}

/// 售價只能留空或填純數字（半形或全形 0-9）；「2,397」「約2400」「iyr」都不行（使用者裁示 19）
pub fn price_is_valid(price: &str) -> bool {
    let p = price.trim();
    p.is_empty() || p.chars().all(|c| c.is_ascii_digit() || ('０'..='９').contains(&c))
}

/// 售價沒填，貼文裡卻還有價格字樣時提醒（自訂範本或手改預覽可能留下殘字）；不擋填入
const PRICE_WORDS: [&str; 3] = ["NT$", "售價", "價格"];

fn leftover_price_notes(text: &str, input: &PostInput) -> Vec<String> {
    if !input.price_twd.trim().is_empty() {
        return Vec::new();
    }
    let found: Vec<&str> = PRICE_WORDS.iter().copied().filter(|w| text.contains(w)).collect();
    if found.is_empty() {
        return Vec::new();
    }
    vec![format!("售價沒填，但貼文裡還有「{}」；請確認是不是要刪掉（不影響填入）", found.join("」「"))]
}

/// 送出前整理：{適用情境} 仍是提示文字（沒填）就刪掉那一行；連續空行併成一行；頭尾空白去掉。
/// 字數與禁止事項都以整理後的文字計算。
pub fn finalize(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for line in text.lines() {
        if line.trim() == SCENARIO_PLACEHOLDER {
            continue;
        }
        let blank = line.trim().is_empty();
        if blank && out.last().is_some_and(|l| l.trim().is_empty()) {
            continue;
        }
        out.push(line.trim_end());
    }
    out.join("\n").trim().to_owned()
}

/// 「商品特色」前 3 點，每點截成一短句：有【標題】用標題，否則取第一句
pub fn selling_points(features: &str, max_chars: usize) -> Vec<String> {
    features
        .lines()
        .map(strip_list_marks)
        .filter(|l| !l.is_empty() && !is_faq(l))
        .map(|l| short_phrase(&l, max_chars))
        .filter(|p| !p.is_empty())
        .take(SELLING_POINTS)
        .collect()
}

/// 「商品特色」每一點：有【標題】就寫成「標題：說明全文」，否則整句原文；常見問題不放（裁示 37）
pub fn feature_rows(features: &str) -> Vec<String> {
    features
        .lines()
        .map(strip_list_marks)
        .filter(|l| !l.is_empty() && !is_faq(l))
        .map(|l| full_feature(&l))
        .collect()
}

fn full_feature(line: &str) -> String {
    let Some((title, rest)) = line.strip_prefix('【').and_then(|r| r.split_once('】')) else {
        return line.to_owned();
    };
    let body = rest.trim_start_matches(|c: char| c == ':' || c == '：' || c.is_whitespace()).trim_end();
    if body.is_empty() {
        title.trim().to_owned()
    } else {
        format!("{}：{}", title.trim(), body)
    }
}

/// 圖片文字翻譯裡「### 注意事項」那一段的每一點（到下一個 `###` 為止）。
/// 圖片 OCR 常把一句切成兩行：以逗號類標點結尾的行接到下一行（裁示 38）
pub fn caution_rows(image_text: &str) -> Vec<String> {
    let section = image_text
        .lines()
        .skip_while(|l| !(l.trim_start().starts_with('#') && l.contains("注意事項")))
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('#'));
    let mut rows: Vec<String> = Vec::new();
    for line in section.map(strip_list_marks).filter(|l| !l.is_empty()) {
        match rows.last_mut() {
            Some(prev) if prev.ends_with(CLAUSE_END) => prev.push_str(&line),
            _ => rows.push(line),
        }
    }
    rows
}

/// 「商品規格」每一列（去掉 Markdown 清單符號與粗體）
pub fn spec_rows(specs: &str) -> Vec<String> {
    specs.lines().map(strip_list_marks).filter(|l| !l.is_empty()).collect()
}

fn strip_list_marks(line: &str) -> String {
    let t = line.trim();
    let t = ["- ", "* ", "・", "• "].iter().find_map(|m| t.strip_prefix(m)).unwrap_or(t);
    t.replace("**", "").trim().to_owned()
}

fn is_faq(line: &str) -> bool {
    line.contains("常見問題") || line.starts_with("Q:") || line.starts_with("Q：")
}

fn short_phrase(line: &str, max_chars: usize) -> String {
    if let Some(rest) = line.strip_prefix('【') {
        if let Some(end) = rest.find('】') {
            return truncate(rest[..end].trim(), max_chars);
        }
    }
    // 沒有【標題】：取第一個子句（遇到句號或逗號就停），再限制字數
    let clause = line.split(|c| SENTENCE_END.contains(&c) || CLAUSE_END.contains(&c)).next().unwrap_or(line);
    truncate(clause.trim(), max_chars)
}

fn truncate(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}
