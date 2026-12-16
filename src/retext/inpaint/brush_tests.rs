use super::brush::*;
use super::*;

fn seg(x: i32, t: i32, b: i32, seen: bool) -> Seg {
    (x, t, b, seen)
}

#[test]
fn link_keeps_one_brush_when_top_edge_jumps() {
    // 上緣多一截（鋸齒），下緣平順：還是同一條
    let mut chains = Vec::new();
    link(&mut chains, seg(0, 10, 20, true));
    link(&mut chains, seg(1, 4, 20, true));
    link(&mut chains, seg(2, 10, 21, true));
    assert_eq!(chains.len(), 1);
    assert_eq!(chains[0].len(), 3);
}

#[test]
fn link_crosses_gap_under_glyph_but_not_far_lines() {
    let mut chains = Vec::new();
    link(&mut chains, seg(0, 10, 20, true));
    // 隔 30 欄（被白字整段壓住）、弧線往上 4 列：接得上
    link(&mut chains, seg(31, 6, 16, true));
    // 同欄另一條差 30 列的線：另開一條
    link(&mut chains, seg(32, 40, 50, true));
    assert_eq!(chains.len(), 2);
    assert_eq!(chains[0].len(), 2);
}

#[test]
fn steady_clamps_single_spike() {
    let c: Vec<Seg> = (0..20).map(|x| seg(x, if x == 10 { 2 } else { 10 }, 20, true)).collect();
    let e = steady(&c);
    assert_eq!(e[10], (10, 20));
    assert!(e.iter().all(|&(t, b)| t == 10 && b == 20));
}

#[test]
fn is_brush_needs_length_and_visible_part() {
    let long_seen: Vec<Seg> = (0..30).map(|x| seg(x, 10, 20, x % 2 == 0)).collect();
    let long_hidden: Vec<Seg> = (0..30).map(|x| seg(x, 10, 20, x < 3)).collect();
    let short: Vec<Seg> = (0..10).map(|x| seg(x, 10, 20, true)).collect();
    assert!(is_brush(&long_seen));
    // 整條都在擦字範圍內：被擦的字的光暈
    assert!(!is_brush(&long_hidden));
    assert!(!is_brush(&short));
}

#[test]
fn column_runs_splits_on_gaps() {
    let on = |_: i32, y: i32| (3..6).contains(&y) || (8..9).contains(&y);
    assert_eq!(column_runs(0, 0, 12, &on), vec![(3, 5), (8, 8)]);
}

/// 底色 180、筆刷 225（第 20～29 列）；中間 40～59 欄被白字（255）壓住，擦字範圍蓋到整條筆刷上下。
/// 先前接的線在上緣多一截（第 15 列起）：重畫後上緣回到第 20 列、白字處補成筆刷色、多的一截撤回
#[test]
fn redraw_rebuilds_brush_from_original() {
    let (w, h) = (100u32, 50u32);
    let img = RgbaImage::from_fn(w, h, |x, y| {
        let v = if (40..60).contains(&x) && (5..35).contains(&y) {
            255
        } else if (20..30).contains(&y) {
            225
        } else {
            180
        };
        Rgba([v, v, v, 255])
    });
    let mut mask = GrayImage::new(w, h);
    for y in 5..35 {
        for x in 0..w {
            // 左右兩端保護的筆刷（看得到），中間全擦
            let v = if (20..30).contains(&y) && !(15..85).contains(&x) { PROTECTED } else if (15..85).contains(&x) { 255 } else { 0 };
            mask.put_pixel(x, y, image::Luma([v]));
        }
    }
    let base = RgbaImage::from_pixel(w, h, Rgba([180, 180, 180, 255]));
    let mut out = base.clone();
    let mut bridged = GrayImage::new(w, h);
    for x in 30..40 {
        for y in 15..30 {
            out.put_pixel(x, y, Rgba([225, 225, 225, 255]));
            bridged.put_pixel(x, y, image::Luma([255]));
        }
    }
    let limit = ThickLimit::new(&[Rect { x0: 10, y0: 0, x1: 90, y1: 30 }], &[Rect { x0: 0, y0: 0, x1: 100, y1: 45 }]);
    redraw(&img, &mask, &base, &mut out, &mut bridged, &limit);
    let l = |x: u32, y: u32| out.get_pixel(x, y).0[0];
    // 多的一截撤回
    assert_eq!(l(35, 16), 180);
    assert_eq!(bridged.get_pixel(35, 16).0[0], 0);
    // 筆刷本身照原圖
    assert_eq!(l(35, 25), 225);
    // 白字壓住的地方補成筆刷色，不是白
    assert_eq!(l(50, 25), 225);
    assert_eq!(bridged.get_pixel(50, 25).0[0], 255);
    // 筆刷上方的白字範圍不畫
    assert_eq!(l(50, 10), 180);
}

