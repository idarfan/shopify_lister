use super::config::XPostConfig;
use super::gate::*;
use super::template::{evaluate, finalize, render, PostInput};
use crate::db::image_text_store::{StoredBlock, StoredImage};
use crate::db::translation_store::SectionRow;

fn section(name: &str, status: &str) -> SectionRow {
    SectionRow {
        section: name.into(),
        source_hash: String::new(),
        source_text: String::new(),
        raw_translation: "- 【好喝】: 很好喝。".into(),
        edited_translation: None,
        status: status.into(),
        warnings_json: None,
        error: None,
    }
}

fn image(idx: i64, replacement: Option<&str>, retext: Option<&str>) -> StoredImage {
    StoredImage {
        id: idx,
        idx,
        url: format!("https://x/{idx}.jpg"),
        local_path: format!("image_store/K/{idx:02}.jpg"),
        text_translated: true,
        replacement_path: replacement.map(Into::into),
        text_judgement: None,
        retext_path: retext.map(Into::into),
        retext_bg_path: None,
        use_original: false,
    }
}

#[test]
fn use_original_image_is_not_a_candidate() {
    let mut retexted = image(1, None, Some("r1.png"));
    retexted.use_original = true;
    let mut uploaded = image(2, Some("u2.png"), None);
    uploaded.use_original = true;
    let kept = image(3, None, Some("r3.png"));
    let c = candidate_images(&[retexted, uploaded, kept], &[]).images;
    assert_eq!(c.iter().map(|i| i.idx).collect::<Vec<_>>(), [3], "整張改用原圖的不能附（原圖不能附）");
}

#[test]
fn approved_features_and_specs_enable_the_button() {
    assert!(text_gate(&[section("features", "approved"), section("specs", "approved")]).is_ok());
    // 裁示 38 以前 image_text 不列入；改成有就必須 approved，見 unapproved_image_text_disables_the_button
}

#[test]
fn unapproved_or_missing_sections_disable_with_reason() {
    let e = text_gate(&[section("features", "draft"), section("specs", "approved")]).unwrap_err();
    assert!(e.contains("商品特色") && e.contains("draft"), "{e}");
    let e = text_gate(&[section("features", "approved")]).unwrap_err();
    assert!(e.contains("商品規格還沒有譯文"), "{e}");
    let e = text_gate(&[section("features", "approved"), section("specs", "approved"), section("description", "failed")])
        .unwrap_err();
    assert!(e.contains("商品說明"), "有 description 也要 approved：{e}");
}

#[test]
fn only_translated_images_are_candidates() {
    let imgs = [
        image(1, None, None),                                  // 原圖（以圖為主）：不列入
        image(2, None, Some("retext/img02.png")),              // 換字圖
        image(3, Some("replaced/img03.png"), Some("retext/img03.png")), // 上傳的優先
    ];
    let c = candidate_images(&imgs, &[]).images;
    assert_eq!(c.iter().map(|p| (p.idx, p.path.as_str(), p.source)).collect::<Vec<_>>(),
        [(2, "retext/img02.png", ImageSource::Retext), (3, "replaced/img03.png", ImageSource::Uploaded)]);
}

fn judged(idx: i64, judgement: &str) -> StoredImage {
    StoredImage { text_judgement: Some(judgement.into()), ..image(idx, None, None) }
}

#[test]
fn photo_images_are_candidates_with_the_original_file() {
    // P38（使用者裁示 2026-12-21）：判定「以圖為主」、沒有要翻的字的圖，可以用原圖附
    let imgs = [
        judged(1, "以圖為主：商品外觀照，只有品牌標誌"),
        judged(2, "圖文說明：特色說明"),             // 有說明文字但沒換字：仍不列入
        image(3, None, None),                        // 沒有判斷（還沒翻圖片）：不列入
        image(4, None, Some("retext/img04.png")),
    ];
    let c = candidate_images(&imgs, &[]).images;
    assert_eq!(
        c.iter().map(|p| (p.idx, p.path.as_str(), p.source)).collect::<Vec<_>>(),
        [(1, "image_store/K/01.jpg", ImageSource::Photo), (4, "retext/img04.png", ImageSource::Retext)]
    );
}

#[test]
fn uploaded_image_wins_over_photo_original() {
    let img = StoredImage { replacement_path: Some("replaced/img01.png".into()), ..judged(1, "以圖為主：包裝照") };
    let c = candidate_images(&[img], &[]).images;
    assert_eq!(c.iter().map(|p| (p.path.as_str(), p.source)).collect::<Vec<_>>(), [("replaced/img01.png", ImageSource::Uploaded)]);
}

