use super::*;
use image::Rgba;

/// 上面深色平底、y ≥ 200 且 x ≥ split 是雜訊（像熊毛）的圖
fn half_noisy(split: u32) -> RgbaImage {
    RgbaImage::from_fn(600, 300, |x, y| {
        if y >= 200 && x >= split {
            let v = ((x * 37 + y * 91) % 13 * 15) as u8;
            Rgba([v, v / 2, 20, 255])
        } else {
            Rgba([8, 14, 10, 255])
        }
    })
}

#[test]
fn flat_dark_background_is_not_a_photo() {
    // 深色底標題（圖 5、6、10、12）：上下都是平的
    let img = half_noisy(600);
    assert!(photo_stretches(&img, &Rect { x0: 0, y0: 100, x1: 600, y1: 190 }, 90).is_empty());
}

#[test]
fn only_stretches_over_the_photo_are_picked_and_joined() {
    // 圖 7：字的上面是黑底，只有右段下面是熊毛
    let img = half_noisy(360);
    let got = photo_stretches(&img, &Rect { x0: 0, y0: 110, x1: 600, y1: 200 }, 90);
    assert_eq!(got, vec![Rect { x0: 360, y0: 110, x1: 600, y1: 200 }]);
}

#[test]
fn a_box_at_the_image_edge_does_not_panic() {
    let img = half_noisy(0);
    let got = photo_stretches(&img, &Rect { x0: 500, y0: 240, x1: 600, y1: 300 }, 90);
    assert_eq!(got.len(), 1, "上面一條是雜訊、下面超出圖外");
}

fn stretches(b: Rect, gradients: &[u32]) -> Stretches {
    let spans = gradients.iter().enumerate().map(|(i, &g)| ((b.x0 + i as i32 * 100, b.x0 + (i as i32 + 1) * 100), g));
    Stretches { b, line_h: 100, gradients: spans.collect() }
}

#[test]
fn dim_forest_counts_only_in_an_image_that_already_has_a_photo() {
    // P24：圖 2 第二行暗樹林（2～3）；同一張圖第一行右端有確定的照片（≥ 4）
    let line1 = stretches(Rect { x0: 0, y0: 0, x1: 300, y1: 100 }, &[1, 2, 9]);
    let line2 = stretches(Rect { x0: 0, y0: 150, x1: 400, y1: 250 }, &[3, 0, 2, 3]);
    let got = photo_regions(&[line1, line2]);
    let pick = |b: Rect, dim: bool| PhotoStretch { b, line_h: 100, dim };
    assert_eq!(
        got,
        vec![
            pick(Rect { x0: 200, y0: 0, x1: 300, y1: 100 }, false),
            pick(Rect { x0: 100, y0: 0, x1: 200, y1: 100 }, true),
            pick(Rect { x0: 0, y0: 150, x1: 100, y1: 250 }, true),
            pick(Rect { x0: 200, y0: 150, x1: 400, y1: 250 }, true),
        ]
    );
}

#[test]
fn an_image_without_a_sure_photo_keeps_the_strict_threshold() {
    // 純色深底的圖（圖 5、10、12）：沒有段達 4，2～3 的段也不算照片
    let title = stretches(Rect { x0: 0, y0: 0, x1: 300, y1: 100 }, &[3, 2, 1]);
    assert!(photo_regions(&[title]).is_empty());
}

/// P26 小字：框 (100,100)-(200,120)、字高 20；`noisy(x, y)` 為真的地方是照片雜訊，其餘是平底
fn small_case(noisy: impl Fn(u32, u32) -> bool) -> RgbaImage {
    RgbaImage::from_fn(300, 200, |x, y| {
        if noisy(x, y) {
            let v = ((x * 37 + y * 91) % 13 * 15) as u8;
            Rgba([v, v, v, 255])
        } else {
            Rgba([128, 128, 128, 255])
        }
    })
}

const SMALL_BOX: Rect = Rect { x0: 100, y0: 100, x1: 200, y1: 120 };

fn small_picked(img: &RgbaImage, others: &[Rect]) -> Vec<u32> {
    measure_small(img, &SMALL_BOX, 20, others).gradients.iter().map(|&(_, g)| g).collect()
}

#[test]
fn small_text_on_a_photo_is_picked() {
    // 營火照片上的第二行小字：上下左右都是照片
    let got = small_picked(&small_case(|_, _| true), &[SMALL_BOX]);
    assert_eq!(got.len(), 5);
    assert!(got.iter().all(|&g| g >= PHOTO_GRADIENT), "{got:?}");
}

#[test]
fn small_text_on_a_flat_background_is_not_picked() {
    assert!(small_picked(&small_case(|_, _| false), &[SMALL_BOX]).iter().all(|&g| g == 0));
}

#[test]
fn small_text_needs_photo_both_above_and_below() {
    // 白底網點表格：上面像照片、下面是平的 → 取兩條的較小值，不算
    let img = small_case(|_, y| y < 120);
    assert!(small_picked(&img, &[SMALL_BOX]).iter().all(|&g| g == 0));
}

#[test]
fn small_text_centred_on_a_plate_is_not_picked() {
    // 淡綠標籤中間的字：上下條跨出底牌抓到照片，但字的左右還是平的底牌
    let img = small_case(|_, y| !(100..120).contains(&y));
    assert!(small_picked(&img, &[SMALL_BOX]).iter().all(|&g| g == 0));
}

#[test]
fn a_band_over_another_line_is_left_out() {
    // 上一行字壓在上面那條上（這裡是平的）：沒有那個字框時不算照片，有就只看下面那條
    let img = small_case(|_, y| y >= 100);
    assert!(small_picked(&img, &[SMALL_BOX]).iter().all(|&g| g == 0));
    let line_above = Rect { x0: 100, y0: 80, x1: 200, y1: 96 };
    let got = small_picked(&img, &[SMALL_BOX, line_above]);
    assert!(got.iter().all(|&g| g >= PHOTO_GRADIENT), "{got:?}");
}

/// 紙面（亮度 200 上下 1）；`rule` 為真的列畫黑線
fn paper(rule: impl Fn(u32) -> bool) -> RgbaImage {
    RgbaImage::from_fn(120, 40, |x, y| {
        let v = if rule(y) { 30 } else { 200 + ((x * 37 + y * 91) % 3) as u8 };
        Rgba([v, v, v, 255])
    })
}

#[test]
fn a_table_rule_in_a_band_is_found() {
    // B084DRZ4JQ 圖 9：小字上方的取樣條壓著表格黑線，梯度剛好 4 被當成照片，
    // 整張圖因此放寬門檻，標題連同下面的黑線被 AI 補掉
    let band = Rect { x0: 0, y0: 10, x1: 120, y1: 25 };
    assert!(has_rule(&paper(|y| (15..19).contains(&y)), &band));
}

#[test]
fn plain_paper_or_a_photo_has_no_rule() {
    let band = Rect { x0: 0, y0: 10, x1: 120, y1: 25 };
    assert!(!has_rule(&paper(|_| false), &band), "平的紙沒有線");
    assert!(!has_rule(&half_noisy(0), &Rect { x0: 0, y0: 210, x1: 300, y1: 225 }), "照片雜訊沒有一整列平的");
}
