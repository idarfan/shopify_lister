use super::test_exif::{is_blue, is_red, jpeg_bytes, save_jpeg};
use super::*;

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("image_upright_{}_{}", name, crate::test_dirs::run_id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn open_turns_rotated_photo_upright() {
    let dir = temp_dir("open6");
    let path = dir.join("a.jpg");
    save_jpeg(&path, 400, 100, 6);
    let img = open(&path).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (100, 400), "橫存＋Orientation 6 → 直圖");
    assert!(is_red(&img.get_pixel(50, 50).0), "紅在上");
    assert!(is_blue(&img.get_pixel(50, 350).0), "藍在下");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_keeps_normal_orientation() {
    let dir = temp_dir("open1");
    let path = dir.join("a.jpg");
    save_jpeg(&path, 400, 100, 1);
    let img = open(&path).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (400, 100));
    assert!(is_red(&img.get_pixel(50, 50).0), "紅在左");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn decode_turns_rotated_bytes_upright() {
    let img = decode(&jpeg_bytes(400, 100, 8)).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (100, 400), "8＝逆時針轉 90°：紅在下");
    assert!(is_blue(&img.get_pixel(50, 50).0));
    assert!(is_red(&img.get_pixel(50, 350).0));
}

#[test]
fn size_swaps_sides_only_for_quarter_turns() {
    assert_eq!(size(&jpeg_bytes(400, 100, 6)), Some((100, 400)));
    assert_eq!(size(&jpeg_bytes(400, 100, 8)), Some((100, 400)));
    assert_eq!(size(&jpeg_bytes(400, 100, 3)), Some((400, 100)), "180° 不對調");
    assert_eq!(size(&jpeg_bytes(400, 100, 1)), Some((400, 100)));
    assert_eq!(size(b"not an image"), None);
}

#[test]
fn needs_turning_only_with_a_transform() {
    assert!(needs_turning(&jpeg_bytes(40, 10, 6)));
    assert!(needs_turning(&jpeg_bytes(40, 10, 3)));
    assert!(!needs_turning(&jpeg_bytes(40, 10, 1)));
    let mut png = Vec::new();
    image::RgbImage::from_pixel(4, 2, image::Rgb([1, 2, 3])).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    assert!(!needs_turning(&png), "沒有 EXIF 當作正的");
    assert!(!needs_turning(b"junk"));
}

#[test]
fn unreadable_file_is_an_error() {
    let dir = temp_dir("bad");
    let path = dir.join("a.jpg");
    std::fs::write(&path, b"not an image").unwrap();
    assert!(open(&path).is_err());
    assert!(open(&dir.join("missing.jpg")).is_err());
    assert!(decode(b"junk").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// P43 e2e（實機資料，只讀）：P43_IMAGES 資料夾下每張圖，新讀法跟舊的 `image::open` 逐像素相同
/// （正式資料都沒有轉向標記）；再拿第一張 JPEG 加上 Orientation 6，確認轉正＝順時針轉 90°
#[test]
#[ignore = "實機資料：設定 P43_IMAGES"]
fn e2e_real_images_unchanged_and_rotated_copy_turned() {
    let root = std::path::PathBuf::from(std::env::var("P43_IMAGES").expect("P43_IMAGES"));
    let mut files = Vec::new();
    let mut stack = vec![root];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| ["jpg", "jpeg", "png", "webp"].contains(&x.to_ascii_lowercase().as_str())) {
                files.push(p);
            }
        }
    }
    files.sort();
    let (mut same, mut first_jpeg) = (0, None);
    for p in &files {
        let bytes = std::fs::read(p).unwrap();
        let old = image::open(p).unwrap().to_rgba8();
        let new = open(p).unwrap().to_rgba8();
        assert_eq!(old.dimensions(), new.dimensions(), "{}", p.display());
        assert!(old.as_raw() == new.as_raw(), "像素不同：{}", p.display());
        assert_eq!(size(&bytes), Some(old.dimensions()), "{}", p.display());
        assert!(!needs_turning(&bytes), "{}", p.display());
        same += 1;
        if first_jpeg.is_none() && image::guess_format(&bytes).ok() == Some(image::ImageFormat::Jpeg) {
            first_jpeg = Some((p.clone(), old));
        }
    }
    println!("P43 e2e：{} 張圖，新舊讀法逐像素相同 {} 張", files.len(), same);
    let (p, stored) = first_jpeg.expect("至少要有一張 JPEG");
    let rgb = image::DynamicImage::ImageRgba8(stored.clone()).to_rgb8();
    let mut buf = Vec::new();
    {
        use image::ImageEncoder;
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 95);
        enc.set_exif_metadata(super::test_exif::exif_orientation(6)).unwrap();
        enc.write_image(rgb.as_raw(), rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8).unwrap();
    }
    let plain = image::load_from_memory(&buf).unwrap().to_rgba8();
    let turned = decode(&buf).unwrap().to_rgba8();
    let expect = image::imageops::rotate90(&plain);
    assert_eq!(turned.dimensions(), (stored.height(), stored.width()));
    assert!(turned.as_raw() == expect.as_raw(), "轉正＝順時針 90°");
    assert_eq!(size(&buf), Some((stored.height(), stored.width())));
    println!("P43 e2e：{}（{}×{}）加 Orientation 6 → 轉正 {}×{}，等於順時針轉 90°", p.display(), stored.width(), stored.height(), turned.width(), turned.height());
}
