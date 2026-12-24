//! 上傳翻譯圖：格式／大小檢查、原圖不動、填 Shopify 用取代圖。

use super::*;
use std::io::Cursor;

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("p6_replace_{}_{}", name, crate::test_dirs::run_id()));
        std::fs::create_dir_all(p.join("image_store/B0TEST")).unwrap();
        Self(p)
    }
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn encoded(format: ImageFormat) -> Vec<u8> {
    let img = image::DynamicImage::new_rgb8(8, 8);
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn sha(path: &Path) -> Vec<u8> {
    Sha256::digest(std::fs::read(path).unwrap()).to_vec()
}

#[test]
fn accepts_png_and_leaves_original_untouched() {
    let d = Dir::new("ok");
    let original = d.file("image_store/B0TEST/01_a.jpg", &encoded(ImageFormat::Jpeg));
    let (before_sha, before_mtime) = (sha(&original), std::fs::metadata(&original).unwrap().modified().unwrap());
    let upload = d.file("翻譯好的.PNG", &encoded(ImageFormat::Png));
    let dest = accept_upload(&upload, original.to_str().unwrap(), 1).unwrap();
    assert!(dest.contains("replaced") && dest.ends_with(".png"), "{}", dest);
    assert_eq!(std::fs::read(&dest).unwrap(), std::fs::read(&upload).unwrap());
    assert_eq!(sha(&original), before_sha, "原圖內容不變");
    assert_eq!(std::fs::metadata(&original).unwrap().modified().unwrap(), before_mtime, "原圖 mtime 不變");
    remove_copy(&dest);
    assert!(!Path::new(&dest).exists());
    remove_copy(original.to_str().unwrap());
    assert!(original.exists(), "原圖不在 replaced/ 底下，永遠不刪");
}

#[test]
fn rejects_wrong_type_size_and_broken_files() {
    let d = Dir::new("bad");
    let orig = d.0.join("image_store/B0TEST/01_a.jpg");
    let orig = orig.to_str().unwrap();
    let gif = d.file("a.gif", b"GIF89a");
    assert!(accept_upload(&gif, orig, 1).unwrap_err().contains("只接受"));
    let fake = d.file("a.jpg", b"not an image at all");
    assert!(accept_upload(&fake, orig, 1).unwrap_err().contains("格式"));
    let bmp_named_png = d.file("b.png", b"BM\x3a\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0");
    assert!(accept_upload(&bmp_named_png, orig, 1).unwrap_err().contains("只接受"), "以內容判斷格式");
    let mut truncated = encoded(ImageFormat::Png);
    truncated.truncate(40);
    let broken = d.file("c.png", &truncated);
    assert!(accept_upload(&broken, orig, 1).is_err());
    let big = d.file("big.webp", &vec![0u8; MAX_UPLOAD_BYTES as usize + 1]);
    assert!(accept_upload(&big, orig, 1).unwrap_err().contains("20MB"));
    assert!(accept_upload(&d.0.join("none.png"), orig, 1).unwrap_err().contains("讀不到"));
    assert!(!d.0.join("image_store/B0TEST/replaced").exists(), "被拒絕時不留下檔案");
}

#[test]
fn shopify_upload_uses_replacement_in_same_position() {
    let d = Dir::new("apply");
    let rep = d.file("rep.png", &encoded(ImageFormat::Png));
    let img = |i: usize, url: &str| CachedImage { index: i, url: url.into(), result: Ok(PathBuf::from(format!("image_cache/{}.jpg", i))) };
    let map = HashMap::from([
        ("u2".to_owned(), rep.to_string_lossy().into_owned()),
        ("u3".to_owned(), "missing/replaced/x.png".to_owned()),
    ]);
    let out = apply_replacements(vec![img(1, "u1"), img(2, "u2"), img(3, "u3")], &map);
    assert_eq!(out.iter().map(|c| c.index).collect::<Vec<_>>(), [1, 2, 3], "順序不變");
    assert_eq!(out[0].result.as_ref().unwrap(), &PathBuf::from("image_cache/1.jpg"));
    assert_eq!(out[1].result.as_ref().unwrap(), &rep);
    assert!(out[2].result.as_ref().unwrap_err().contains("不見了"));
}
