use super::*;
use crate::retext::typeset::Placed;

fn font() -> FontRef<'static> {
    FontRef::try_from_slice(include_bytes!("../../assets/fonts/NotoSansTC-Bold.otf")).unwrap()
}

#[test]
fn outlined_text_has_ring_around_body() {
    let f = font();
    let layout = Layout { px: 40.0, glyphs: vec![Placed { ch: '口', x: 10.0, baseline: 50.0, size: None }], lines_used: 1 };
    let mut layer = RgbaImage::new(70, 70);
    draw(&mut layer, &f, &layout, [220, 60, 20], [255, 255, 255]);
    let px = |x: u32, y: u32| layer.get_pixel(x, y).0;
    // 字身中有紅、外框有白、離字遠的地方透明
    let red = layer.pixels().filter(|p| p.0[3] == 255 && p.0[0] > 200 && p.0[1] < 90).count();
    let white = layer.pixels().filter(|p| p.0[3] == 255 && p.0[1] > 240).count();
    assert!(red > 100, "紅 {red}");
    assert!(white > 100, "白 {white}");
    assert_eq!(px(0, 0)[3], 0);
    // 外框只往外擴約字級 0.12（≈5px）：字外 10px 以上沒有白
    let painted: Vec<(u32, u32)> = (0..70).flat_map(|y| (0..70).map(move |x| (x, y))).filter(|&(x, y)| px(x, y)[3] > 0).collect();
    let x0 = painted.iter().map(|p| p.0).min().unwrap();
    assert!(x0 >= 2, "外框太寬 x0={x0}");
}
