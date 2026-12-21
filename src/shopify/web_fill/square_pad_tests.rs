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

// ── P39 r1 質詢 1：EXIF 方向（手機直拍照常是「橫存＋Orientation 標記」）──

/// 只含 Orientation 一個欄位的最小 EXIF（TIFF big-endian），給 JPEG 編碼器寫進 APP1
fn exif_orientation(value: u16) -> Vec<u8> {
    let mut v = b"MM\x00\x2a\x00\x00\x00\x08".to_vec(); // TIFF 表頭，IFD0 在 offset 8
    v.extend_from_slice(&1u16.to_be_bytes()); // 1 個欄位
    v.extend_from_slice(&0x0112u16.to_be_bytes()); // Orientation
    v.extend_from_slice(&3u16.to_be_bytes()); // SHORT
    v.extend_from_slice(&1u32.to_be_bytes()); // 1 個值
    v.extend_from_slice(&value.to_be_bytes());
    v.extend_from_slice(&[0, 0]); // 值補滿 4 bytes
    v.extend_from_slice(&0u32.to_be_bytes()); // 沒有下一個 IFD
    v
}

/// 存成 400×100 橫圖（左半紅、右半藍），EXIF 寫 Orientation
fn save_jpeg_with_orientation(path: &std::path::Path, orientation: u16) {
    use image::ImageEncoder;
    let img = ImageBuffer::from_fn(400, 100, |x, _| if x < 200 { Rgb([220u8, 0, 0]) } else { Rgb([0u8, 0, 220]) });
    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut enc = JpegEncoder::new_with_quality(file, 95);
    enc.set_exif_metadata(exif_orientation(orientation)).unwrap();
    enc.write_image(img.as_raw(), 400, 100, image::ExtendedColorType::Rgb8).unwrap();
}

#[test]
fn exif_rotated_photo_is_turned_upright_before_padding() {
    let dir = temp_dir("exif6");
    let src = dir.join("in.jpg");
    save_jpeg_with_orientation(&src, 6); // 6＝順時針轉 90° 才是正的：看起來是 100×400 直圖，左半（紅）在上
    let dest = dir.join("out.jpg");
    assert!(pad_to_square(&src, &dest).unwrap());
    let out = image::open(&dest).unwrap().to_rgb8();
    assert_eq!(out.dimensions(), (400, 400));
    let side = out.get_pixel(20, 200);
    assert!(side.0.iter().all(|c| *c > 245), "直圖要左右補白：{:?}", side);
    let top = out.get_pixel(200, 50);
    assert!(top.0[0] > 150 && top.0[2] < 80, "轉正後紅色在上：{:?}", top);
    let bottom = out.get_pixel(200, 350);
    assert!(bottom.0[2] > 150 && bottom.0[0] < 80, "藍色在下：{:?}", bottom);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn exif_normal_orientation_pads_as_stored() {
    let dir = temp_dir("exif1");
    let src = dir.join("in.jpg");
    save_jpeg_with_orientation(&src, 1);
    let dest = dir.join("out.jpg");
    assert!(pad_to_square(&src, &dest).unwrap());
    let out = image::open(&dest).unwrap().to_rgb8();
    assert!(out.get_pixel(200, 20).0.iter().all(|c| *c > 245), "橫圖上下補白");
    assert!(out.get_pixel(50, 200).0[0] > 150, "左邊紅");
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
