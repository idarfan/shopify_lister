use super::*;

fn good() -> TextOutput {
    TextOutput {
        features: "a".into(),
        specs: "b".into(),
        description: "c".into(),
        title_zh: "BRITA 濾水壺 2.4L 附濾芯".into(),
        seo_title: "BRITA 濾水壺 2.4L 家用濾水壺推薦".into(),
        seo_description: "BRITA 濾水壺容量 2.4L，適合小家庭日常飲水使用，濾芯可過濾水中雜質與異味，壺身輕巧好拿取，放在冰箱門邊也不占空間，是每天喝好水的簡單又安心的選擇。".into(),
        handle_keywords: "brita-water-filter-pitcher".into(),
        tags: ["濾水壺", "淨水", "廚房用品", "日本選物", "居家"].iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn good_seo_passes() {
    assert!(validate_seo(&good()).is_empty(), "{:?}", validate_seo(&good()));
}

#[test]
fn overlong_kana_and_source_word_fail() {
    let mut o = good();
    o.title_zh = "あ".repeat(61);
    assert!(!validate_seo(&o).is_empty());
    let mut o = good();
    o.seo_title = "Amazon 熱銷濾水壺".into();
    assert!(validate_seo(&o).iter().any(|f| f.message.contains("進貨來源")));
    let mut o = good();
    o.title_zh = o.seo_title.clone();
    assert!(validate_seo(&o).iter().any(|f| f.message.contains("不可整句相同")));
}

#[test]
fn description_length_and_price_fail() {
    let mut o = good();
    o.seo_description = "太短了。".into();
    assert!(validate_seo(&o).iter().any(|f| f.message.contains("70～160")));
    let mut o = good();
    o.seo_description = format!("{}運費另計，歡迎選購參考看看喔。", "這是一款實用的家用濾水壺，容量充足適合全家人每天使用，過濾效果穩定可靠。".repeat(2));
    assert!(validate_seo(&o).iter().any(|f| f.message.contains("價格/運費")));
}

#[test]
fn handle_keywords_and_tags_fail() {
    let mut o = good();
    o.handle_keywords = "Brita Water".into();
    assert!(!validate_seo(&o).is_empty());
    let mut o = good();
    o.handle_keywords = "brita".into();
    assert!(!validate_seo(&o).is_empty(), "少於 3 個字不合格");
    let mut o = good();
    o.tags = vec!["濾水壺".into(), "濾水壺".into(), "淨水".into(), "廚房".into(), "居家".into()];
    assert!(validate_seo(&o).iter().any(|f| f.message.contains("重複")));
    let mut o = good();
    o.tags = vec!["只有一個".into()];
    assert!(!validate_seo(&o).is_empty());
}

#[test]
fn overlong_handle_keywords_cut_to_first_six_and_others_kept() {
    // T2：P5 驗收商品實際產出（7 個字）→ 只留前 6 個，其他四項照用
    let mut o = good();
    o.handle_keywords = "bal-car-battery-charger-12v-24v-25a".into();
    let c = check_seo(&o);
    assert_eq!(c.handle_keywords, "bal-car-battery-charger-12v-24v");
    assert!(c.dropped.is_empty(), "{:?}", c.dropped);
    assert!(c.notes[0].contains("只留前 6 個"), "{:?}", c.notes);
    assert_eq!(c.title_zh, o.title_zh);
    assert!(validate_seo(&o).is_empty(), "截短後算合格");
}

#[test]
fn each_item_dropped_on_its_own() {
    // T2 裁示 1：不合格的那一項清空，其他照用
    let mut o = good();
    o.handle_keywords = "Brita Water".into();
    o.tags = vec!["只有一個".into()];
    let c = check_seo(&o);
    assert!(c.handle_keywords.is_empty() && c.tags.is_empty());
    assert_eq!((c.title_zh.as_str(), c.seo_title.as_str()), (o.title_zh.as_str(), o.seo_title.as_str()));
    assert_eq!(c.seo_description, o.seo_description);
    assert_eq!(c.dropped.len(), 2, "{:?}", c.dropped);
    assert!(c.dropped.iter().any(|d| d.starts_with("網址關鍵字")) && c.dropped.iter().any(|d| d.starts_with("標籤")));
    assert!(!c.all_dropped());
    let mut o = good();
    o.title_zh = "あ".into();
    let c = check_seo(&o);
    assert!(c.title_zh.is_empty() && !c.seo_title.is_empty(), "中文標題有假名只丟中文標題");
}

#[test]
fn all_five_bad_means_all_dropped() {
    let o = TextOutput {
        features: "a".into(), specs: "b".into(), description: "c".into(),
        title_zh: String::new(), seo_title: String::new(), seo_description: String::new(),
        handle_keywords: String::new(), tags: vec![],
    };
    let c = check_seo(&o);
    assert!(c.all_dropped() && c.dropped.len() == 5, "{:?}", c.dropped);
}
