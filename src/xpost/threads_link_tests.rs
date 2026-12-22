use super::*;
use crate::xpost::threads::{split_threads, threads_len, THREADS_LIMIT};

const URL: &str = "https://shop-x.myshopify.com/products/bear-spray-b0test0001";

fn strip_number(c: &str) -> &str {
    c.rsplit_once('（').map(|(a, _)| a).unwrap_or(c)
}

fn lines_of(chunks: &[String]) -> Vec<String> {
    chunks.iter().flat_map(|c| strip_number(c).lines().map(str::to_owned).collect::<Vec<_>>()).collect()
}

#[test]
fn product_url_uses_each_products_own_handle() {
    assert_eq!(product_url("https://shop-x.myshopify.com", "bear-spray-b0test0001").as_deref(), Some(URL));
    assert_eq!(product_url("https://shop-x.myshopify.com/", " lamp-b0test0002 ").as_deref(),
        Some("https://shop-x.myshopify.com/products/lamp-b0test0002"));
    assert_eq!(product_url("https://shop-x.myshopify.com", "  "), None);
}

#[test]
fn link_block_is_the_three_lines_the_user_gave() {
    assert_eq!(link_block(URL), format!("🛒 商品頁在這裡，規格、下單看這邊：\n{URL}\n✋ 要跟團的請在下方留言＋1"));
}

#[test]
fn without_url_output_is_unchanged() {
    let rendered = "團購開始\n第二行\n✋ 要跟團的請在下方留言＋1";
    assert_eq!(split_threads_with_link(rendered, None), split_threads(rendered));
}

#[test]
fn single_post_gets_block_appended_and_join_line_once() {
    let out = split_threads_with_link("團購開始\n第二行\n✋ 要跟團的請在下方留言＋1", Some(URL));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0], format!("團購開始\n第二行\n{}（1/1）", link_block(URL)));
}

#[test]
fn block_goes_to_end_of_second_post_and_join_line_is_removed_elsewhere() {
    let line = "啊".repeat(100);
    let mut body: Vec<String> = (0..10).map(|_| line.clone()).collect();
    body.push("📦 台灣國內採郵局寄送".into());
    body.push(JOIN_LINE.into());
    let out = split_threads_with_link(&body.join("\n"), Some(URL));
    assert!(out.len() >= 3, "要有 3 則以上才能驗第 2 則：{}", out.len());
    assert!(strip_number(&out[1]).ends_with(&link_block(URL)), "第 2 則最後要是連結段：{}", out[1]);
    let all = lines_of(&out);
    assert_eq!(all.iter().filter(|l| l.as_str() == JOIN_LINE).count(), 1, "跟團行整串只能一次");
    assert_eq!(all.iter().filter(|l| l.as_str() == URL).count(), 1);
    assert_eq!(all.last().map(String::as_str), Some("📦 台灣國內採郵局寄送"), "寄送行留在原位");
    let total = out.len();
    for (i, c) in out.iter().enumerate() {
        assert!(threads_len(c) <= THREADS_LIMIT, "第 {} 則超標：{}", i + 1, threads_len(c));
        assert!(c.ends_with(&format!("（{}/{}）", i + 1, total)));
    }
}

#[test]
fn full_second_post_moves_its_last_lines_back_and_loses_nothing() {
    // 每行 120 字：每則放 4 行（4×120+3=483 ≤ 492），第 2 則滿了，加連結段要挪行
    let body: Vec<String> = (0..12).map(|i| format!("{i:02}{}", "啊".repeat(118))).collect();
    let out = split_threads_with_link(&body.join("\n"), Some(URL));
    assert!(strip_number(&out[1]).ends_with(&link_block(URL)));
    let content: Vec<String> = lines_of(&out).into_iter().filter(|l| !link_block(URL).lines().any(|b| b == l)).collect();
    assert_eq!(content, body, "內容一行都不能少、順序不變");
    for c in &out {
        assert!(threads_len(c) <= THREADS_LIMIT, "超標：{}", threads_len(c));
    }
}

