//! P2 驗證規則測試：每條規則都有通過與不通過的案例。

use super::super::numbers::extract;
use super::super::schema::{parse_image_output, parse_text_output};
use super::*;

fn rules(report: &Report) -> Vec<Rule> {
    report.errors.iter().map(|f| f.rule).collect()
}

fn ok(source: &str, translation: &str) {
    let report = validate_text(source, translation);
    assert!(!report.has_errors(), "應通過：{} → {}，實際 {:?}", source, translation, report.errors);
}

fn fails(source: &str, translation: &str, rule: Rule) {
    let report = validate_text(source, translation);
    assert_eq!(rules(&report), [rule], "應只違反 {:?}：{} → {}，實際 {:?}", rule, source, translation, report.errors);
}

// ── 前處理：NFKC ──

#[test]
fn nfkc_fullwidth_quantity_passes() {
    // 規格指定案例：「４Ｌ→4L」通過
    ok("容量４Ｌ", "容量4L");
    assert_eq!(normalize("４Ｌ"), "4L");
}

// ── 數字 ──

#[test]
fn numbers_kept_or_missing() {
    ok("賞味期間5.5年", "保存期限5.5年");
    ok("2,510位", "第2510名");
    fails("賞味期間5.5年", "保存期限5年", Rule::Number);
}

#[test]
fn man_unit_equivalents() {
    // 規格指定案例：「1万円→1萬日圓」通過；10000 也算相符
    ok("1万円", "1萬日圓");
    ok("1万円", "10000日圓");
    ok("1.5万円", "15,000日圓");
    fails("1万円", "1000日圓", Rule::Number);
    // P4 實測：數字和「萬」之間有空白也要相符
    ok("１万円", "1 萬日圓");
    ok("2 億", "2億");
    fails("1万円", "1 千日圓", Rule::Number);
}

#[test]
fn number_canonical_forms() {
    let t = extract("084個 3.60kg 1,200 10,00 1億");
    let numbers: Vec<&str> = t.numbers.iter().map(String::as_str).collect();
    assert_eq!(numbers, ["0", "10", "100000000", "1200", "3.6", "84"]);
}

// ── 數量（數字＋單位） ──

#[test]
fn quantity_unit_kept_or_dropped() {
    ok("重量860 g", "重量860g");
    ok("26.2 x 17.3 cm", "26.2 x 17.3 cm");
    fails("重量860 g", "重量860公克", Rule::Quantity);
}

// ── 型號 ──

#[test]
fn model_kept_or_dropped() {
    ok("型番 CP518-GR", "型號 CP518-GR");
    ok("SO-50 160g×4種", "SO-50 160g×4種");
    fails("型番 CP518-GR", "型號 CP518", Rule::Model);
}

#[test]
fn quantity_like_tokens_are_not_models() {
    let t = extract("4L 160g CP518-GR B084DRZ4JQ");
    let models: Vec<&str> = t.models.iter().map(String::as_str).collect();
    assert_eq!(models, ["B084DRZ4JQ", "CP518-GR"]);
}

// ── 假名 ──

#[test]
fn kana_left_in_translation() {
    // 規格指定案例（D6 無保留清單）：譯文殘留「ブリタ」判 error
    fails("ブリタの浄水器", "ブリタ濾水壺", Rule::Kana);
    fails("ほうじ茶", "ほうじ茶", Rule::Kana);
    // 「・」中文也用，不算假名
    ok("品番・型番", "品號・型號");
    ok("ブリタの浄水器", "BRITA 濾水壺");
}

// ── 簡體字 ──

#[test]
fn simplified_chars_detected() {
    // 規格指定案例：混入「视频」判 error
    fails("動画付き", "附视频", Rule::Simplified);
    ok("動画付き", "附影片");
    // 「后」「台」「里」「干」本身也是繁體字，不誤判
    ok("皇后 台 里 干", "皇后 台 里 干");
    // r2 審查問題 1：臺灣常用寫法（TWVariants 值、教育部甲表）不可誤判
    ok("ベッド 高峰 ちまき 族群", "床墊 高峰 粽子 族群");
    ok("日干し", "晒乾 并排 發霉");
    // 使用者裁示 B：秘、凄、栖 放行
    ok("秘訣", "秘訣 凄美 栖息");
    // 審查質詢 1：与、机、气、体 臺灣文案不會這樣寫，仍要擋
    let report = validate_text("体", "与机气体");
    assert_eq!(rules(&report), [Rule::Simplified]);
    for c in ['与', '机', '气', '体'] {
        assert!(report.errors[0].message.contains(c), "「{}」應仍在字表：{}", c, report.errors[0].message);
    }
    // 使用者裁示：「万」要寫成「萬」（使用者指定字）
    fails("1万円", "1万日圓", Rule::Simplified);
    let report = validate_text("発送", "发货");
    assert_eq!(rules(&report), [Rule::Simplified]);
    assert_eq!(report.errors[0].message, "譯文有簡體字：发货");
}

