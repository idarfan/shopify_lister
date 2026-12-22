use super::config::XPostConfig;
use super::extras::Term;
use super::template::*;

/// P5 以前寫出的設定檔範本（固定的價格說明與寄送行都在範本裡）
const LEGACY_TEMPLATE: &str = "{emoji} {品名規格}｜團購預購\n#團購開始\n{品名} NT${台幣售價}\n此價格含稅含郵寄費用，價格遠低於國內通路售價\n{賣點}\n{適用情境}\n\n🔆 {品名}｜售價: NT${台幣售價}\n\n・{規格}\n\n📦 台灣國內採郵局寄送，請務必提供郵局收件地址\n📲 需以個人名義申報通關，你必須安裝並設定好 EZ WAY 易利委\n✋ 要跟團的請在下方留言＋1";

const FEATURES: &str = "- 【5.5年長期保存的緊急食品・儲備】: 自製造日起賞味期限5.5年。\n- 【鹽分1g以下】: 每1餐份控制在1g以下。\n- **常溫可直接食用**，免去切菜燉煮的麻煩。\n- 【4種風味・精巧收納】: 番茄・南瓜。\n";
const SPECS: &str = "- **品牌**：KAGOME\n- **口味**：蔬菜\n- **原產國**：日本\n";
const IMAGE_TEXT: &str = "### 商品特色\n- 5.5年保存\n### 注意事項\n- 請勿直火加熱，\n- 以免破裂。\n- 開封後請盡快食用\n### 其他\n- 禮盒";

fn input() -> PostInput {
    PostInput {
        emoji: "🎉".into(),
        title_spec: "可果美 蔬菜湯 160g×16袋".into(),
        name: "可果美 蔬菜湯".into(),
        price_twd: "2397".into(),
        features: FEATURES.into(),
        specs: SPECS.into(),
        image_text: IMAGE_TEXT.into(),
        scenario: String::new(),
        opener: String::new(),
        price_terms: [Term::Include, Term::Include, Term::Exclude, Term::Unset],
        shipping: [false, true, true],
    }
}

#[test]
fn renders_the_group_buy_template() {
    let text = finalize(&render(&input(), &XPostConfig::default()));
    let expected = "🎉 可果美 蔬菜湯 160g×16袋｜團購預購
#團購開始

5.5年長期保存的緊急食品・儲備｜鹽分1g以下｜常溫可直接食用

🔆 可果美 蔬菜湯｜售價: NT$2397
此價格含國際運費、含稅、不含全家店到店運費

📌 商品特色
・5.5年長期保存的緊急食品・儲備：自製造日起賞味期限5.5年。
・鹽分1g以下：每1餐份控制在1g以下。
・常溫可直接食用，免去切菜燉煮的麻煩。
・4種風味・精巧收納：番茄・南瓜。

📐 商品規格
・品牌：KAGOME
・口味：蔬菜
・原產國：日本

⚠️ 注意事項
・請勿直火加熱，以免破裂。
・開封後請盡快食用

📦 台灣國內採郵局寄送，請務必提供郵局收件地址
📲 需以個人名義申報通關，你必須安裝並設定好 EZ WAY 易利委
✋ 要跟團的請在下方留言＋1";
    assert_eq!(text, expected);
    let e = evaluate(&text, &input(), &XPostConfig::default());
    assert!(e.ok(), "{:?}", e);
}

#[test]
fn blank_scenario_shows_placeholder_then_is_removed() {
    let preview = render(&input(), &XPostConfig::default());
    assert!(preview.contains(SCENARIO_PLACEHOLDER), "預覽留提示行給使用者填");
    assert!(!finalize(&preview).contains(SCENARIO_PLACEHOLDER), "沒填就整行刪掉");
    let filled = PostInput { scenario: "防災儲備、忙碌晚餐".into(), ..input() };
    let text = finalize(&render(&filled, &XPostConfig::default()));
    assert!(text.contains("\n防災儲備、忙碌晚餐\n"));
}

#[test]
fn list_line_counts_equal_rows() {
    let text = finalize(&render(&input(), &XPostConfig::default()));
    assert_eq!(text.lines().filter(|l| l.starts_with('・')).count(), 4 + 3 + 2, "特色 4＋規格 3＋注意事項 2");
}

/// 裁示 37：特色每點「標題：說明全文」，沒有【標題】用整句；常見問題不放
#[test]
fn feature_rows_keep_full_text() {
    assert_eq!(
        feature_rows("- 【日本製感測器】\u{3000}採用 Figaro 感測器。偵測範圍1000ppm。\n- 【只有標題】\n- **常溫**可直接食用。\n- 【常見問題】: Q: 這是？"),
        ["日本製感測器：採用 Figaro 感測器。偵測範圍1000ppm。", "只有標題", "常溫可直接食用。"]
    );
}

