//! 爬蟲解析單元測試；資料取自 B0D4C8KZ3Q 實際頁面偵察
//! （偵察原始檔放在開發者本機的審查證據資料夾 shopify-lister-scraper-recon/B0D4C8KZ3Q.json，不在 repo 內）。

use super::*;

const IMG: &str = "https://m.media-amazon.com/images/I/";
const APLUS: &str = "https://m.media-amazon.com/images/S/aplus-media-library-service-media/";

fn rows(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn original_url_strips_size_suffix() {
    assert_eq!(original_image_url(&format!("{}51GBISqQIEL._AC_SL1500_.jpg", IMG)), format!("{}51GBISqQIEL.jpg", IMG));
    assert_eq!(original_image_url(&format!("{}61yGL4uk5jL.jpg", IMG)), format!("{}61yGL4uk5jL.jpg", IMG));
    assert_eq!(
        original_image_url(&format!("{}d69744f1-3d55.__CR0,0,970,300_PT0_SX970_V1___.jpg", APLUS)),
        format!("{}d69744f1-3d55.jpg", APLUS)
    );
    assert_eq!(original_image_url(&format!("{}51-ozB-8QJL.jpg?x=1", IMG)), format!("{}51-ozB-8QJL.jpg", IMG));
    // 實機（2026-12-03）：Amazon 回傳 AVIF 實驗路徑，改回標準路徑
    let w = "https://m.media-amazon.com/images/W/BW_MEDIAX_AVIF_MEASUREMENT_1306696-T4/images/";
    assert_eq!(original_image_url(&format!("{}I/51GBISqQIEL._AC_SL1500_.jpg", w)), format!("{}51GBISqQIEL.jpg", IMG));
    assert_eq!(
        original_image_url(&format!("{}S/aplus-media-library-service-media/40da1ec3.jpg", w)),
        format!("{}40da1ec3.jpg", APLUS)
    );
}

#[test]
fn images_are_gallery_then_aplus_only() {
    let gallery: Vec<String> = ["51GBISqQIEL", "61yGL4uk5jL", "51qfI4gtG+L", "51-ozB-8QJL", "51XLtj9+WJL", "61mKk6AVV4L", "61HQCmR8qoL"]
        .iter()
        .map(|id| format!("{}{}._AC_SL1500_.jpg", IMG, id))
        .collect();
    let aplus = vec![
        format!("{}aaa.__CR0,0,970,300_PT0_SX970_V1___.jpg", APLUS),
        format!("{}bbb.__CR0,0,300,600_PT0_SX150_V1___.jpg", APLUS),
        format!("{}aaa.jpg", APLUS), // 重複
        "https://m.media-amazon.com/images/G/09/grey-pixel.gif".to_owned(), // 佔位圖
        String::new(),
    ];
    let raw = RawPage { gallery, aplus, ..RawPage::default() };
    let mut notes = vec![];
    let images = pick_images(&raw, &mut notes);
    assert!(notes.is_empty(), "{:?}", notes);
    assert_eq!(images.len(), 9, "{:#?}", images);
    assert_eq!(images[0], format!("{}51GBISqQIEL.jpg", IMG));
    assert_eq!(images[6], format!("{}61HQCmR8qoL.jpg", IMG));
    assert_eq!(images[7], format!("{}aaa.jpg", APLUS));
    assert_eq!(images[8], format!("{}bbb.jpg", APLUS));
}

#[test]
fn gallery_duplicates_are_removed() {
    let raw = RawPage {
        gallery: strings(&[&format!("{}51GBISqQIEL._AC_SL1500_.jpg", IMG), &format!("{}51GBISqQIEL._AC_SX679_.jpg", IMG)]),
        ..RawPage::default()
    };
    assert_eq!(pick_images(&raw, &mut vec![]).len(), 1);
}

#[test]
fn missing_gallery_falls_back_to_one_main_image() {
    let raw = RawPage {
        main_image: strings(&[&format!("{}MAIN1._AC_SL1500_.jpg", IMG), &format!("{}MAIN2._AC_SX679_.jpg", IMG)]),
        ..RawPage::default()
    };
    let mut notes = vec![];
    assert_eq!(pick_images(&raw, &mut notes), vec![format!("{}MAIN1.jpg", IMG)]);
    assert_eq!(notes, ["找不到商品圖庫，只抓到主圖"]);
    let mut notes = vec![];
    assert!(pick_images(&RawPage::default(), &mut notes).is_empty());
    assert_eq!(notes, ["抓不到商品圖"]);
}

fn cp518_rows() -> Vec<(String, String)> {
    rows(&[
        ("ブランド", "三菱ケミカル・クリンスイ"),
        ("特徴", "フィルター交換インジケーター"),
        ("商品の寸法", "25.7長さ x 12.8幅 x 28.1高さ cm"),
        ("容量", "3.6 リットル"),
        ("商品の重量", "860 g"),
        ("特殊機能", "フィルター交換インジケーター"),
        ("品目寸法（L x W x H）", "25.7長さ x 12.8幅 x 28.1高さ cm"),
        ("ブランド名", "三菱ケミカル・クリンスイ"),
        ("メーカー型番", "CP518-GR"),
        ("型番", "CP518-GR"),
        ("生産国", "日本"),
        ("Amazon 売れ筋ランキング", "ホーム＆キッチン - 19,930位"),
        ("ASIN", "B0D4C8KZ3Q"),
        ("おすすめ度", "4.1 var dpAcrHasRegisteredArcLinkClickAction; P.when('A', 'ready').execute(function(A) {})"),
        ("\u{200e}メーカー :", "\u{200e}三菱ケミカル・クリンスイ"),
    ])
}

#[test]
fn specs_drop_noise_and_merge_synonyms() {
    let specs = clean_specs(&cp518_rows(), "");
    let keys: Vec<&str> = specs.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["ブランド", "商品の寸法", "商品の重量", "容量", "メーカー", "特徴", "型番", "生産国"]);
    assert_eq!(specs[2].1, "860 g");
    assert_eq!(specs[4].1, "三菱ケミカル・クリンスイ", "方向控制字元要去掉");
}

