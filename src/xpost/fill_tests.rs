use super::fill::*;
use super::images::prepare;
use std::path::PathBuf;

#[test]
fn login_urls_are_detected() {
    assert!(is_login_url("https://x.com/login"));
    assert!(is_login_url("https://x.com/i/flow/login?redirect_after_login=%2Fcompose%2Fpost"));
    assert!(!is_login_url("https://x.com/compose/post"));
    assert!(!is_login_url("https://x.com/home"));
}

#[test]
fn read_back_comparison_ignores_crlf_and_trailing_newline() {
    assert!(same_text("一\n二", "一\r\n二\n"));
    assert!(!same_text("一\n二", "一\n三"));
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("xpost_img_{}_{}", name, crate::test_dirs::run_id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn noise_png(path: &std::path::Path, w: u32, h: u32) {
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x * 7 % 256) as u8, (y * 13 % 256) as u8, ((x ^ y) % 256) as u8]));
    img.save(path).unwrap();
}

#[test]
fn small_images_are_used_as_is() {
    let d = temp("small");
    let p = d.join("a.png");
    noise_png(&p, 40, 40);
    let (out, _guard) = prepare(std::slice::from_ref(&p), 10_000_000, &d).unwrap();
    assert_eq!(out, [p]);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn large_images_are_compressed_to_temp_and_cleaned_up() {
    let d = temp("large");
    let p = d.join("big.png");
    noise_png(&p, 600, 600);
    let before = std::fs::read(&p).unwrap();
    let limit = (before.len() / 4) as u64;
    let tmp_dir;
    {
        let (out, guard) = prepare(std::slice::from_ref(&p), limit, &d).unwrap();
        tmp_dir = guard.path().to_path_buf();
        assert_ne!(out[0], p, "超過上限的改用暫存檔");
        assert!(out[0].starts_with(&tmp_dir));
        assert!(std::fs::metadata(&out[0]).unwrap().len() <= limit);
    }
    assert!(!tmp_dir.exists(), "用完就刪");
    assert_eq!(std::fs::read(&p).unwrap(), before, "原圖不動");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn attachments_must_equal_selection() {
    assert_eq!(attach_check(9, 9), AttachCheck::Done);
    assert_eq!(attach_check(3, 9), AttachCheck::Wait);
    assert_eq!(attach_check(10, 9), AttachCheck::TooMany);
}