/// 裁示 38：只取「### 注意事項」那一段，逗號結尾的行接到下一行
#[test]
fn caution_rows_take_only_caution_section_and_join_broken_lines() {
    assert_eq!(caution_rows(IMAGE_TEXT), ["請勿直火加熱，以免破裂。", "開封後請盡快食用"]);
    assert!(caution_rows("### 商品特色\n- 5.5年保存").is_empty(), "沒有注意事項段");
    assert!(caution_rows("").is_empty());
}

/// 特色、規格、注意事項沒有內容：那一段連同標題行一起拿掉，不留孤零零的標題
#[test]
fn empty_lists_drop_their_headings() {
    let bare = PostInput { features: String::new(), specs: String::new(), image_text: String::new(), ..input() };
    let text = finalize(&render(&bare, &XPostConfig::default()));
    assert!(!text.contains("商品特色") && !text.contains("商品規格") && !text.contains("注意事項"), "{text}");
    assert!(!text.contains("\n\n\n"), "不留連續空行：{text}");
}

#[test]
fn selling_points_are_short_phrases() {
    assert_eq!(selling_points(FEATURES, 20), ["5.5年長期保存的緊急食品・儲備", "鹽分1g以下", "常溫可直接食用"]);
    let long = "- 只需用微波爐加熱約1分半就能完成彷彿花時間親手製作的湯品，料多豐富。";
    assert_eq!(selling_points(long, 10), ["只需用微波爐加熱約1"]);
    assert!(selling_points("- 【常見問題】: Q: 這是？", 20).is_empty(), "常見問題不當賣點");
}

#[test]
fn missing_name_blocks_fill_but_price_is_optional() {
    let blank = PostInput { price_twd: String::new(), name: String::new(), ..input() };
    let text = finalize(&render(&blank, &XPostConfig::default()));
    let e = evaluate(&text, &blank, &XPostConfig::default());
    assert_eq!(e.missing, ["品名"]);
    assert!(!e.ok());
    let no_price = PostInput { price_twd: "  ".into(), ..input() };
    let text = finalize(&render(&no_price, &XPostConfig::default()));
    assert!(evaluate(&text, &no_price, &XPostConfig::default()).ok(), "只缺售價可以填入");
}

#[test]
fn blank_price_removes_price_text_and_note_line() {
    let no_price = PostInput { price_twd: String::new(), ..input() };
    let text = finalize(&render(&no_price, &XPostConfig::default()));
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(&lines[..3], ["🎉 可果美 蔬菜湯 160g×16袋｜團購預購", "#團購開始", ""], "團購開始下面留一行空白（裁示 39）");
    assert!(lines.contains(&"🔆 可果美 蔬菜湯"));
    assert!(!text.contains("NT$") && !text.contains("售價") && !text.contains("此價格"), "{text}");
    // 有填售價時照舊
    let text = finalize(&render(&input(), &XPostConfig::default()));
    assert!(text.matches("NT$2397").count() == 1 && text.contains("🔆 可果美 蔬菜湯｜售價: NT$2397\n此價格含國際運費"));
}

#[test]
fn drop_price_variants() {
    assert_eq!(drop_price("{品名} NT${台幣售價}"), "{品名}");
    assert_eq!(drop_price("🔆 {品名}｜售價: NT${台幣售價}"), "🔆 {品名}");
    assert_eq!(drop_price("🔆 {品名} | 價格：${台幣售價} 元起"), "🔆 {品名} 元起");
    assert_eq!(drop_price("售價：NT${台幣售價}"), "");
    assert_eq!(drop_price("#團購開始"), "#團購開始");
}

#[test]
fn price_note_lines_come_from_config() {
    let legacy = XPostConfig { template: LEGACY_TEMPLATE.into(), price_note_lines: vec![], ..XPostConfig::default() };
    let text = render(&PostInput { price_twd: String::new(), ..input() }, &legacy);
    assert!(text.contains("此價格含稅含郵寄費用"), "設定檔清空就不刪說明行");
}

/// 舊設定檔的範本：固定的價格說明行與寄送行拿掉，改由按鍵決定，結果與 P6 預設範本相同
/// （兩者讀設定檔時都會自動換成新預設，見 config_tests）
#[test]
fn legacy_template_renders_same_as_p6_default() {
    let legacy = XPostConfig { template: LEGACY_TEMPLATE.into(), ..XPostConfig::default() };
    let p6 = XPostConfig { template: super::config::OLD_DEFAULT_TEMPLATES[0].into(), ..XPostConfig::default() };
    for inp in [input(), PostInput { price_terms: Default::default(), shipping: [false; 3], ..input() }] {
        assert_eq!(render(&inp, &legacy), render(&inp, &p6));
    }
    assert_eq!(super::config::OLD_DEFAULT_TEMPLATES[1], LEGACY_TEMPLATE);
}

