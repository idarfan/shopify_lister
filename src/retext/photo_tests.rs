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
