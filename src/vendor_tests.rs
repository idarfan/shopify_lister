use super::*;

fn no_alias() -> BTreeMap<String, String> {
    BTreeMap::new()
}

/// 原文品牌／製造商（翻譯前原始資料）＋譯文品牌（目前描述）
fn case(raw_brand: Option<&str>, raw_maker: Option<&str>, zh_brand: Option<&str>) -> VendorInputs {
    let mut raw = Vec::new();
    if let Some(b) = raw_brand {
        raw.push(format!("- **ブランド**：{}", b));
    }
    if let Some(m) = raw_maker {
        raw.push(format!("- **メーカー**：{}", m));
    }
    let current = zh_brand.map(|z| format!("- **品牌**：{}", z)).unwrap_or_default();
    inputs(&[raw.join("\n")], &current)
}

fn decided(raw_brand: Option<&str>, raw_maker: Option<&str>, zh_brand: Option<&str>) -> Decision {
    decide(&case(raw_brand, raw_maker, zh_brand), &no_alias())
}

// ── P1 決定 1 驗證表 ──

#[test]
fn table_kanji_brand_with_english_in_parenthesis() {
    let d = decided(Some("三菱電機(MITSUBISHI ELECTRIC)"), Some("三菱電機(MITSUBISHI ELECTRIC)"), None);
    assert_eq!(d.value, "三菱電機");
    assert_eq!(d.rule, Rule::BrandKanjiOverLatin);
    assert!(d.choices.is_empty(), "品牌＝製造商時不用選");
}

#[test]
fn table_kana_brand_uses_maker_kanji_and_offers_english() {
    let d = decided(Some("ぎんやんま"), Some("晃祐堂"), Some("Ginyanma"));
    assert_eq!(d.value, "晃祐堂");
    assert_eq!(d.rule, Rule::MakerKanji);
    assert_eq!(
        d.choices,
        vec![
            VendorChoice { label: "品牌（英文）", value: "Ginyanma".to_owned() },
            VendorChoice { label: "製造商", value: "晃祐堂".to_owned() },
        ],
        "審閱畫面仍列出品牌的英文名供改選"
    );
}

#[test]
fn table_maker_company_words_removed() {
    assert_eq!(decided(Some("ぎんやんま"), Some("株式会社晃祐堂"), Some("Ginyanma")).value, "晃祐堂");
    assert_eq!(decided(Some("ぎんやんま"), Some("晃祐堂 有限会社"), None).value, "晃祐堂");
    assert_eq!(decided(Some("ぎんやんま"), Some("(株)晃祐堂"), None).value, "晃祐堂");
}

#[test]
fn table_english_brand_kept_as_is() {
    let d = decided(Some("Sensereo"), Some("Sensereo"), None);
    assert_eq!(d.value, "Sensereo");
    assert_eq!(d.rule, Rule::BrandLatin);
}

#[test]
fn table_kana_brand_and_maker_use_translated_english() {
    let d = decided(Some("カゴメ"), Some("カゴメ"), Some("KAGOME"));
    assert_eq!(d.value, "KAGOME");
    assert_eq!(d.rule, Rule::EnglishName);
}

#[test]
fn table_translated_chinese_name_not_used() {
    let d = decided(Some("カゴメ"), Some("カゴメ"), Some("可果美"));
    assert_eq!(d.value, "", "譯文是中文：不自動採用");
    assert_eq!(d.rule, Rule::Blank);
}

#[test]
fn table_alias_table_used_before_translation() {
    let aliases: BTreeMap<String, String> = [(alias_key("カゴメ"), "KAGOME".to_owned())].into_iter().collect();
    let d = decide(&case(Some("カゴメ"), Some("カゴメ"), Some("可果美")), &aliases);
    assert_eq!(d.value, "KAGOME", "對照表已有英文");
    assert_eq!(d.rule, Rule::EnglishName);
}

#[test]
fn table_kana_brand_with_english_in_parenthesis() {
    let d = decided(Some("キャプテンスタッグ(CAPTAIN STAG)"), None, None);
    assert_eq!(d.value, "CAPTAIN STAG");
    assert_eq!(d.rule, Rule::BrandLatin);
}

#[test]
fn table_no_brand_maker_only() {
    assert_eq!(decided(None, Some("Vireon"), None).value, "Vireon");
}

#[test]
fn table_neither_brand_nor_maker_is_blank() {
    let d = decided(None, None, None);
    assert_eq!(d.value, "");
    assert_eq!(d.rule, Rule::Blank);
}

// ── 規則 1、混合、原文優先 ──

#[test]
fn kanji_brand_kept_exactly() {
    let d = decided(Some("晃祐堂"), Some("ぎんやんま"), Some("晃佑堂"));
    assert_eq!(d.value, "晃祐堂", "照原文字形，不改字");
    assert_eq!(d.rule, Rule::BrandKanji);
}

#[test]
fn kanji_kana_mixed_needs_confirm_prefilled_raw() {
    let d = decided(Some("山田のキッチン"), None, Some("OO Kitchen"));
    assert_eq!(d.value, "山田のキッチン");
    assert_eq!(d.rule, Rule::NeedsConfirm);
}

#[test]
fn raw_labels_win_over_translation() {
    let inp = inputs(&["- **ブランド**：Vireon".to_owned()], "- **品牌**：維隆");
    assert_eq!(decide(&inp, &no_alias()).value, "Vireon");
}

#[test]
fn raw_label_and_translated_label_same_result_when_english() {
    // P0 決定：原文「ブランド」與譯文「品牌」結果相同且不為空（英文名稱的情況）
    let from_raw = default_vendor(&["- **ブランド**：Vireon".to_owned()], "", &no_alias());
    let from_zh = default_vendor(&[], "- **品牌**：Vireon", &no_alias());
    assert_eq!(from_raw, "Vireon");
    assert_eq!(from_raw, from_zh);
}

#[test]
fn current_description_raw_label_counts() {
    // 還沒翻譯的商品：目前描述本身就是原文
    assert_eq!(default_vendor(&[], "- **ブランド名**：PYKES PEAK", &no_alias()), "PYKES PEAK");
}

#[test]
fn later_raw_source_fills_gap() {
    let sources = vec!["- **色**：白".to_owned(), "- **ブランド**：SONY".to_owned()];
    assert_eq!(default_vendor(&sources, "", &no_alias()), "SONY");
}

#[test]
fn models_collected_and_deduplicated() {
    let inp = inputs(&["- **型番**：Bastion\n- **モデル**：ＢＡＳＴＩＯＮ".to_owned()], "- **型號**：CL-9301C");
    assert_eq!(inp.models, ["Bastion", "CL-9301C"]);
}

#[test]
fn strip_label_handles_pasted_labels() {
    assert_eq!(strip_label("  品牌：Vireon "), "Vireon");
    assert_eq!(strip_label("ブランド: Sensereo"), "Sensereo");
    assert_eq!(strip_label("**ブランド**：晃祐堂"), "晃祐堂");
    assert_eq!(strip_label("品牌王"), "品牌王", "後面沒有冒號就不是標籤");
}
