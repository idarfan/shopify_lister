use super::*;

fn r(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    Rect { x0, y0, x1, y1 }
}

#[test]
fn one_window_covers_a_short_title() {
    // 圖 7「カプサイシン」的尾巴：寬 300、高 174，一塊 512 就蓋得住
    let wins = windows(&r(1200, 40, 1500, 214), 1600, 1600);
    assert_eq!(wins.len(), 1);
    let w = wins[0];
    assert!(w.x0 as i32 <= 1200 && (w.x0 + w.side) as i32 >= 1500, "{w:?}");
    assert!(w.side as f32 >= 174.0 * CONTEXT_PER_LINE, "上下看得到兩倍多的背景");
}

#[test]
fn long_title_is_covered_by_overlapping_windows() {
    // 圖 8「熊撃退スプレー」：寬約 1100、高 137
    let title = r(10, 60, 1110, 197);
    let wins = windows(&title, 1600, 1000);
    assert!(wins.len() >= 2);
    assert!(wins.windows(2).all(|p| p[1].x0 > p[0].x0 && p[1].x0 < p[0].x0 + p[0].side), "由左到右、互相重疊");
    let last = wins.last().unwrap();
    assert!((last.x0 + last.side) as i32 >= title.x1, "最後一塊蓋到右緣");
    assert!(wins.iter().all(|w| w.y0 + w.side <= 1000 && w.x0 + w.side <= 1600), "不超出圖");
}

#[test]
fn window_never_exceeds_a_small_image() {
    let wins = windows(&r(10, 10, 200, 150), 300, 260);
    assert!(wins.iter().all(|w| w.side <= 260 && w.y0 + w.side <= 260 && w.x0 + w.side <= 300), "{wins:?}");
}

#[test]
fn paste_only_touches_masked_pixels_inside_the_region() {
    let mut out = RgbaImage::from_pixel(20, 20, image::Rgba([0, 0, 0, 255]));
    let mut todo = GrayImage::new(20, 20);
    todo.put_pixel(5, 5, image::Luma([255]));
    todo.put_pixel(15, 15, image::Luma([255]));
    let filled = RgbaImage::from_pixel(20, 20, image::Rgba([9, 9, 9, 255]));
    let win = Window { x0: 0, y0: 0, side: 20 };
    paste(&mut out, &mut todo, &filled, &win, &r(0, 0, 10, 10), 20);
    assert_eq!(out.get_pixel(5, 5).0, [9, 9, 9, 255]);
    assert_eq!(out.get_pixel(15, 15).0, [0, 0, 0, 255], "修補區外不動");
    assert_eq!(out.get_pixel(6, 6).0, [0, 0, 0, 255], "遮罩外不動");
    assert_eq!(todo.get_pixel(5, 5).0[0], 0, "貼過的不再待補");
}

/// 真的跑模型（需要先執行 tools/fetch_lama.sh；沒有模型檔就略過）
#[test]
fn model_fills_a_hole_in_a_flat_background_with_the_background_color() {
    if !std::path::Path::new(LAMA_DIR).join(MODEL).exists() {
        eprintln!("略過：沒有 {LAMA_DIR}/{MODEL}（先執行 tools/fetch_lama.sh）");
        return;
    }
    let img = RgbaImage::from_pixel(600, 600, image::Rgba([20, 90, 30, 255]));
    let mut holed = img.clone();
    let mut mask = GrayImage::new(600, 600);
    for y in 250..350 {
        for x in 250..350 {
            holed.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            mask.put_pixel(x, y, image::Luma([255]));
        }
    }
    let out = inpaint(&holed, &mask, &[r(240, 240, 360, 360)], 0).expect("修補模型要能載入與推論");
    let p = out.get_pixel(300, 300).0;
    assert!(p[0].abs_diff(20) < 25 && p[1].abs_diff(90) < 25 && p[2].abs_diff(30) < 25, "補成背景的綠色：{p:?}");
    assert_eq!(out.get_pixel(10, 10), img.get_pixel(10, 10), "遮罩外不動");
}

#[test]
fn dim_photos_widen_the_hole_fed_to_the_model() {
    // P24：暗照片餵給模型的遮罩放寬 `DIM_GROW` 格，亮照片（grow 0）不放寬
    let mut mask = GrayImage::new(20, 20);
    mask.put_pixel(10, 10, image::Luma([255]));
    assert!(near_hole(&mask, 10, 10, 0));
    assert!(!near_hole(&mask, 12, 10, 0), "不放寬：只有洞本身");
    assert!(near_hole(&mask, 12, 12, DIM_GROW), "放寬 2 格：斜角 2 格內也算洞");
    assert!(!near_hole(&mask, 13, 10, DIM_GROW), "3 格外不算");
    assert!(!near_hole(&mask, 0, 0, DIM_GROW), "邊角不越界");
}
