//! 商品來源標籤（shopify-lister-translation-spec.md P1、裁示 D5）。
//! 依網址的 host 判斷來源；新增來源時只改 `SOURCE_RULES` 這張表。

/// 一筆來源規則：host 等於 `domain` 或是它的子網域（`*.domain`）時套用
struct SourceRule {
    domain: &'static str,
    label: &'static str,
    enabled: bool,
}

/// 來源對照表。標籤三站都啟用（貼上網址就判別顯示，2026-12-11 使用者裁示）；
/// 商品抓取目前只有 amazon.co.jp，樂天、BicCamera 的抓取日後再加。
const SOURCE_RULES: [SourceRule; 3] = [
    SourceRule { domain: "amazon.co.jp", label: "amazon.co.jp", enabled: true },
    SourceRule { domain: "rakuten.co.jp", label: "rakuten.co.jp", enabled: true },
    SourceRule { domain: "biccamera.com", label: "biccamera.com", enabled: true },
];

/// 網址 → 來源標籤；host 不在表裡、規則未啟用、網址空白或無法解析時回傳 None
pub fn source_site(url: &str) -> Option<&'static str> {
    let host = host_of(url)?;
    SOURCE_RULES
        .iter()
        .filter(|rule| rule.enabled)
        .find(|rule| host == rule.domain || host.ends_with(&format!(".{}", rule.domain)))
        .map(|rule| rule.label)
}

/// 取出網址的 host（小寫、去掉帳密、連接埠與結尾的點）；不是 http(s) 網址回傳 None
fn host_of(url: &str) -> Option<String> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = host_port.split(':').next()?.trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amazon_hosts_map_to_label() {
        assert_eq!(source_site("https://www.amazon.co.jp/dp/B0XXXX"), Some("amazon.co.jp"));
        assert_eq!(source_site("https://amazon.co.jp/dp/B0XXXX"), Some("amazon.co.jp"));
        assert_eq!(source_site("HTTPS://WWW.Amazon.co.jp:443/dp/B0XXXX?th=1"), Some("amazon.co.jp"));
        assert_eq!(source_site("  https://www.amazon.co.jp./dp/B0XXXX  "), Some("amazon.co.jp"));
    }

    #[test]
    fn rakuten_and_biccamera_hosts_map_to_labels() {
        // 標籤先啟用（貼上就判別顯示）；這兩站的商品抓取日後再加
        assert_eq!(source_site("https://item.rakuten.co.jp/shop/1/"), Some("rakuten.co.jp"));
        assert_eq!(source_site("https://www.rakuten.co.jp/"), Some("rakuten.co.jp"));
        assert_eq!(source_site("https://rakuten.co.jp/"), Some("rakuten.co.jp"));
        assert_eq!(source_site("https://www.biccamera.com/bc/item/123/"), Some("biccamera.com"));
        assert_eq!(source_site("https://biccamera.com/bc/item/123/"), Some("biccamera.com"));
    }

    #[test]
    fn lookalike_and_unknown_and_empty_are_none() {
        assert_eq!(source_site("https://evil-amazon.co.jp.example.com/"), None);
        assert_eq!(source_site("https://evilamazon.co.jp/"), None);
        assert_eq!(source_site("https://evilrakuten.co.jp/"), None);
        assert_eq!(source_site("https://biccamera.com.example.com/"), None);
        assert_eq!(source_site("https://example.com/?u=https://www.amazon.co.jp/"), None);
        assert_eq!(source_site("https://amazon.co.jp@evil.example.com/"), None);
        assert_eq!(source_site(""), None);
        assert_eq!(source_site("www.amazon.co.jp/dp/B0XXXX"), None, "沒有 scheme 不猜");
        assert_eq!(source_site("ftp://www.amazon.co.jp/"), None);
    }
}
