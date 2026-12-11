//! 網址欄檢查（規格裁示 22、23，2026-12-08）：
//! 貼上完整網址並按 Enter 才抓；逐字輸入時半截網址不會被當成別的商品去讀 Amazon。
//! v0.9.0 換 Tauri：純判斷與文案原樣搬出（egui 的底色／字色函式改由 CSS 處理）。

use crate::models::asin_from_url;
use crate::source_site::source_site;

const ASIN_LEN: usize = 10;
/// 放棄抓取後的狀態列文字（黃色提醒，不是錯誤；使用者裁示 27）
pub const ABANDONED_STATUS: &str = "⚠ 已放棄抓取，保留的分頁已關閉";

/// 抓取中的提示（P8g r1 質詢 1，使用者：「必須出現抓取中的提示」，裁示 32）
/// 開頭用「⏳」：原本字型沒有「🔒」，會顯示成看不清的小圖（P8h r1 質詢 2，使用者：「換」）
pub const SCRAPING_LOCK_NOTE: &str = "⏳ 抓取中：網址欄與商品欄位已鎖定，抓完、暫停或放棄後才能修改";

/// 按 Enter 時檢查網址：要是完整的 Amazon 商品頁網址（含 ASIN）或 amzn 短網址。
/// 樂天、BicCamera 目前只有標籤判別，抓取還沒做，明說不要讓使用者以為網址貼錯。
pub fn url_submit_check(url: &str) -> Result<(), String> {
    let u = url.trim();
    if u.is_empty() {
        return Err("請先貼上商品網址再按 Enter".to_owned());
    }
    if let Some(label) = source_site(u).filter(|l| *l != "amazon.co.jp") {
        return Err(format!("已判別為 {label}：這個站的商品抓取還沒做，目前先支援 amazon.co.jp"));
    }
    let http = u.starts_with("http://") || u.starts_with("https://");
    let short = http && (u.contains("amzn.to/") || u.contains("amzn.asia/"));
    // ASIN 是 10 碼英數字；半截網址（例如 9 碼）不算
    let full_asin = asin_from_url(u).is_some_and(|a| a.len() == ASIN_LEN && a.chars().all(|c| c.is_ascii_alphanumeric()));
    if short || (http && u.contains("amazon.co.jp") && full_asin) {
        Ok(())
    } else {
        Err("網址不完整：要貼上完整的 Amazon 商品頁網址（含 /dp/ 商品編號），再按 Enter".to_owned())
    }
}

/// 網址欄是不是看起來像 Amazon 商品網址（翻譯按鍵的啟用判斷用，與舊版相同）
pub fn looks_like_amazon_url(url: &str) -> bool {
    let u = url.trim();
    (u.starts_with("http://") || u.starts_with("https://")) && (u.contains("amazon.co.jp") || u.contains("amzn."))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 裁示 27：放棄與暫停顯示黃色提醒，不是「done」也不是錯誤
    #[test]
    fn abandon_and_pause_show_as_warning() {
        use super::super::status_bar::{classify, Level};
        assert!(classify(ABANDONED_STATUS) == Level::Warning);
        assert!(!ABANDONED_STATUS.contains("失敗"));
        assert!(classify("⚠ 抓取暫停：頁面已 90 秒沒有新進度（分頁保留中）") == Level::Warning);
    }

    /// 裁示 32：抓取中一定要有看得見的鎖定提示（外觀改由 CSS，文案不變）
    #[test]
    fn scraping_lock_note_is_visible() {
        assert!(SCRAPING_LOCK_NOTE.contains("抓取中") && SCRAPING_LOCK_NOTE.contains("鎖定"));
        assert!(SCRAPING_LOCK_NOTE.starts_with('⏳'), "字型沒有 🔒，改用 ⏳");
    }

    /// 裁示 23：完整網址才抓
    #[test]
    fn only_complete_urls_are_accepted() {
        assert!(url_submit_check("https://www.amazon.co.jp/dp/B084DRZ4JQ").is_ok());
        assert!(url_submit_check(" https://www.amazon.co.jp/gp/product/B0G2HHNF2D/ref=sw_img_1?th=1 ").is_ok());
        assert!(url_submit_check("https://amzn.asia/d/abc123").is_ok());
        for bad in ["", "https://www.amazon.co.jp/", "https://www.amazon.co.jp/dp/", "www.amazon.co.jp/dp/B084DRZ4JQ", "https://example.com/dp/B084DRZ4JQ", "https://www.amazon.co.jp/dp/B084DRZ4J"] {
            assert!(url_submit_check(bad).is_err(), "{bad:?}");
        }
    }

    /// 樂天、BicCamera 只有標籤判別：按 Enter 明說抓取還沒做，不誤報網址不完整
    #[test]
    fn rakuten_and_biccamera_say_scraping_not_yet_supported() {
        let err = url_submit_check("https://item.rakuten.co.jp/shop/1/").unwrap_err();
        assert!(err.contains("rakuten.co.jp") && err.contains("還沒做"), "{err}");
        let err = url_submit_check("https://www.biccamera.com/bc/item/123/").unwrap_err();
        assert!(err.contains("biccamera.com") && err.contains("還沒做"), "{err}");
    }
}