#[test]
fn thick_limit_follows_the_nearby_title_only_on_the_soft_band() {
    // B084DRZ4JQ 圖 5：標題框高 114、小字 56。全圖中位數算出 9，標題下 10px 粗的筆刷會被當成太粗；
    // 柔和色帶上改依旁邊的標題框算（19），其他地方照舊用中位數
    let title = Rect { x0: 100, y0: 100, x1: 600, y1: 214 };
    let small: Vec<Rect> = (0..3).map(|i| Rect { x0: 100, y0: 400 + i * 80, x1: 300, y1: 456 + i * 80 }).collect();
    let boxes: Vec<Rect> = std::iter::once(title).chain(small).collect();
    let soft = [Rect { x0: 80, y0: 90, x1: 620, y1: 240 }];
    let limit = ThickLimit::new(&boxes, &soft);
    assert_eq!(limit.local(300, 220), 19);
    assert_eq!(limit.local(700, 220), 9, "柔和色帶外用中位數");
    assert_eq!(ThickLimit::new(&boxes, &[]).local(300, 220), 9);
}

/// 金色帶的實際顏色（B084DRZ4JQ 圖 5）：底色約 (214,186,127)、筆刷約 (241,223,185)
fn gold() -> Tone {
    Tone { floor: 198.0, top: 233.0, ground: [214.0, 186.0, 127.0], core: [241.0, 223.0, 185.0] }
}

#[test]
fn grey_glyph_edge_with_brush_brightness_is_not_brush() {
    let t = gold();
    // 筆刷本身（暗一點、亮一點）
    assert!(t.is_brush(&Rgba([232, 210, 163, 255])));
    assert!(t.is_brush(&Rgba([244, 223, 180, 255])));
    // 原字字邊的灰白：亮度跟筆刷差不多，但不是金色（拿來內插那段筆刷會偏灰）
    assert!(!t.is_brush(&Rgba([216, 208, 187, 255])));
    assert!(!t.is_brush(&Rgba([232, 220, 204, 255])));
}

#[test]
fn clear_ground_excludes_shadow_glyph_edges_and_brush() {
    let t = gold();
    assert!(t.is_clear_ground(&Rgba([215, 186, 126, 255])), "底色");
    assert!(t.is_clear_ground(&Rgba([222, 196, 140, 255])), "筆刷外的柔和光暈");
    assert!(!t.is_clear_ground(&Rgba([232, 210, 163, 255])), "筆刷");
    assert!(!t.is_clear_ground(&Rgba([190, 165, 110, 255])), "字影");
    assert!(!t.is_clear_ground(&Rgba([205, 200, 190, 255])), "字邊的灰白");
    assert!(!t.is_clear_ground(&Rgba([254, 255, 255, 255])), "白字");
}

#[test]
fn thin_but_visible_tail_keeps_its_own_edges() {
    // 筆刷 20～29 列，x ≥ 30 起尾端變細成 24～29（看得到，沒被字蓋住）：照自己的上下緣，不被當成只認到一截
    let c: Vec<Seg> = (0..40).map(|x| if x < 30 { seg(x, 20, 29, true) } else { seg(x, 24, 29, true) }).collect();
    let on = |x: i32, y: i32| if x < 30 { (20..=29).contains(&y) } else { (24..=29).contains(&y) };
    let clear = |x: i32, y: i32| !on(x, y);
    let e = fitted_edges(&c, &clear);
    assert!(e.iter().filter(|p| p.0 >= 35).all(|&(_, (t, b))| t == 24 && b == 29), "{e:?}");
    assert!(e.iter().filter(|p| p.0 < 25).all(|&(_, (t, b))| t == 20 && b == 29));
}

#[test]
fn edge_next_to_a_white_glyph_is_not_trusted() {
    // 筆刷 20～29 列；x 10～19 白字壓住上半（13～22 列白），只看得到 23～29。
    // 這幾欄的上緣被蓋住不算，用旁邊看得到的上緣 20；下緣照常
    let c: Vec<Seg> = (0..30).map(|x| if (10..20).contains(&x) { seg(x, 23, 29, true) } else { seg(x, 20, 29, true) }).collect();
    let on = |x: i32, y: i32| if (10..20).contains(&x) { (23..=29).contains(&y) } else { (20..=29).contains(&y) };
    let white = |x: i32, y: i32| (10..20).contains(&x) && (13..=22).contains(&y);
    let clear = |x: i32, y: i32| !on(x, y) && !white(x, y);
    let e = fitted_edges(&c, &clear);
    assert!(e.iter().all(|&(_, (t, b))| t == 20 && b == 29), "{e:?}");
}

#[test]
fn a_shorter_brush_next_to_a_painted_one_is_skipped() {
    let mut taken = Taken::default();
    assert!(taken.claim(5, (20, 29)));
    // 偏高 4 列、疊在主筆刷上：不畫
    assert!(!taken.claim(5, (16, 25)));
    // 緊貼上方 3 列內：不畫
    assert!(!taken.claim(5, (10, 17)));
    // 另一條離很遠的線（圖 6 左下的勾）：照畫
    assert!(taken.claim(5, (40, 46)));
    assert!(taken.claim(6, (16, 25)), "別欄不受影響");
}