#[test]
fn product_kind_row_is_dropped() {
    // 上架欄位 T5 決定 1：Amazon 規格表的「商品種別」可能寫錯（P5 電瓶充電器寫「サンシェード」），不放進說明
    let bal = rows(&[("ブランド", "BAL"), ("原産国", "中国"), ("商品種別", "サンシェード"), ("保証内容", "メーカー1年保証")]);
    let keys: Vec<String> = clean_specs(&bal, "").into_iter().map(|(k, _)| k).collect();
    assert_eq!(keys, ["ブランド", "原産国", "保証内容"]);
    let desc = build_description(&[], &clean_specs(&bal, ""), "");
    assert!(!desc.contains("商品種別") && !desc.contains("サンシェード") && desc.contains("原産国"), "{desc}");
}

#[test]
fn long_values_are_noise() {
    let long = "あ".repeat(201);
    assert!(clean_specs(&rows(&[("説明", &long)]), "").is_empty());
}

#[test]
fn size_label_added_only_without_size_spec() {
    let specs = clean_specs(&rows(&[("容量", "1L")]), "最大容量モデル(ろ過水容量2.2L)");
    assert!(specs.contains(&("サイズ".to_owned(), "最大容量モデル(ろ過水容量2.2L)".to_owned())));
    let specs = clean_specs(&cp518_rows(), "最大容量モデル");
    assert!(!specs.iter().any(|(k, _)| k == "サイズ"));
}

#[test]
fn description_has_three_sections_in_order() {
    let specs = clean_specs(&cp518_rows(), "");
    let md = build_description(
        &strings(&["【超大容量】2.2L", "この商品について", "  "]),
        &specs,
        "いつでも頼れるグランドサイズ\n\n■洗いやすいラウンドフォルム\n",
    );
    let a = md.find("## 商品特色").unwrap();
    let b = md.find("## 商品規格").unwrap();
    let c = md.find("## 商品說明").unwrap();
    assert!(a < b && b < c, "{}", md);
    assert!(md.contains("- 【超大容量】2.2L\n"));
    assert!(!md.contains("この商品について"));
    assert!(md.contains("- **商品の重量**：860 g"));
    assert!(md.ends_with("## 商品說明\nいつでも頼れるグランドサイズ\n\n### 洗いやすいラウンドフォルム"), "{}", md);
}

