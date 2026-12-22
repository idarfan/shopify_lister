//! Threads 串文自動附商品連結（x-post 規格裁示 70，使用者 2026-12-22）。
//! 連結段三行放在第 2 則最後面；只切出 1 則時接在第 1 則後面、放不下才另開第 2 則。
//! 範本裡完全相同的跟團行拿掉，整串只出現一次。沒有網址就照舊切分。

/// 連結段第一行
pub const LINK_INTRO: &str = "🛒 商品頁在這裡，規格、下單看這邊：";
/// 跟團行（範本最後一行，也是連結段最後一行）
pub const JOIN_LINE: &str = "✋ 要跟團的請在下方留言＋1";
/// 沒有商品網址時預覽顯示的提醒
pub const NO_LINK_NOTICE: &str = "這件商品還沒有 Shopify 商品網址，串文沒有附連結";

/// `https://<商店>.myshopify.com` ＋ 網址代碼 → 商品頁網址；代碼空白回 None
pub fn product_url(shop_base: &str, handle: &str) -> Option<String> {
    let handle = handle.trim();
    (!handle.is_empty()).then(|| format!("{}/products/{}", shop_base.trim_end_matches('/'), handle))
}

/// 連結段三行
pub fn link_block(url: &str) -> String {
    format!("{LINK_INTRO}\n{url}\n{JOIN_LINE}")
}

/// 切成 Threads 串文；有網址時在第 2 則最後放連結段（見模組說明）
pub fn split_threads_with_link(rendered: &str, url: Option<&str>) -> Vec<String> {
    let Some(url) = url else {
        return super::threads::split_threads(rendered);
    };
    let body: String = rendered.lines().filter(|l| l.trim() != JOIN_LINE).collect::<Vec<_>>().join("\n");
    let chunks = super::threads::split_unnumbered(&body);
    super::threads::number_chunks(insert_block(chunks, &link_block(url)))
}

fn fits(chunk: &str) -> bool {
    super::threads::threads_len(chunk) <= super::threads::CHUNK_LIMIT
}

fn append(chunk: &str, block: &str) -> String {
    if chunk.is_empty() { block.to_owned() } else { format!("{chunk}\n{block}") }
}

/// 連結段放進第 2 則（只有 1 則時放第 1 則）；放不下就把那則最後幾行往後挪
fn insert_block(chunks: Vec<String>, block: &str) -> Vec<String> {
    if chunks.is_empty() {
        return vec![block.to_owned()];
    }
    if chunks.len() == 1 {
        let only = append(&chunks[0], block);
        return if fits(&only) { vec![only] } else { vec![chunks[0].clone(), block.to_owned()] };
    }
    let mut kept: Vec<&str> = chunks[1].lines().collect();
    let mut moved: Vec<&str> = Vec::new();
    while !kept.is_empty() && !fits(&append(&kept.join("\n"), block)) {
        moved.insert(0, kept.pop().unwrap_or_default());
    }
    let second = append(&kept.join("\n"), block);
    let rest: Vec<&str> = moved.into_iter().chain(chunks[2..].iter().flat_map(|c| c.lines())).collect();
    let mut out = vec![chunks[0].clone(), second];
    out.extend(super::threads::split_unnumbered(&rest.join("\n")));
    out
}

#[cfg(test)]
#[path = "threads_link_tests.rs"]
mod tests;