#[test]
fn long_hidden_edge_is_interpolated_from_both_sides() {
    // x 10～39 上緣全被白字蓋住（30 欄，超過前後 8 欄），只認到下半截 26～29；
    // 上緣由兩側看得到的 20（左）、22（右）依距離內插，不退回只剩下半截
    let c: Vec<Seg> = (0..50).map(|x| if (10..40).contains(&x) { seg(x, 26, 29, true) } else if x < 10 { seg(x, 20, 29, true) } else { seg(x, 22, 29, true) }).collect();
    let top = |x: i32| if x < 10 { 20 } else if x < 40 { 26 } else { 22 };
    let clear = |x: i32, y: i32| y < top(x) && !(10..40).contains(&x) || y > 29;
    let e = fitted_edges(&c, &clear);
    let t25 = e.iter().find(|p| p.0 == 25).unwrap().1 .0;
    assert!((20..=22).contains(&t25), "{t25}");
}

#[test]
fn edges_ignore_far_segments_across_a_gap() {
    // 鏈從 x=0 的雜點（30～32 列）開始，跳到 x=60 起的真筆刷（20～29 列）；真筆刷頭幾欄的上緣不被雜點拉低
    let mut c: Vec<Seg> = (0..4).map(|x| seg(x, 30, 32, true)).collect();
    c.extend((60..80).map(|x| seg(x, 20, 29, true)));
    let clear = |x: i32, y: i32| if x < 4 { !(30..=32).contains(&y) } else { !(20..=29).contains(&y) };
    let e = fitted_edges(&c, &clear);
    assert!(e.iter().filter(|p| p.0 >= 60).all(|&(_, (t, b))| t == 20 && b == 29), "{e:?}");
}

#[test]
fn a_short_stroke_merging_into_a_brush_joins_it() {
    // 圖 6「侍」下方的勾：11 欄、197～212 列，下一欄併進一條 180～211 的粗帶（算給上面那條筆刷）
    let brush: Vec<Seg> = (760..900).map(|x| if x < 798 { seg(x, 180, 195, true) } else { seg(x, 180, 211, true) }).collect();
    let hook: Vec<Seg> = (786..797).map(|x| seg(x, 197, 212, true)).collect();
    assert!(joins(&hook, &brush));
    // 隔了好幾欄才有筆刷、或上下緣都對不上的小段：不算
    let far: Vec<Seg> = (770..781).map(|x| seg(x, 197, 212, true)).collect();
    let short_brush: Vec<Seg> = (790..900).map(|x| seg(x, 180, 211, true)).collect();
    assert!(!joins(&far, &short_brush));
    let off: Vec<Seg> = (786..797).map(|x| seg(x, 150, 160, true)).collect();
    assert!(!joins(&off, &brush));
}

/// 筆刷 20～29 列由暗到亮（205～223），x 40～59 被白字壓住、擦字範圍蓋到整條筆刷；x=30 第 24 列有一個原字字邊的亮點
fn gradient_case() -> (RgbaImage, GrayImage) {
    let (w, h) = (100u32, 50u32);
    let img = RgbaImage::from_fn(w, h, |x, y| {
        let v = if (40..60).contains(&x) && (5..35).contains(&y) {
            255
        } else if x == 30 && y == 24 {
            223
        } else if (20..30).contains(&y) {
            205 + 2 * (y as u8 - 20)
        } else {
            180
        };
        Rgba([v, v, v, 255])
    });
    let mask = GrayImage::from_fn(w, h, |x, y| {
        let v = if !(5..35).contains(&y) {
            0
        } else if (15..85).contains(&x) {
            255
        } else if (20..30).contains(&y) {
            PROTECTED
        } else {
            0
        };
        image::Luma([v])
    });
    (img, mask)
}

#[test]
fn hidden_part_keeps_the_brush_gradient_and_drops_bright_glyph_edges() {
    let (img, mask) = gradient_case();
    let base = RgbaImage::from_pixel(100, 50, Rgba([180, 180, 180, 255]));
    let mut out = base.clone();
    let mut bridged = GrayImage::new(100, 50);
    let limit = ThickLimit::new(&[Rect { x0: 10, y0: 0, x1: 90, y1: 30 }], &[Rect { x0: 0, y0: 0, x1: 100, y1: 45 }]);
    redraw(&img, &mask, &base, &mut out, &mut bridged, &limit);
    let l = |x: u32, y: u32| out.get_pixel(x, y).0[0];
    // 白字壓住的地方照上下明暗補，不是一欄一個顏色（一條條直紋、亮度台階）
    assert_eq!((l(50, 21), l(50, 28)), (207, 221));
    assert_eq!(l(45, 25), l(55, 25), "左右兩側一樣亮：中間不出台階");
    // 字邊亮點換成同一列的筆刷色
    assert_eq!(l(30, 24), 213);
}