// ── Markdown 標題 ──

#[test]
fn headings_same_or_changed() {
    let src = "## 商品特色\n- a\n\n## 商品規格\n- b";
    ok(src, "## 商品特色\n- 甲\n\n## 商品規格\n- 乙");
    fails(src, "## 商品特色\n- 甲\n- 乙", Rule::Headings);
    fails(src, "# 商品特色\n- 甲\n\n## 商品規格\n- 乙", Rule::Headings);
    ok("#5 は番号", "#5 是編號"); // 「#5」不是標題
}

// ── JSON schema ──

#[test]
fn text_output_schema() {
    let good = r#"{"features":"a","specs":"b","description":"c","title_zh":"t","seo_title":"s","seo_description":"d","handle_keywords":"a-b-c","tags":["x"]}"#;
    let parsed = parse_text_output(good).unwrap();
    assert_eq!(parsed.features, "a");
    assert_eq!(parsed.title_zh, "t");
    assert_eq!(parsed.tags, ["x"]);
    for bad in [
        r#"{"features":"a","specs":"b","description":"c"}"#,          // 缺 SEO 欄位
        r#"{"features":"a","specs":"b","description":"c","title_zh":"t","seo_title":"s","seo_description":"d","handle_keywords":"a-b-c","tags":[],"x":1}"#, // 多欄位
        r#"{"features":1,"specs":"b","description":"c","title_zh":"t","seo_title":"s","seo_description":"d","handle_keywords":"a-b-c","tags":[]}"#, // 型別錯
        "這不是 JSON",
    ] {
        assert_eq!(parse_text_output(bad).unwrap_err().rule, Rule::Schema, "{}", bad);
    }
}

#[test]
fn image_output_schema_and_roles() {
    let good = r#"{"image_kind":"圖文說明","reason":"說明圖","blocks":[{"role":"特色","ja":"長期保存","zh":"長期保存"}]}"#;
    assert_eq!(parse_image_output(good).unwrap().blocks.len(), 1);
    let bad_role = r#"{"image_kind":"圖文說明","reason":"","blocks":[{"role":"廣告","ja":"a","zh":"b"}]}"#;
    assert_eq!(parse_image_output(bad_role).unwrap_err().rule, Rule::Schema);
    let missing = r#"{"image_kind":"圖文說明","reason":"","blocks":[{"role":"特色","ja":"a"}]}"#;
    assert_eq!(parse_image_output(missing).unwrap_err().rule, Rule::Schema);
    let no_kind = r#"{"blocks":[]}"#;
    assert_eq!(parse_image_output(no_kind).unwrap_err().rule, Rule::Schema, "P6：要先判斷圖片類型");
    let bad_kind = r#"{"image_kind":"照片","reason":"","blocks":[]}"#;
    assert_eq!(parse_image_output(bad_kind).unwrap_err().rule, Rule::Schema);
    // 以圖為主：即使回了區塊也不留
    let photo = r#"{"image_kind":"以圖為主","reason":"包裝盒照片","blocks":[{"role":"其他","ja":"水ぬれ注意","zh":"小心潮濕"}]}"#;
    let out = parse_image_output(photo).unwrap();
    assert!(out.blocks.is_empty());
    assert_eq!(super::super::schema::judgement_text(&out), "以圖為主：包裝盒照片");
}

// ── 整段 ──

#[test]
fn full_section_passes_and_report_serializes() {
    let src = "## 商品特色\n- 製造日から賞味期間5.5年\n- 160g×4種×各4袋\n\n## 商品規格\n- **型番**：SO-50\n- **商品の重量**：2.56 Kilograms";
    let tr = "## 商品特色\n- 自製造日起保存期限5.5年\n- 160g×4種×各4袋\n\n## 商品規格\n- **型號**：SO-50\n- **商品重量**：2.56 Kilograms";
    let report = validate_text(src, tr);
    assert!(!report.has_errors(), "{:?}", report.errors);
    let bad = validate_text(src, "## 商品特色\n- 保存期限5年\n- 160克×4種×各4袋");
    let json = serde_json::to_string(&bad).unwrap();
    assert!(json.contains(r#""rule":"number""#) && json.contains(r#""rule":"headings""#), "{}", json);
}