#[test]
fn description_omits_missing_sections() {
    assert_eq!(build_description(&[], &[], "本文"), "## 商品說明\n本文");
    assert_eq!(build_description(&[], &[], ""), "");
}

#[test]
fn weight_prefers_spec_then_text_then_zero() {
    let specs = clean_specs(&cp518_rows(), "");
    assert!((parse_weight(&specs, &strings(&["商品の重量 2 kg"])) - 0.86).abs() < 1e-9);
    assert!((parse_weight(&[], &strings(&["梱包サイズ 30 x 20 x 10 cm; 1.2 kg"])) - 1.2).abs() < 1e-9);
    assert!((parse_weight(&[], &strings(&["重量：1,250グラム"])) - 1.25).abs() < 1e-9);
    assert_eq!(parse_weight(&[], &strings(&["容量 64 GB", "重量 未記載"])), 0.0);
    assert_eq!(parse_weight(&rows(&[("商品の重量", "不明")]), &[]), 0.0);
}

#[test]
fn parse_page_reports_unknown_weight_and_price() {
    let raw = RawPage {
        title: " 商品 ".to_owned(),
        price_text: "￥3,780".to_owned(),
        gallery: strings(&[&format!("{}A._AC_.jpg", IMG)]),
        ..RawPage::default()
    };
    let parsed = parse_page(raw);
    assert_eq!(parsed.product.title, "商品");
    assert_eq!(parsed.product.price_jpy, 3780.0);
    assert_eq!(parsed.product.weight_kg, 0.0);
    assert_eq!(parsed.notes, ["重量未知，請手動輸入"]);
}

#[test]
fn price_text_with_yen_sign_and_comma() {
    // 實機（2026-12-06）B084DRZ4JQ：extract.js 取「1回限りの購入」的 .a-offscreen textContent
    let raw = RawPage { price_text: "￥5,218".to_owned(), ..Default::default() };
    assert_eq!(parse_page(raw).product.price_jpy, 5218.0);
    let empty = RawPage { price_text: " ".to_owned(), ..Default::default() };
    assert_eq!(parse_page(empty).product.price_jpy, 0.0);
}

#[test]
fn voyager_item_details_rows() {
    // 實機（2026-12-06）B084DRZ4JQ 新版面「商品詳細」：「品番・型番」照原標籤保留（使用者裁示），
    // メーカー型番 仍併入「型番」；英文重量單位可解析
    let specs = clean_specs(
        &rows(&[
            ("品番・型番", "4901306036839"),
            ("メーカー型番", "4901306036839"),
            ("商品の重量", "2.56 Kilograms"),
            ("ASIN ‏ : ‎", "B084DRZ4JQ"),
        ]),
        "",
    );
    let keys: Vec<&str> = specs.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["商品の重量", "品番・型番", "型番"]);
    assert_eq!(specs[1].1, "4901306036839");
    assert_eq!(specs[2].1, "4901306036839");
    assert!((parse_weight(&specs, &[]) - 2.56).abs() < 1e-9);
    assert!((parse_weight(&rows(&[("商品の重量", "500 grams")]), &[]) - 0.5).abs() < 1e-9);
}

#[test]
fn ids_come_from_raw_rows_before_cleaning() {
    // translation-spec D3：ASIN 雖不顯示在說明裡，識別值仍要取到；品番・型番優先於型番
    let voyager = extract_ids(&rows(&[
        ("品番・型番", "4901306036839"),
        ("メーカー型番", "MK-1"),
        ("ASIN ‏ : ‎", "B084DRZ4JQ"),
    ]));
    assert_eq!(voyager.asin.as_deref(), Some("B084DRZ4JQ"));
    assert_eq!(voyager.item_model.as_deref(), Some("4901306036839"));
    assert_eq!(voyager.maker_model.as_deref(), Some("MK-1"));
    let old = extract_ids(&rows(&[("型番", "CP518-GR"), ("型番", "X")]));
    assert_eq!(old.item_model.as_deref(), Some("CP518-GR"), "舊版面讀「型番」，同鍵取第一筆");
    assert_eq!((old.asin, old.maker_model), (None, None));
}
