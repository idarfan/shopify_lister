//! P1：開始填網頁／匯出 CSV 前的廠商檢查

use super::*;

fn product(description: &str) -> ListedProduct {
    ListedProduct {
        id: "t".to_owned(),
        amazon_url: "https://www.amazon.co.jp/dp/TEST".to_owned(),
        title: "測試".to_owned(),
        description_text: description.to_owned(),
        price_jpy: 1000.0,
        jpy_to_twd_rate: 0.21,
        multiplier: 1.0,
        weight_kg: 0.3,
        forwarding_fee_twd: 0.0,
        domestic_shipping_twd: 0.0,
        final_price_twd: 500.0,
        image_urls: vec![],
        shopify_field_overrides: BTreeMap::new(),
        updated_at: String::new(),
    }
}

fn raw_seo(raw: &str) -> SeoInputs {
    SeoInputs { vendor_sources: vec![raw.to_owned()], ..Default::default() }
}

fn with_vendor(v: &str) -> BTreeMap<usize, String> {
    [(FIELD_VENDOR, v.to_owned())].into_iter().collect()
}

#[tokio::test]
async fn blank_or_forbidden_vendor_blocked_before_any_network_call() {
    // 空白、固定禁止值、型號都在連線讀店名之前就擋下（擋下的錯誤指向 #04，不是連線錯誤）
    let p = product("");
    let seo = raw_seo("- **ブランド**：Sensereo\n- **型番**：Bastion");
    for v in ["", "   ", "我的商店", "My Store", "Bastion"] {
        let err = vendor_gate(&p, &seo, &with_vendor(v)).await.unwrap_err();
        assert!(err.contains("#04"), "{:?} → {}", v, err);
    }
    let err = vendor_gate(&p, &seo, &with_vendor("Bastion")).await.unwrap_err();
    assert!(err.contains("建議：Sensereo"), "{}", err);
}

#[tokio::test]
async fn kana_only_brand_without_english_blocked_with_fill_hint() {
    let p = product("- **品牌**：可果美");
    let seo = raw_seo("- **ブランド**：カゴメ\n- **メーカー**：カゴメ");
    let err = vendor_gate(&p, &seo, &BTreeMap::new()).await.unwrap_err();
    assert!(err.contains("請填漢字或英文品牌名"), "{}", err);
}

#[test]
fn review_reflects_decision_override_and_cached_shop_name() {
    let p = product("- **品牌**：Ginyanma\n- **製造商**：晃祐堂");
    let seo = raw_seo("- **ブランド**：ぎんやんま\n- **メーカー**：晃祐堂");
    let r = review_with(&p, &seo, &BTreeMap::new(), &ShopName::Cached("某店".into()));
    assert_eq!(r.vendor, "晃祐堂");
    assert!(!r.overridden);
    assert_eq!(r.decision.rule, crate::vendor::Rule::MakerKanji);
    assert!(r.check.blocks.is_empty() && r.check.warnings.is_empty(), "{:?}", r.check);
    let r = review_with(&p, &seo, &with_vendor("某店"), &ShopName::Cached("某店".into()));
    assert!(r.overridden);
    assert!(!r.check.blocks.is_empty(), "等於上次存的店名要擋");
}

#[test]
fn alias_remembered_only_for_kana_brand_with_english_vendor() {
    let kana = inputs(&["- **ブランド**：ぎんやんま".to_owned()], "");
    assert_eq!(alias_to_remember(&kana, " Ginyanma "), Some((alias_key("ぎんやんま"), "Ginyanma".to_owned())));
    assert_eq!(alias_to_remember(&kana, "晃祐堂"), None, "漢字不是英文名");
    let latin = inputs(&["- **ブランド**：Sensereo".to_owned()], "");
    assert_eq!(alias_to_remember(&latin, "Sensereo"), None, "品牌本來就是英文");
}

#[test]
fn vendor_of_reads_field_four_with_override() {
    let p = product("- **ブランド**：Sensereo\n- **型番**：Bastion");
    let seo = SeoInputs::default();
    assert_eq!(vendor_of(&p, &seo, &BTreeMap::new()), "Sensereo", "品牌優先，不是型號");
    assert_eq!(vendor_of(&p, &seo, &with_vendor(" 晃祐堂 ")), "晃祐堂");
}

/// 實機資料核對（唯讀，手動跑）：`P1_DB=<已安裝版 products.db 的副本> cargo test real_db_vendors -- --ignored --nocapture`
#[test]
#[ignore]
fn real_db_vendors() {
    let path = std::env::var("P1_DB").expect("請設 P1_DB");
    let conn = crate::db::open_db(std::path::Path::new(&path)).unwrap();
    let shop = vendor_store::cached_shop_name(&conn).map(ShopName::Cached).unwrap_or(ShopName::Unknown);
    let mut blanks = Vec::new();
    for p in crate::db::get_all_products_in(&conn).unwrap() {
        let seo = crate::db::product_seo_store::seo_inputs(&conn, &p.amazon_url, &p.image_urls);
        let r = review_with(&p, &seo, &p.shopify_field_overrides, &shop);
        let raw = format!("原文品牌={:?} 原文製造商={:?} 譯文品牌={:?}", r.inputs.raw_brand, r.inputs.raw_maker, r.inputs.zh_brand);
        println!(
            "{} | {} | {} | 自動={} | 規則={} | 畫面={}{} | 選項={:?} | 擋下={:?} | 提醒={:?}",
            p.id, p.title.chars().take(14).collect::<String>(), raw, r.decision.value, r.decision.rule.label(), r.vendor,
            if r.overridden { "（手動）" } else { "" },
            r.decision.choices.iter().map(|c| format!("{}:{}", c.label, c.value)).collect::<Vec<_>>(),
            r.check.blocks, r.check.warnings
        );
        if r.decision.value.is_empty() {
            blanks.push(format!("{}（{}）", p.id, p.title.chars().take(20).collect::<String>()));
        }
    }
    println!("留空的品牌清單：{:?}", blanks);
}