#[test]
fn only_photo_images_enable_the_button() {
    let ok = [section("features", "approved"), section("specs", "approved")];
    assert!(button_gate(&ok, &candidate_images(&[judged(1, "以圖為主：商品照")], &[])).is_ok());
}

#[test]
fn source_labels_for_the_preview() {
    assert_eq!(ImageSource::Uploaded.label(), "上傳的翻譯圖");
    assert_eq!(ImageSource::Retext.label(), "換字圖");
    assert_eq!(ImageSource::Photo.label(), "原圖・以圖為主");
}

#[test]
fn no_translated_image_disables_the_button() {
    let ok = [section("features", "approved"), section("specs", "approved")];
    let e = button_gate(&ok, &candidate_images(&[image(1, None, None)], &[])).unwrap_err();
    assert!(e.contains("原圖不能附"), "{e}");
}

#[test]
fn default_selects_first_min_20() {
    let translated = |n: usize| (0..n).map(|i| post_image(i as i64 + 1, ImageSource::Retext)).collect::<Vec<_>>();
    assert_eq!(default_selection(&translated(3), 20), [true; 3]);
    let s = default_selection(&translated(25), 20);
    assert_eq!(s.iter().filter(|x| **x).count(), 20);
    assert!(!s[20] && s[19]);
}

fn post_image(idx: i64, source: ImageSource) -> PostImage {
    PostImage { idx, path: format!("p{idx}.jpg"), source }
}

#[test]
fn photo_originals_start_unticked() {
    // P40（使用者裁示 2026-12-21）：原圖預設不勾，讓使用者自己勾；翻譯好的圖照舊預設勾
    let imgs = [
        post_image(1, ImageSource::Photo),
        post_image(2, ImageSource::Retext),
        post_image(3, ImageSource::Uploaded),
        post_image(4, ImageSource::Photo),
    ];
    assert_eq!(default_selection(&imgs, 20), [false, true, true, false]);
}

#[test]
fn limit_counts_only_ticked_translated_images() {
    let mut imgs = vec![post_image(1, ImageSource::Photo)];
    imgs.extend((2..=4).map(|i| post_image(i, ImageSource::Retext)));
    assert_eq!(default_selection(&imgs, 2), [false, true, true, false], "上限只算預設勾的翻譯圖");
}

#[test]
fn all_photo_product_starts_with_nothing_ticked_and_cannot_fill() {
    let imgs = [post_image(1, ImageSource::Photo), post_image(2, ImageSource::Photo)];
    let s = default_selection(&imgs, 20);
    assert_eq!(s, [false, false]);
    assert_eq!(image_blocker(s.iter().filter(|x| **x).count()).as_deref(), Some("至少要勾 1 張圖"));
    assert_eq!(image_blocker(1), None);
}

#[test]
fn ticking_the_21st_is_blocked() {
    let imgs: Vec<_> = (1..=25).map(|i| post_image(i, ImageSource::Retext)).collect();
    let s = default_selection(&imgs, 20);
    assert!(toggle(&s, 22, 20).unwrap_err().contains("最多附 20 張"));
    let freed = toggle(&s, 0, 20).unwrap();
    assert!(toggle(&freed, 22, 20).unwrap()[22], "先取消一張就能勾");
}

fn eval_for(input: &PostInput) -> super::template::Evaluation {
    let config = XPostConfig::default();
    evaluate(&finalize(&render(input, &config)), input, &config)
}

fn filled() -> PostInput {
    PostInput {
        emoji: "🎉".into(),
        title_spec: "蔬菜湯 16袋".into(),
        name: "蔬菜湯".into(),
        price_twd: "2397".into(),
        features: "- 【好喝】: 很好喝。".into(),
        specs: "- **品牌**：KAGOME".into(),
        ..PostInput::default()
    }
}

#[test]
fn zero_images_cannot_fill() {
    assert!(fill_blockers(&eval_for(&filled()), 1).is_empty());
    assert_eq!(fill_blockers(&eval_for(&filled()), 0), ["至少要勾 1 張圖"]);
}

/// P1 r1 質詢 3：品名沒填 → 不能填入；售價選填（使用者裁示 11），沒填不擋
#[test]
fn blank_name_cannot_fill_but_blank_price_can() {
    let blank = PostInput { name: String::new(), title_spec: String::new(), price_twd: "  ".into(), ..filled() };
    assert_eq!(fill_blockers(&eval_for(&blank), 1), ["品名還沒填"]);
    let no_price = PostInput { price_twd: String::new(), ..filled() };
    assert!(fill_blockers(&eval_for(&no_price), 1).is_empty());
}

