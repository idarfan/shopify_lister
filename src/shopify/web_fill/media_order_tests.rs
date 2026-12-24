use super::*;

fn tile(n: u32, x: f64, y: f64, size: f64) -> Tile {
    Tile { src: format!("https://cdn.shopify.com/s/files/1/x/files/p-{:02}_430x.png", n), x, y, w: size, h: size }
}

fn numbers(srcs: &[String]) -> Vec<u32> {
    srcs.iter()
        .map(|s| s.rsplit("p-").next().unwrap()[..2].parse().unwrap())
        .collect()
}

/// evidence/media-tag-U1/media-positions.txt：B0CJBGMM6F 30 張的實測位置（第 2 排最後是「+18」疊放格）
fn measured_30() -> Vec<Tile> {
    let xs = [312.0, 421.0, 530.0, 640.0, 749.0, 859.0, 968.0];
    let mut t: Vec<Tile> = (0..7).map(|i| tile(i + 1, xs[i as usize], -2408.0, 96.0)).collect();
    t.extend((0..5).map(|i| tile(i + 8, xs[i as usize], -2299.0, 96.0)));
    t.push(tile(14, 854.0, -2303.0, 105.0));
    t.push(tile(13, 862.0, -2296.0, 90.0));
    t
}

#[test]
fn stacked_tile_is_skipped_and_rows_keep_order() {
    // 以前依 y 排：14（y -2303）排到第 8 張，08～13 全部錯一格
    assert_eq!(numbers(&ordered_sources(&measured_30())), (1..=12).collect::<Vec<_>>());
}

#[test]
fn rows_tolerate_a_few_pixels_and_sort_by_x() {
    let t = vec![tile(3, 300.0, 1.0, 96.0), tile(1, 100.0, 0.0, 96.0), tile(4, 100.0, 110.0, 96.0), tile(2, 200.0, -3.0, 96.0)];
    assert_eq!(numbers(&ordered_sources(&t)), vec![1, 2, 3, 4], "同一排高低差幾 px 仍照左到右");
}

#[test]
fn neighbours_that_only_touch_are_not_stacked() {
    // 相鄰兩格只差邊界幾 px 重疊，不能被當成疊放
    let t = vec![tile(1, 0.0, 0.0, 96.0), tile(2, 94.0, 0.0, 96.0)];
    assert_eq!(numbers(&ordered_sources(&t)), vec![1, 2]);
}

#[test]
fn raw_media_json_converts_to_ordered_state() {
    let json = r#"{"tiles":[{"src":"https://cdn.shopify.com/s/files/1/x/files/p-02_430x.png","x":200,"y":0,"w":96,"h":96},
                            {"src":"https://cdn.shopify.com/s/files/1/x/files/p-01_430x.png","x":100,"y":2,"w":96,"h":96}],"previews":1}"#;
    let state: super::super::images::MediaState = serde_json::from_str(json).unwrap();
    assert_eq!(numbers(&state.uploaded), vec![1, 2]);
    assert_eq!(state.previews, 1);
}
