use super::*;

/// KAGOME 實例（譯文節錄）：■ 小標、・ 項目、※ 註記全擠在一行
const KAGOME: &str = "■商品概要 KAGOME的「滿滿蔬菜湯禮盒 SO-50」，是可長期常溫保存的湯品。省去切菜的備料工序。 ■風味詳情（口味與特色） 可享受精選的3種經典風味。 ・番茄湯: 在洋蔥等9種蔬菜中慢火燉煮而成的湯品。 ・南瓜湯: 以南瓜為基底。搭配8種蔬菜。 ※本品並未包含原料蔬菜的全部成分，但可用於補充蔬菜。";

#[test]
fn kagome_one_liner_becomes_headings_items_and_sentences() {
    let md = structure(KAGOME);
    assert_eq!(
        md,
        "### 商品概要\n\
KAGOME的「滿滿蔬菜湯禮盒 SO-50」，是可長期常溫保存的湯品。\n\
省去切菜的備料工序。\n\
\n\
### 風味詳情（口味與特色）\n\
可享受精選的3種經典風味。\n\
\n\
- **番茄湯**: 在洋蔥等9種蔬菜中慢火燉煮而成的湯品。\n\
- **南瓜湯**: 以南瓜為基底。\n\
\x20 搭配8種蔬菜。\n\
\n\
※本品並未包含原料蔬菜的全部成分，但可用於補充蔬菜。"
    );
}

#[test]
fn structure_is_idempotent() {
    let once = structure(KAGOME);
    assert_eq!(structure(&once), once);
    let features = "- 【鹽分1g以下】: 控制在1g以下。熱量也僅50kcal。\n- 【4種風味】: 綜合組。";
    let once = structure(features);
    assert_eq!(once, "- 【鹽分1g以下】: 控制在1g以下。\n  熱量也僅50kcal。\n- 【4種風味】: 綜合組。");
    assert_eq!(structure(&once), once);
}

#[test]
fn keeps_every_character() {
    let strip = |s: &str| -> String {
        s.replace("### ", "").replace(['■', '・'], "").replace("- ", "").replace("**", "").chars().filter(|c| !c.is_whitespace()).collect()
    };
    assert_eq!(strip(&structure(KAGOME)), strip(KAGOME));
}

#[test]
fn middle_dot_inside_words_is_not_a_list() {
    assert_eq!(structure("番茄・南瓜・豆子4種。採用調理包。"), "番茄・南瓜・豆子4種。\n採用調理包。");
    assert_eq!(structure("■對口味・成分的講究 每1餐。"), "### 對口味・成分的講究\n每1餐。");
}

#[test]
fn sentence_keeps_closing_quote() {
    assert_eq!(sentences("推薦作為「再加1道」。」接著。"), vec!["推薦作為「再加1道」。」", "接著。"]);
    assert_eq!(sentences("沒有句號"), vec!["沒有句號"]);
}

#[test]
fn long_or_empty_heading_stays_text() {
    let long = format!("■{}", "長".repeat(MAX_HEADING_CHARS + 1));
    assert_eq!(structure(&long), long);
    assert_eq!(structure("■洗いやすいラウンドフォルム"), "### 洗いやすいラウンドフォルム");
}

#[test]
fn spec_lines_unchanged() {
    let specs = "- **品牌**：KAGOME\n- **尺寸**：4 個 (x 4)";
    assert_eq!(structure(specs), specs);
}

/// 上傳 Shopify 的 HTML：小標、清單、每句一段；清單後續句子在同一項內換行
#[test]
fn shopify_html_has_headings_lists_and_line_breaks() {
    let html = crate::models::markdown_to_shopify_html(&format!("## 商品說明\n{}", structure(KAGOME)));
    assert!(html.starts_with("<h3>商品說明</h3>\n<h4>商品概要</h4>\n<p>KAGOME的"), "{}", html);
    assert!(html.contains("<p>省去切菜的備料工序。</p>"), "{}", html);
    assert!(html.contains("<li><strong>南瓜湯</strong>: 以南瓜為基底。<br>搭配8種蔬菜。</li>"), "{}", html);
    assert!(html.contains("</ul>\n<p>※本品"), "{}", html);
}

const NUTRITION: &str = "- 番茄湯 營養成分標示（1 袋/160g 含量）熱量 67kcal 蛋白質 2.3g 脂肪 1.4g 鉀 330mg ●數值為分析所得的推估值。\n- 南瓜湯 營養成分標示（1 袋/160g 含量）熱量 81kcal 蛋白質 2.4g 鉀 310mg ●數值為分析所得的推估值。";

#[test]
fn nutrition_run_becomes_bold_title_and_one_value_per_line() {
    let want = "**番茄湯 營養成分標示（1 袋/160g 含量）**\n\n- 熱量：67kcal\n- 蛋白質：2.3g\n- 脂肪：1.4g\n- 鉀：330mg\n\n●數值為分析所得的推估值。\n\n**南瓜湯 營養成分標示（1 袋/160g 含量）**\n\n- 熱量：81kcal\n- 蛋白質：2.4g\n- 鉀：310mg\n\n●數值為分析所得的推估值。";
    let once = structure(NUTRITION);
    assert_eq!(once, want);
    assert_eq!(structure(&once), once);
    let strip = |s: &str| -> String { s.replace("- ", "").replace(['*', '：'], "").chars().filter(|c| !c.is_whitespace()).collect() };
    assert_eq!(strip(&once), strip(NUTRITION));
}

#[test]
fn nutrition_needs_three_number_unit_pairs() {
    assert_eq!(structure("- 熱量 67kcal 蛋白質 2.3g"), "- 熱量 67kcal 蛋白質 2.3g");
    assert_eq!(structure("內容量 160g×4袋。"), "內容量 160g×4袋。");
    assert_eq!(structure("エネルギー 50kcal たんぱく質 １.８g 食塩相当量 0.8g"), "- エネルギー：50kcal\n- たんぱく質：１.８g\n- 食塩相当量：0.8g");
}

#[test]
fn nutrition_html_is_heading_paragraph_and_list() {
    let html = crate::models::markdown_to_shopify_html(&structure(NUTRITION));
    assert!(html.contains("<p><strong>番茄湯 營養成分標示（1 袋/160g 含量）</strong></p>"), "{}", html);
    assert!(html.contains("<li>熱量：67kcal</li>"), "{}", html);
    assert!(html.contains("<p>●數值為分析所得的推估值。</p>"), "{}", html);
}
