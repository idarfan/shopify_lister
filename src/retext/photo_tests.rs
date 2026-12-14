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
