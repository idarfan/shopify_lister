use super::*;

const BG: [u8; 3] = [0, 27, 20];
const TEXT: [u8; 3] = [233, 231, 230];

/// 深綠底、中間一條白字筆畫（x 60..140、y 60..70），筆畫外 `shadow` 像素內一圈漸淡陰影；
/// `noise` 是底色的格狀雜訊幅度
fn plate(shadow: i32, noise: i32) -> RgbaImage {
    RgbaImage::from_fn(200, 130, |x, y| {
        let (x, y) = (x as i32, y as i32);
        if (60..140).contains(&x) && (60..70).contains(&y) {
            return Rgba([TEXT[0], TEXT[1], TEXT[2], 255]);
        }
        let r = (60 - x).max(x - 139).max(60 - y).max(y - 69).max(0);
        let dark = if r <= shadow { 18 - 18 * r / (shadow + 1) } else { 0 };
        let n = if (x + y) % 2 == 0 { noise } else { -noise };
        let c = |v: u8| (v as i32 - dark + n).clamp(0, 255) as u8;
        Rgba([c(BG[0]), c(BG[1]), c(BG[2]), 255])
    })
}

fn strokes() -> Vec<(i32, i32, f32)> {
    (60..70).flat_map(|y| (60..140).map(move |x| (x, y, 300.0))).collect()
}

fn run(img: &RgbaImage) -> (i32, GrayImage) {
    let mut mask = GrayImage::new(200, 130);
    let area = Rect { x0: 0, y0: 0, x1: 200, y1: 130 };
    let shade = Shade { bg: BG, text: TEXT };
    let reach = mark_shadow(img, &area, &strokes(), shade, &mut mask);
    (reach, mask)
}

#[test]
fn soft_shadow_on_a_flat_plate_is_erased_with_the_text() {
    let (reach, mask) = run(&plate(10, 1));
    assert!(reach >= 8, "陰影 10 像素，量到 {reach}");
    // 筆畫下方 8 像素還在陰影裡，要擦
    assert_eq!(mask.get_pixel(100, 77).0[0], 255);
    // 遠處底色不動
    assert_eq!(mask.get_pixel(100, 100).0[0], 0);
}

#[test]
fn text_without_shadow_marks_nothing_extra() {
    let (reach, mask) = run(&plate(0, 1));
    assert_eq!(reach, 0);
    assert!(mask.pixels().all(|p| p.0[0] == 0));
}

#[test]
fn textured_background_is_left_to_the_other_rules() {
    // 照片底：雜訊比陰影還大，量不出陰影範圍，不另外擦
    let (reach, _) = run(&plate(10, 9));
    assert_eq!(reach, 0);
}

#[test]
fn neighbour_text_inside_the_shadow_reach_is_not_erased() {
    // 陰影範圍內另一行白字（抗鋸齒灰邊，比底色接近字色）不可擦
    let mut img = plate(10, 1);
    img.put_pixel(100, 76, Rgba([120, 125, 122, 255]));
    let (_, mask) = run(&img);
    assert_eq!(mask.get_pixel(100, 76).0[0], 0);
    assert_eq!(mask.get_pixel(101, 76).0[0], 255);
}

#[test]
fn light_background_shadow_is_measured_too() {
    // P27：淺色底（金色帶）白字的柔和陰影也要量（B084DRZ4JQ 圖 5、6 字影）；
    // 以前一律不處理（擦了筆刷線糊成白斑），現在改由 mask.rs 決定塗平底色、實心色塊不擦
    let img = RgbaImage::from_fn(200, 130, |x, y| {
        let (x, y) = (x as i32, y as i32);
        if (60..140).contains(&x) && (60..70).contains(&y) {
            Rgba([255, 255, 255, 255])
        } else {
            let r = (60 - x).max(x - 139).max(60 - y).max(y - 69).max(0);
            let v = if r <= 10 { 190 - 2 * (10 - r) } else { 190 } as u8;
            Rgba([v, v - 20, v - 60, 255])
        }
    });
    let mut mask = GrayImage::new(200, 130);
    let area = Rect { x0: 0, y0: 0, x1: 200, y1: 130 };
    let shade = Shade { bg: [190, 170, 130], text: [255, 255, 255] };
    assert!(mark_shadow(&img, &area, &strokes(), shade, &mut mask) > 0);
}

#[test]
fn dark_text_on_a_light_background_has_no_shadow_to_erase() {
    // 淺底黑字：比底色暗的是字不是陰影，照舊不處理
    let img = RgbaImage::from_pixel(200, 130, Rgba([230, 220, 200, 255]));
    let mut mask = GrayImage::new(200, 130);
    let area = Rect { x0: 0, y0: 0, x1: 200, y1: 130 };
    let shade = Shade { bg: [230, 220, 200], text: [30, 30, 30] };
    assert_eq!(mark_shadow(&img, &area, &strokes(), shade, &mut mask), 0);
}

#[test]
fn brush_lighter_than_a_light_background_is_not_shadow() {
    // P28：金色帶上比底色亮的是筆刷線，不是字影（B084DRZ4JQ 圖 5 左端筆刷尾巴被當字影擦掉）
    let img = RgbaImage::from_fn(200, 130, |x, y| {
        let (x, y) = (x as i32, y as i32);
        if (60..140).contains(&x) && (60..70).contains(&y) {
            Rgba([255, 255, 255, 255])
        } else if y == 74 && (80..120).contains(&x) {
            // 貼著字（離筆畫 5 像素，還在字邊亮暈的範圍）的淡筆刷：跟底色只差 43，沒這條規則會被擦
            Rgba([215, 195, 155, 255])
        } else {
            let r = (60 - x).max(x - 139).max(60 - y).max(y - 69).max(0);
            let v = if r <= 10 { 190 - 2 * (10 - r) } else { 190 } as u8;
            Rgba([v, v - 20, v - 60, 255])
        }
    });
    let mut mask = GrayImage::new(200, 130);
    let area = Rect { x0: 0, y0: 0, x1: 200, y1: 130 };
    let shade = Shade { bg: [190, 170, 130], text: [255, 255, 255] };
    assert!(mark_shadow(&img, &area, &strokes(), shade, &mut mask) >= 8);
    assert_eq!(mask.get_pixel(100, 74).0[0], 0, "筆刷不擦");
    assert_eq!(mask.get_pixel(100, 72).0[0], 255, "旁邊的字影照擦");
}