#[test]
fn buttons_insert_price_note_under_price_and_shipping_before_last_line() {
    let inp = PostInput { shipping: [true, true, true], ..input() };
    let text = finalize(&render(&inp, &XPostConfig::default()));
    let tail: Vec<&str> = text.lines().rev().take(4).collect();
    assert_eq!(tail, ["✋ 要跟團的請在下方留言＋1", "📲 需以個人名義申報通關，你必須安裝並設定好 EZ WAY 易利委", "📦 台灣國內採郵局寄送，請務必提供郵局收件地址", "🏪 採用全家店到店寄送"]);
    let none = PostInput { price_terms: Default::default(), shipping: [false; 3], ..input() };
    let text = finalize(&render(&none, &XPostConfig::default()));
    assert!(!text.contains("此價格") && !text.contains("🏪") && !text.contains("📦") && !text.contains("📲"), "{text}");
    // 沒填售價就不出價格說明（沒有售價可說明）
    let text = render(&PostInput { price_twd: String::new(), ..input() }, &XPostConfig::default());
    assert!(!text.contains("此價格"));
}

#[test]
fn over_limit_blocks_fill() {
    let config = XPostConfig { x_char_limit: 100, ..XPostConfig::default() };
    let text = finalize(&render(&input(), &config));
    let e = evaluate(&text, &input(), &config);
    assert!(e.over_limit() && !e.ok());
}

#[test]
fn source_text_with_forbidden_word_is_reported() {
    let bad = PostInput { specs: "- **販売元**：Amazon.co.jp\n".into(), ..input() };
    let text = finalize(&render(&bad, &XPostConfig::default()));
    let e = evaluate(&text, &bad, &XPostConfig::default());
    assert_eq!(e.problems.len(), 1);
    assert!(e.problems[0].message().contains("Amazon"));
}

/// 用真實 DB 的副本產生一篇預覽（送審證據用）：
/// `X_POST_DB=<副本路徑> X_POST_KEY=<product_key> cargo test real_db_sample -- --ignored --nocapture`
#[test]
#[ignore]
fn real_db_sample() {
    let db = std::env::var("X_POST_DB").expect("X_POST_DB");
    let key = std::env::var("X_POST_KEY").expect("X_POST_KEY");
    let conn = crate::db::open_db(std::path::Path::new(&db)).unwrap();
    let rows = crate::db::translation_store::load_sections(&conn, &key).unwrap();
    let text_of = |s: &str| {
        rows.iter()
            .find(|r| r.section == s)
            .map(|r| r.edited_translation.clone().unwrap_or_else(|| r.raw_translation.clone()))
            .unwrap_or_default()
    };
    let inp = PostInput {
        emoji: "🎉".into(),
        title_spec: "（品名規格：使用者手填）".into(),
        name: "（品名：使用者手填）".into(),
        price_twd: "（售價：使用者手填）".into(),
        features: text_of("features"),
        specs: text_of("specs"),
        image_text: text_of("image_text"),
        ..PostInput::default()
    };
    let config = XPostConfig::default();
    let text = finalize(&render(&inp, &config));
    let e = evaluate(&text, &inp, &config);
    println!("{text}\n---\n加權字數 {} / {}；禁止事項 {} 條", e.weighted, e.limit, e.problems.len());
    for p in &e.problems {
        println!("{}", p.message());
    }
}

/// P5 r1 質詢 1（使用者選 A）：售價空白卻還有價格字樣 → 提醒但不擋
#[test]
fn leftover_price_words_are_noted_without_blocking() {
    let inp = PostInput { price_twd: String::new(), ..input() };
    let custom = XPostConfig { template: "{品名}｜售價 {台幣售價} 元\n✋ 留言＋1".into(), ..XPostConfig::default() };
    let text = finalize(&render(&inp, &custom));
    let e = evaluate(&text, &inp, &custom);
    assert_eq!(e.notes.len(), 1, "{text}");
    assert!(e.notes[0].contains("「售價」"));
    assert!(e.ok(), "提醒不擋填入");
    let clean = finalize(&render(&inp, &XPostConfig::default()));
    assert!(evaluate(&clean, &inp, &XPostConfig::default()).notes.is_empty(), "預設範本不會有殘字");
    assert!(evaluate(&text, &input(), &custom).notes.is_empty(), "有填售價不提醒");
}

// ---- P51：開場白（裁示 72） ----

