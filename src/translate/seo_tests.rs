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
