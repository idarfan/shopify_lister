use super::*;

fn cat(short: &str, name: &str, leaf: bool) -> Category {
    Category {
        id: format!("{GID_PREFIX}{short}"),
        name: name.to_owned(),
        full_name: format!("上層 > {name}"),
        is_leaf: leaf,
    }
}

#[test]
fn short_id_only_for_real_category_gids() {
    assert_eq!(short_id("gid://shopify/TaxonomyCategory/ma-2-2-4"), Some("ma-2-2-4"));
    assert_eq!(short_id("gid://shopify/TaxonomyCategory/sg"), Some("sg"), "最上層也是合法 ID");
    for bad in [
        "ma-2-2-4",
        "gid://shopify/Product/123",
        "gid://shopify/TaxonomyCategory/",
        "gid://shopify/TaxonomyCategory/MA-2",
        "gid://shopify/TaxonomyCategory/ma-2-",
        "gid://shopify/TaxonomyCategory/ma-x",
        "gid://shopify/TaxonomyCategory/abc-1",
    ] {
        assert_eq!(short_id(bad), None, "{bad}");
        assert!(!is_valid_gid(bad), "{bad}");
    }
    assert_eq!(cat("hg-7-7-1", "一氧化碳偵測器", true).short_id(), "hg-7-7-1");
}

#[test]
fn only_leaf_with_valid_id_is_selectable() {
    assert!(selectable(&cat("sg-4-2-3", "露營燈具", true)).is_ok());
    let parent = selectable(&cat("ha-15-16-1", "手電筒", false)).unwrap_err();
    assert!(parent.contains("最末端"), "{parent}");
    let mut bad = cat("sg-4-2-3", "露營燈具", true);
    bad.id = "sg-4-2-3".to_owned();
    assert!(selectable(&bad).unwrap_err().contains("格式"));
}

#[test]
fn terms_drop_models_sizes_and_latin_names() {
    // 實際上架過的標題（P0 盤點）
    assert_eq!(
        suggest_terms("LED露營燈 手電筒兩用 防滴IPX4 150流明 象牙白 三菱電機 CL-9301C"),
        vec!["露營燈", "手電筒兩用", "防滴", "流明", "象牙白", "三菱電機"]
    );
    assert_eq!(
        suggest_terms("鈦杯 日本燕三条製 300ml/450ml 附蓋兩杯組｜可直火 露營戶外馬克杯 PYKES PEAK"),
        vec!["鈦杯", "日本燕三条製", "附蓋兩杯組", "可直火", "露營戶外馬克杯"]
    );
    assert_eq!(suggest_terms("一氧化碳偵測器 日本Figaro感測器 CO濃度／溫度／濕度三合一"),
        vec!["一氧化碳偵測器", "日本", "感測器", "濃度", "溫度", "濕度三合一"]);
}

#[test]
fn terms_are_unique_capped_and_skip_single_chars() {
    assert_eq!(suggest_terms("杯 杯子 杯子 Cup"), vec!["杯子"], "單字與重複不搜");
    assert!(suggest_terms("").is_empty());
    assert!(suggest_terms("PYKES PEAK 300ml").is_empty(), "全英數沒有詞可搜");
    let many = suggest_terms("甲甲 乙乙 丙丙 丁丁 戊戊 己己 庚庚 辛辛");
    assert_eq!(many.len(), MAX_TERMS);
    assert_eq!(many[0], "甲甲");
}

#[test]
fn suggestions_round_robin_leaf_only_unique_max_three() {
    let per_term = vec![
        vec![cat("sg-4-2-3", "露營燈具", true), cat("ha-15-16-1-3", "提燈", true)],
        vec![cat("ha-15-16-1", "手電筒", false), cat("ha-14-6", "手電筒配件", true)],
        vec![cat("sg-4-2-3", "露營燈具", true)],
        vec![cat("hg-1-1", "其他", true)],
    ];
    let got: Vec<String> = pick_suggestions(&per_term).iter().map(|c| c.short_id().to_owned()).collect();
    // 第 1 輪：露營燈具、手電筒配件（手電筒不是最末端）、露營燈具重複略過、其他 → 已滿 3 個
    assert_eq!(got, vec!["sg-4-2-3", "ha-14-6", "hg-1-1"]);
}

#[test]
fn suggestions_empty_when_no_leaf() {
    assert!(pick_suggestions(&[]).is_empty());
    assert!(pick_suggestions(&[vec![cat("ha-15-16", "手電筒/頭燈", false)], vec![]]).is_empty());
    let one = pick_suggestions(&[vec![cat("sg-4-2-3", "露營燈具", true)]]);
    assert_eq!(one.len(), 1);
}

fn seo_with(category: Option<Category>) -> crate::models::SeoInputs {
    crate::models::SeoInputs { category, ..Default::default() }
}

fn field5(seo: &crate::models::SeoInputs, overrides: &std::collections::BTreeMap<usize, String>) -> crate::models::ShopifyFieldRow {
    crate::models::build_shopify_61_fields_with_seo("露營燈", "", 1000.0, 0.3, &[], "https://example.com/item/1", overrides, seo)
        .into_iter()
        .find(|r| r.index == crate::models::FIELD_CATEGORY)
        .unwrap()
}

#[test]
fn field_05_is_chosen_short_id_or_blank_never_general() {
    let none = field5(&seo_with(None), &Default::default());
    assert_eq!(none.value, "", "沒選留空，不再填「一般商品」");
    assert!(none.field_name.starts_with("Product Category"));
    let chosen = field5(&seo_with(Some(cat("sg-4-2-3", "露營燈具", true))), &Default::default());
    assert_eq!(chosen.value, "sg-4-2-3", "CSV 填類別 ID");
    assert!(chosen.is_custom);
}

#[test]
fn field_05_typed_override_is_ignored() {
    let overrides: std::collections::BTreeMap<usize, String> = [(crate::models::FIELD_CATEGORY, "一般商品".to_owned())].into();
    let row = field5(&seo_with(Some(cat("sg-4-2-3", "露營燈具", true))), &overrides);
    assert_eq!(row.value, "sg-4-2-3", "只能從選擇器選，和寫入 Shopify 的是同一個 ID");
    assert!(!row.is_overridden);
}