#[test]
fn single_post_too_full_for_block_opens_second_post_for_it() {
    let body: Vec<String> = (0..4).map(|_| "啊".repeat(120)).collect();
    let out = split_threads_with_link(&body.join("\n"), Some(URL));
    assert_eq!(out.len(), 2);
    assert_eq!(out[1], format!("{}（2/2）", link_block(URL)));
}

#[test]
fn template_without_join_line_still_gets_block() {
    let out = split_threads_with_link("團購開始\n第二行", Some(URL));
    assert_eq!(out[0], format!("團購開始\n第二行\n{}（1/1）", link_block(URL)));
}

#[test]
fn similar_but_different_join_line_is_kept() {
    let out = split_threads_with_link("團購開始\n✋ 要跟團的請私訊我", Some(URL));
    assert!(out[0].contains("✋ 要跟團的請私訊我"));
}

/// 端到端（手動跑）：P48_DIR 放正式資料的副本（products.db、x_post_config.json、shopify_config.json），
/// 對每件已上架商品照預覽同一條路產生串文，印出來核對連結段位置。
/// `P48_DIR=… cargo test --lib e2e_real_products_threads_link -- --ignored --nocapture`
#[test]
#[ignore]
fn e2e_real_products_threads_link() {
    use crate::db::listed_handle_store::handle_for_product_key;
    use crate::db::translation_store::load_sections;
    use crate::xpost::config::XPostConfig;
    use crate::xpost::template::{render, PostInput};
    let dir = std::path::PathBuf::from(std::env::var("P48_DIR").expect("P48_DIR"));
    let conn = crate::db::open_db(&dir.join("products.db")).unwrap();
    let config = XPostConfig::load_or_create(&dir).unwrap();
    let shop: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("shopify_config.json")).unwrap()).unwrap();
    let base = format!("https://{}.myshopify.com", shop["store_handle"].as_str().unwrap());
    let mut stmt = conn.prepare("SELECT amazon_url, title, final_price_twd FROM listed_products").unwrap();
    let rows: Vec<(String, String, f64)> =
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect();
    for (url, title, twd) in rows {
        let key = crate::models::normalize_amazon_url(&url);
        let sections = load_sections(&conn, &key).unwrap();
        let text = |n: &str| sections.iter().find(|s| s.section == n).map(|s| s.effective().to_owned()).unwrap_or_default();
        let base_input = PostInput {
            emoji: config.default_emoji.clone(),
            features: text("features"),
            specs: text("specs"),
            image_text: text("image_text"),
            ..PostInput::default()
        };
        let input = crate::xpost::prefill::prefill(&base_input, &title, twd);
        let link = handle_for_product_key(&conn, &key).unwrap().and_then(|h| product_url(&base, &h));
        let out = split_threads_with_link(&render(&input, &config), link.as_deref());
        println!("===== {key}｜連結：{}｜共 {} 則", link.as_deref().unwrap_or("（沒有，不附）"), out.len());
        for (i, c) in out.iter().enumerate() {
            assert!(threads_len(c) <= THREADS_LIMIT, "{key} 第 {} 則超標", i + 1);
            // P49：真實商品每則連結數（連結段那則 1 個，其餘 0 個）
            let links = crate::xpost::threads::link_count(c);
            assert!(links <= crate::xpost::threads::THREADS_MAX_LINKS, "{key} 第 {} 則連結 {links} 個", i + 1);
            println!("--- 第 {} 則（{} 字，連結 {links} 個）\n{c}", i + 1, threads_len(c));
        }
        assert_eq!(out.iter().map(|c| crate::xpost::threads::link_count(c)).sum::<usize>(), usize::from(link.is_some()));
        if let Some(l) = &link {
            let at = if out.len() >= 2 { 1 } else { 0 };
            assert!(strip_number(&out[at]).ends_with(&link_block(l)), "{key} 連結段不在第 {} 則最後", at + 1);
            assert_eq!(lines_of(&out).iter().filter(|x| x.as_str() == JOIN_LINE).count(), 1);
        }
    }
}