/// 真實商品：開場白空白時，新預設範本與 P50 以前的預設範本輸出逐字相同（X 與 Threads 都比）。
/// `P51_DIR=… cargo test --lib e2e_blank_opener_same_as_before -- --ignored --nocapture`
#[test]
#[ignore]
fn e2e_blank_opener_same_as_before() {
    use super::config::OLD_DEFAULT_TEMPLATES;
    use crate::db::translation_store::load_sections;
    let dir = std::path::PathBuf::from(std::env::var("P51_DIR").expect("P51_DIR"));
    let conn = crate::db::open_db(&dir.join("products.db")).unwrap();
    let mut stmt = conn.prepare("SELECT amazon_url, title, final_price_twd FROM listed_products").unwrap();
    let rows: Vec<(String, String, f64)> =
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect();
    let (new, old) = (XPostConfig::default(), with_template(OLD_DEFAULT_TEMPLATES[2]));
    for (url, title, twd) in rows {
        let key = crate::models::normalize_amazon_url(&url);
        let sections = load_sections(&conn, &key).unwrap();
        let text = |n: &str| sections.iter().find(|s| s.section == n).map(|s| s.effective().to_owned()).unwrap_or_default();
        let base = PostInput { emoji: "🎉".into(), features: text("features"), specs: text("specs"), image_text: text("image_text"), ..PostInput::default() };
        let i = crate::xpost::prefill::prefill(&base, &title, twd);
        let (a, b) = (render(&i, &new), render(&i, &old));
        assert_eq!(a, b, "{key}");
        assert_eq!(crate::xpost::threads::split_threads(&a), crate::xpost::threads::split_threads(&b), "{key}");
        println!("{key}：相同（{} 字元）", a.chars().count());
    }
}

const OPENER_TEXT: &str = "停電時最怕手電筒剛好沒電。你家防災包裡現在放的是幾號電池？";

fn with_template(template: &str) -> XPostConfig {
    XPostConfig { template: template.to_owned(), ..XPostConfig::default() }
}

#[test]
fn new_default_is_old_default_plus_opener_line() {
    use super::config::{DEFAULT_TEMPLATE, OLD_DEFAULT_TEMPLATES};
    assert_eq!(DEFAULT_TEMPLATE.strip_prefix("{開場白}\n\n"), Some(OLD_DEFAULT_TEMPLATES[2]));
}

#[test]
fn blank_opener_renders_exactly_like_template_without_it() {
    use super::config::OLD_DEFAULT_TEMPLATES;
    let old = with_template(OLD_DEFAULT_TEMPLATES[2]);
    for opener in ["", "  ", "\n"] {
        let i = PostInput { opener: opener.into(), ..input() };
        assert_eq!(render(&i, &XPostConfig::default()), render(&i, &old), "開場白「{opener:?}」");
    }
}

#[test]
fn opener_is_first_line_then_blank_then_title() {
    let i = PostInput { opener: format!("  {OPENER_TEXT} "), ..input() };
    let text = finalize(&render(&i, &XPostConfig::default()));
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], OPENER_TEXT);
    assert_eq!(lines[1], "");
    assert_eq!(lines[2], "🎉 可果美 蔬菜湯 160g×16袋｜團購預購");
}

#[test]
fn multi_line_opener_kept_as_is() {
    let i = PostInput { opener: "第一句。\n第二句？".into(), ..input() };
    let text = finalize(&render(&i, &XPostConfig::default()));
    assert!(text.starts_with("第一句。\n第二句？\n\n🎉 "), "{text}");
}

#[test]
fn opener_starts_threads_post_one() {
    let i = PostInput { opener: OPENER_TEXT.into(), ..input() };
    let chunks = crate::xpost::threads::split_threads(&render(&i, &XPostConfig::default()));
    assert!(chunks[0].starts_with(OPENER_TEXT), "{}", chunks[0]);
}

#[test]
fn opener_stays_first_when_price_line_is_moved() {
    // 改過的範本：售價行在清單後面，price_first 會把它搬到第一個清單前面（P50spec r1 審查官附帶要求）
    let custom = "{開場白}\n\n{emoji} {品名規格}\n{賣點}\n\n📌 商品特色\n・{特色}\n\n🔆 {品名}｜售價: NT${台幣售價}\n\n✋ 要跟團的請在下方留言＋1";
    let i = PostInput { opener: OPENER_TEXT.into(), ..input() };
    let text = finalize(&render(&i, &with_template(custom)));
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], OPENER_TEXT, "{text}");
    let price = lines.iter().position(|l| l.contains("售價")).unwrap();
    let feature = lines.iter().position(|l| l.contains("商品特色")).unwrap();
    assert!(price < feature, "售價行有被搬到特色前面：{text}");
}
