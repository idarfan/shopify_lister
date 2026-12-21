use super::*;
use image::{ImageBuffer, Rgb, Rgba};

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("square_pad_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn layout_centres_the_short_side_and_skips_squares() {
    assert_eq!(square_layout(288, 500), Some(SquareLayout { side: 500, x: 106, y: 0 }));
    assert_eq!(square_layout(2560, 1671), Some(SquareLayout { side: 2560, x: 0, y: 444 }));
    assert_eq!(square_layout(800, 800), None, "已經是正方形就不補");
}

#[test]
fn portrait_jpeg_is_padded_white_without_upscaling() {
    let dir = temp_dir("jpeg");
    let src = dir.join("in.jpg");
    ImageBuffer::from_pixel(288, 500, Rgb([200u8, 0, 0])).save(&src).unwrap();
    let dest = dir.join("out.jpg");
    assert!(pad_to_square(&src, &dest).unwrap(), "直立圖要補");
    let out = image::open(&dest).unwrap().to_rgb8();
    assert_eq!(out.dimensions(), (500, 500), "邊長＝長邊，不放大");
    let edge = out.get_pixel(5, 250);
    assert!(edge.0.iter().all(|c| *c > 245), "左右補白：{:?}", edge);
    let centre = out.get_pixel(250, 250);
    assert!(centre.0[0] > 150 && centre.0[1] < 60, "原圖置中不變色：{:?}", centre);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn landscape_png_keeps_png_and_pads_top_and_bottom() {
    let dir = temp_dir("png");
    let src = dir.join("in.png");
    ImageBuffer::from_pixel(400, 100, Rgba([0u8, 0, 255, 255])).save(&src).unwrap();
    let dest = dir.join("out.png");
    assert!(pad_to_square(&src, &dest).unwrap());
    let out = image::open(&dest).unwrap().to_rgba8();
    assert_eq!(out.dimensions(), (400, 400));
    assert_eq!(*out.get_pixel(200, 10), Rgba([255, 255, 255, 255]), "上方補白");
    assert_eq!(*out.get_pixel(200, 200), Rgba([0, 0, 255, 255]), "中間是原圖");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn transparent_png_pixels_sit_on_white() {
    let dir = temp_dir("alpha");
    let src = dir.join("in.png");
    ImageBuffer::from_pixel(100, 200, Rgba([0u8, 0, 0, 0])).save(&src).unwrap();
    let dest = dir.join("out.png");
    pad_to_square(&src, &dest).unwrap();
    let out = image::open(&dest).unwrap().to_rgba8();
    assert_eq!(*out.get_pixel(100, 100), Rgba([255, 255, 255, 255]), "透明的地方疊在白底上");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn square_image_is_copied_byte_for_byte() {
    let dir = temp_dir("square");
    let src = dir.join("in.jpg");
    ImageBuffer::from_pixel(300, 300, Rgb([10u8, 20, 30])).save(&src).unwrap();
    let dest = dir.join("out.jpg");
    assert!(!pad_to_square(&src, &dest).unwrap(), "正方形不補");
    assert_eq!(std::fs::read(&src).unwrap(), std::fs::read(&dest).unwrap(), "原檔照搬、不重新壓縮");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unreadable_image_is_an_error_and_source_is_untouched() {
    let dir = temp_dir("bad");
    let src = dir.join("in.jpg");
    std::fs::write(&src, b"not an image").unwrap();
    assert!(pad_to_square(&src, &dir.join("out.jpg")).is_err());
    assert_eq!(std::fs::read(&src).unwrap(), b"not an image");
    let _ = std::fs::remove_dir_all(&dir);
}
