//! 實機測試（預設略過）：需要 9222 Chrome 已登入 X。只操作自己開的分頁，結束時清空並關閉它。
//! 執行：cargo test live_ -- --ignored --nocapture

use super::fill::{eval, type_text, wait_compose_ready};
use super::selectors::{COMPOSE_TEXTAREA, COMPOSE_URL};
use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::input::InsertTextParams;
use chromiumoxide::cdp::browser_protocol::target::CreateTargetParams;
use futures::StreamExt;

const DRAFT: &str = "（P4 實機測試用草稿，不會發佈）";

#[tokio::test]
#[ignore = "實機：需要 9222 Chrome 已登入 X"]
async fn live_draft_in_compose_box_stops_before_typing() {
    let (browser, mut handler) = Browser::connect("http://127.0.0.1:9222").await.expect("連不上 9222 Chrome");
    tokio::spawn(async move { while handler.next().await.is_some() {} });
    let page = browser.new_page(CreateTargetParams::new(COMPOSE_URL)).await.expect("開分頁失敗");
    println!("自開分頁 target id：{}", page.target_id().inner());
    wait_compose_ready(&page).await.expect("發文框沒出現");
    let sel = serde_json::to_string(COMPOSE_TEXTAREA).unwrap();
    let value_js = format!("document.querySelector({sel}).value");
    // 模擬草稿：先在發文框放一段字（同樣只用 insertText，不送任何按鍵）
    let _: bool = eval(&page, &format!("(() => {{ document.querySelector({sel}).focus(); return true; }})()")).await.unwrap();
    page.execute(InsertTextParams::new(DRAFT)).await.unwrap();
    let before: String = eval(&page, &value_js).await.unwrap();
    println!("填入前發文框：{before}");

    let err = type_text(&page, "這段不應該被填入", &|_| {}).await.expect_err("有草稿時應該停下");
    let after: String = eval(&page, &value_js).await.unwrap();
    println!("程式回報：{err:#}");
    println!("填入後發文框：{after}");

    // 清理：清空這個分頁的發文框並關閉它（只動自開分頁）
    let _: bool = eval(&page, &format!("(() => {{ const t = document.querySelector({sel}); t.focus(); t.select(); document.execCommand('delete'); return true; }})()")).await.unwrap();
    let cleared: String = eval(&page, &value_js).await.unwrap();
    println!("清空後字數：{}", cleared.chars().count());
    page.close().await.expect("關閉分頁失敗");
    println!("已關閉自開分頁");

    assert_eq!(before, DRAFT);
    assert_eq!(after, DRAFT, "草稿不可被改動或混入新文字");
    assert!(format!("{err:#}").contains("已經有文字"));
}