fn block(image_idx: i64, zh: &str, rendered: &str, keep_original: bool) -> StoredBlock {
    let style = serde_json::from_value(serde_json::json!({
        "boxes": [], "align": "left", "face": "sans", "bold": false, "rendered": rendered
    }))
    .unwrap();
    StoredBlock {
        id: image_idx * 10,
        image_idx,
        role: String::new(),
        ja: "原文".into(),
        zh: zh.into(),
        zh_raw: zh.into(),
        edited: zh != rendered,
        duplicate_of_text: false,
        include_choice: None,
        included: false,
        retext: Some(style),
        keep_original,
        accepted: false,
    }
}

/// 使用者裁示（2026-12-07）：圖上還是舊譯文的換字圖不列入附圖，並提醒
#[test]
fn stale_retext_images_are_excluded_with_a_note() {
    let imgs = [image(2, None, Some("retext/img02.png")), image(3, None, Some("retext/img03.png"))];
    let blocks = [block(2, "新譯文", "舊譯文", false), block(3, "一樣", "一樣", false)];
    let c = candidate_images(&imgs, &blocks);
    assert_eq!(c.images.iter().map(|p| p.idx).collect::<Vec<_>>(), [3]);
    assert_eq!(c.stale_notes.len(), 1);
    assert!(c.stale_notes[0].contains("圖 2") && c.stale_notes[0].contains("重畫"));
}

#[test]
fn uploaded_or_kept_original_blocks_are_not_stale() {
    let imgs = [image(2, Some("replaced/img02.png"), Some("retext/img02.png")), image(3, None, Some("retext/img03.png"))];
    let blocks = [block(2, "新譯文", "舊譯文", false), block(3, "新譯文", "舊譯文", true)];
    let c = candidate_images(&imgs, &blocks);
    assert_eq!(c.images.len(), 2, "上傳的翻譯圖優先；取消（用原圖）的段不算舊譯文");
    assert!(c.stale_notes.is_empty());
}

#[test]
fn all_stale_disables_button_and_lists_them() {
    let ok = [section("features", "approved"), section("specs", "approved")];
    let c = candidate_images(&[image(2, None, Some("retext/img02.png"))], &[block(2, "新", "舊", false)]);
    let e = button_gate(&ok, &c).unwrap_err();
    assert!(e.contains("圖 2 還是舊譯文"), "{e}");
}

/// 使用者裁示 19（P6 r1 質詢 2）：售價有填但不是數字 → 擋下；留空仍可填入
#[test]
fn non_numeric_price_blocks_fill() {
    for bad in ["iyr", "2,397", "約2400", "2397元", "23.5"] {
        let input = PostInput { price_twd: bad.into(), ..filled() };
        assert_eq!(fill_blockers(&eval_for(&input), 1), [super::gate::PRICE_INVALID], "{bad}");
    }
    for good in ["2397", " 2397 ", "２３９７", ""] {
        let input = PostInput { price_twd: good.into(), ..filled() };
        assert!(fill_blockers(&eval_for(&input), 1).is_empty(), "{good}");
    }
}

/// 裁示 38：注意事項取自圖片文字，有 image_text 也要 approved；沒有 image_text 不擋
#[test]
fn unapproved_image_text_disables_the_button() {
    let base = [section("features", "approved"), section("specs", "approved")];
    assert!(text_gate(&base).is_ok(), "沒有圖片文字不擋");
    let e = text_gate(&[base[0].clone(), base[1].clone(), section("image_text", "draft")]).unwrap_err();
    assert!(e.contains("圖片文字"), "{e}");
    assert!(text_gate(&[base[0].clone(), base[1].clone(), section("image_text", "approved")]).is_ok());
}

// ── P47：fill_threads 後端張數防線（P40 r1 質詢 1）──

#[test]
fn fill_count_blocks_zero_images() {
    assert_eq!(fill_image_count_blocker(0, 20).as_deref(), Some("至少要勾 1 張圖"));
}

#[test]
fn fill_count_allows_one_to_max() {
    assert_eq!(fill_image_count_blocker(1, 20), None);
    assert_eq!(fill_image_count_blocker(20, 20), None, "剛好上限可以送");
}

#[test]
fn fill_count_blocks_over_max() {
    assert_eq!(fill_image_count_blocker(21, 20).as_deref(), Some("最多勾 20 張圖"));
    assert_eq!(fill_image_count_blocker(4, 3).as_deref(), Some("最多勾 3 張圖"), "上限照參數，不寫死");
}
