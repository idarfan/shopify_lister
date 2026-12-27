//! P4 文字翻譯測試：假的 claude 腳本（P3 沙盒）＋暫存 SQLite 檔；呼叫次數由腳本的 calls.log 計數。

use super::*;
use crate::translate::cli::tests::{echo, Sandbox, AUTH, OFFLINE};

const URL: &str = "https://www.amazon.co.jp/dp/B0TEST0001?th=1";
const KEY: &str = "https://www.amazon.co.jp/dp/B0TEST0001";

/// 規格 P4 驗證的 3 段固定原文：全形數字、万、品牌片假名（ブリタ）、對照表詞（ポット型浄水器）
const SOURCE: &str = "## 商品特色
- ブリタのポット型浄水器、容量２．４Ｌ
- カートリッジ１個で約１万円お得

## 商品規格
- **ブランド**：ブリタ
- **型番**：KBALCZ1
- **メーカー型番**：ALUNA-XL

## 商品說明
ポット型浄水器で毎日おいしい水を。最大２０００Ｌろ過可能。";

const ZH_FEATURES: &str = "- BRITA 濾水壺，容量 2.4L\n- 1 個濾芯約可省下 1萬日圓";
const ZH_SPECS: &str = "- **品牌**：BRITA\n- **型號**：KBALCZ1\n- **製造商型號**：ALUNA-XL";
const ZH_DESCRIPTION: &str = "用濾水壺每天喝到好喝的水。最多可過濾 2000L。";

fn envelope(features: &str, specs: &str, description: &str) -> String {
    serde_json::json!({
        "type": "result", "subtype": "success", "is_error": false, "api_error_status": null,
        "result": "", "total_cost_usd": 0.05,
        "structured_output": { "features": features, "specs": specs, "description": description,
            "title_zh": "BRITA 濾水壺 2.4L", "seo_title": "BRITA 濾水壺 2.4L 家用推薦",
            "seo_description": "BRITA 濾水壺容量 2.4L，適合小家庭日常飲水，濾芯過濾雜質與異味，壺身輕巧好拿取，放冰箱門邊也不占空間，是每天喝好水的簡單又安心的選擇。",
            "handle_keywords": "brita-water-filter-pitcher",
            "tags": ["濾水壺", "淨水", "廚房用品", "日本選物", "居家"] }
    })
    .to_string()
}

fn good_body() -> String {
    echo(&envelope(ZH_FEATURES, ZH_SPECS, ZH_DESCRIPTION))
}

fn ids(maker: Option<&str>, item: Option<&str>) -> Option<ProductIds> {
    Some(ProductIds { asin: Some("B0TEST0001".into()), item_model: item.map(Into::into), maker_model: maker.map(Into::into) })
}

fn job(ids: Option<ProductIds>, force: bool) -> TextJob {
    TextJob { source_url: URL.into(), title: "ブリタ ポット型浄水器 2.4L".into(), description_text: SOURCE.into(), ids, force }
}

async fn run(sb: &Sandbox, cfg: &CliConfig, job: &TextJob) -> Result<TextOutcome, String> {
    translate_text(&sb.root.join("t.db"), cfg, job, |_| {}).await
}

fn rows(sb: &Sandbox) -> Vec<store::StoredTranslation> {
    let conn = crate::db::open_db(&sb.root.join("t.db")).unwrap();
    store::load_translations(&conn, KEY).unwrap()
}

#[test]
fn splits_three_sections_and_hashes_after_nfkc() {
    let parts = split_sections(SOURCE);
    let keys: Vec<&str> = parts.iter().map(|(s, _)| s.key()).collect();
    assert_eq!(keys, ["features", "specs", "description"]);
    assert!(parts[0].1.starts_with("- ブリタ") && parts[2].1.ends_with("ろ過可能。"));
    assert_eq!(split_sections("## 商品規格\n- **型番**：X").len(), 1, "缺的段落不列出");
    assert_eq!(source_hash("容量２．４Ｌ"), source_hash("容量2.4L"), "hash 在 NFKC 之後計算");
    assert_eq!(source_hash("a").len(), 64);
}

#[test]
fn seo_prompt_uses_common_search_terms_and_covers_two_names() {
    // 使用者 2026-12-17：標題用一般消費者慣用的搜尋詞；標題一個叫法、描述另一個，兩個都覆蓋；品牌可有可無
    assert!(INSTRUCTIONS.contains("一般消費者"), "標題開頭用台灣一般消費者搜尋慣用的叫法");
    assert!(INSTRUCTIONS.contains("一氧化碳偵測器") && INSTRUCTIONS.contains("一氧化碳警報器"), "要有一個叫法放標題、另一個放描述的例子");
    assert!(INSTRUCTIONS.contains("另一個常見叫法"), "seo_description 要帶到另一個叫法");
    assert!(INSTRUCTIONS.contains("品牌可有可無"));
    assert!(!INSTRUCTIONS.contains("title_zh：繁中商品標題（品牌＋品名＋關鍵規格）"), "不再要求品牌開頭");
}

#[test]
fn prompt_sends_only_sections_to_translate() {
    let todo = vec![Todo { section: Section::Specs, source: "型番：X1".into(), hash: String::new(), keep_on_failure: false, kept_edit: None }];
    let plan = Plan { product_key: KEY.into(), todo, reused: 2, mismatches: vec![], seo_only: false, seo_context: vec![], seo_skipped_today: false };
    let prompt = build_prompt(&plan, "原標題");
    assert!(prompt.contains("「万」一律寫成「萬」"));
    assert!(prompt.contains("<<<SOURCE_DATA name=\"specs\">>>\n型番：X1\n"));
    assert!(prompt.contains("<<<SOURCE_DATA name=\"features\">>>\n\n<<<END_SOURCE_DATA>>>"), "不用翻的段落送空白");
}

#[test]
fn fixed_translations_pass_validation() {
    // 測試用的「Claude 回傳」本身必須通過 P2 驗證，否則下面的 draft 斷言沒有意義
    for ((_, src), zh) in split_sections(SOURCE).iter().zip([ZH_FEATURES, ZH_SPECS, ZH_DESCRIPTION]) {
        let report = report_for(src, zh);
        assert!(!report.has_errors(), "{:?}", report);
    }
}

#[tokio::test]
async fn translates_all_draft_then_second_run_makes_no_call() {
    let sb = Sandbox::new("p4_cache");
    let cfg = sb.config(&good_body(), 5_000);
    let first = run(&sb, &cfg, &job(ids(Some("ALUNA-XL"), Some("KBALCZ1")), false)).await.unwrap();
    assert!(first.called);
    assert_eq!((first.drafts, first.failed, first.reused), (3, 0, 0));
    let stored = rows(&sb);
    assert_eq!(stored.len(), 3);
    assert!(stored.iter().all(|r| r.status == "draft" && r.error.is_none()), "{:?}", stored);
    assert_eq!(stored.iter().find(|r| r.section == "features").unwrap().raw_translation.as_deref(), Some(ZH_FEATURES));
    assert_eq!(sb.calls(), 1);

    let second = run(&sb, &cfg, &job(ids(Some("ALUNA-XL"), Some("KBALCZ1")), false)).await.unwrap();
    assert!(!second.called);
    assert_eq!(second.reused, 3);
    assert_eq!(sb.calls(), 1, "第二次不可呼叫 Claude");
    let cached_hit = run(&sb, &cfg, &job(None, false)).await.unwrap();
    assert!(!cached_hit.called, "快取命中（沒有識別值）也沿用");
    assert_eq!(sb.calls(), 1);
    sb.assert_tmp_clean();
}

#[tokio::test]
async fn changed_maker_model_retranslates_but_one_sided_value_reuses() {
    let sb = Sandbox::new("p4_ids");
    let cfg = sb.config(&good_body(), 5_000);
    run(&sb, &cfg, &job(ids(Some("ALUNA-XL"), None), false)).await.unwrap();
    assert_eq!(sb.calls(), 1);

    // 只有一邊有品番・型番、這次沒抓到メーカー型番：缺的不比對，沿用
    let one_sided = run(&sb, &cfg, &job(ids(None, Some("KBALCZ1")), false)).await.unwrap();
    assert!(!one_sided.called);
    assert_eq!(sb.calls(), 1);

    let changed = run(&sb, &cfg, &job(ids(Some("ALUNA-XXL"), Some("KBALCZ1")), false)).await.unwrap();
    assert!(changed.called);
    assert_eq!(changed.mismatches, ["メーカー型番"]);
    assert!(changed.status_line().contains("メーカー型番 與上次不同"));
    assert_eq!(sb.calls(), 2);
}

#[tokio::test]
async fn url_asin_differs_from_page_asin_is_an_error_without_call() {
    let sb = Sandbox::new("p4_asin");
    let cfg = sb.config(&good_body(), 5_000);
    let other = Some(ProductIds { asin: Some("B0OTHER999".into()), ..ProductIds::default() });
    let err = run(&sb, &cfg, &job(other, false)).await.unwrap_err();
    assert!(err.contains("B0TEST0001") && err.contains("B0OTHER999"), "{}", err);
    assert_eq!(sb.calls(), 0);
    assert!(rows(&sb).is_empty());
}

#[tokio::test]
async fn validation_error_is_saved_as_failed_with_reason() {
    let sb = Sandbox::new("p4_failed");
    let cfg = sb.config(&echo(&envelope("- ブリタ 濾水壺，容量 2.4L\n- 1 個濾芯約可省下 1萬日圓", ZH_SPECS, "")), 5_000);
    let out = run(&sb, &cfg, &job(ids(None, None), false)).await.unwrap();
    assert_eq!((out.drafts, out.failed), (1, 2));
    assert!(out.status_line().starts_with('❌'));
    let stored = rows(&sb);
    let features = stored.iter().find(|r| r.section == "features").unwrap();
    assert_eq!(features.status, "failed");
    assert!(features.error.as_deref().unwrap().contains("假名"), "{:?}", features.error);
    assert_eq!(features.raw_translation.as_deref().map(|t| t.starts_with("- ブリタ")), Some(true), "未通過的譯文也要存（D4）");
    let description = stored.iter().find(|r| r.section == "description").unwrap();
    assert!(description.error.as_deref().unwrap().contains("空的"));

    // failed 不算快取：再翻一次會呼叫
    run(&sb, &cfg, &job(ids(None, None), false)).await.unwrap();
    assert_eq!(sb.calls(), 2);
}

#[tokio::test]
async fn cli_failures_are_saved_as_failed_or_pending() {
    let sb = Sandbox::new("p4_cli_fail");
    let auth = run(&sb, &sb.config(&echo(AUTH), 5_000), &job(None, false)).await.unwrap();
    assert_eq!(auth.cli_error.as_ref().map(|(k, _)| *k), Some(ErrorKind::Auth));
    assert!(rows(&sb).iter().all(|r| r.status == "failed" && r.error.as_deref().unwrap().contains("/login")));

    let offline = run(&sb, &sb.config(&echo(OFFLINE), 5_000), &job(None, false)).await.unwrap();
    assert!(offline.status_line().starts_with("⚠️"));
    assert!(rows(&sb).iter().all(|r| r.status == "pending"), "離線存 pending，等連線恢復再翻");
    assert_eq!(sb.calls(), 2);
    sb.assert_tmp_clean();
}

#[tokio::test]
async fn force_retranslates_and_keeps_old_draft_when_call_fails() {
    let sb = Sandbox::new("p4_force");
    let cfg = sb.config(&good_body(), 5_000);
    run(&sb, &cfg, &job(None, false)).await.unwrap();
    let forced = run(&sb, &cfg, &job(None, true)).await.unwrap();
    assert!(forced.called && forced.drafts == 3);
    assert_eq!(sb.calls(), 2, "重翻忽略快取");

    let failing = run(&sb, &sb.config(&echo(AUTH), 5_000), &job(None, true)).await.unwrap();
    assert!(failing.cli_error.is_some());
    assert!(rows(&sb).iter().all(|r| r.status == "draft"), "重翻失敗時保留仍有效的舊翻譯");
}

/// 真實呼叫（會用到 Claude Pro 額度）：3 段固定原文都要是 draft、沒有 error，第二次不呼叫。
/// 執行：`cargo test p4_real_call -- --ignored --nocapture`
#[tokio::test]
#[ignore = "真實呼叫 claude（wsl.exe），會用到 Pro 額度"]
async fn p4_real_call_fixed_texts_all_draft() {
    let db = std::env::temp_dir().join(format!("shopify_lister_p4_real_{}.db", crate::test_dirs::run_id()));
    let _ = std::fs::remove_file(&db);
    let config = CliConfig::wsl_default();
    let job = job(ids(Some("ALUNA-XL"), Some("KBALCZ1")), false);
    let started = std::time::Instant::now();
    let first = translate_text(&db, &config, &job, |s| println!("status: {}", s)).await.unwrap();
    println!("first: {:?}  elapsed_ms: {}", first, started.elapsed().as_millis());
    println!("status_line: {}", first.status_line());
    let conn = crate::db::open_db(&db).unwrap();
    for row in store::load_translations(&conn, KEY).unwrap() {
        println!("[{}] {} error={:?} warnings={:?}\n{}", row.section, row.status, row.error, row.warnings_json, row.raw_translation.unwrap_or_default());
    }
    let second = translate_text(&db, &config, &job, |s| println!("status: {}", s)).await.unwrap();
    println!("second: {:?}", second);
    let left: Vec<_> = std::fs::read_dir(&config.tmp_root).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    println!("translate_tmp 剩餘：{:?}", left);
    drop(conn);
    let _ = std::fs::remove_file(&db);
    assert_eq!((first.drafts, first.failed), (3, 0));
    assert!(!second.called);
    assert!(left.is_empty());
}

fn seo_row(sb: &Sandbox) -> Option<crate::db::product_seo_store::ProductSeo> {
    let conn = crate::db::open_db(&sb.root.join("t.db")).unwrap();
    crate::db::product_seo_store::load_product_seo(&conn, KEY).unwrap()
}

fn delete_seo(sb: &Sandbox) {
    let conn = crate::db::open_db(&sb.root.join("t.db")).unwrap();
    crate::db::product_seo_store::delete_product_seo(&conn, KEY).unwrap();
}

/// 把三段都改成使用者審過的 approved＋人工修改譯文（SEO 補產生時不可被覆蓋）
fn approve_with_edits(sb: &Sandbox) {
    let conn = crate::db::open_db(&sb.root.join("t.db")).unwrap();
    conn.execute("UPDATE translations SET status = 'approved', edited_translation = '人工改過：' || section WHERE product_key = ?1", [KEY])
        .unwrap();
}

fn section_snapshot(sb: &Sandbox) -> Vec<(String, String, Option<String>, Option<String>)> {
    let conn = crate::db::open_db(&sb.root.join("t.db")).unwrap();
    let mut st = conn
        .prepare("SELECT section, status, raw_translation, edited_translation FROM translations WHERE product_key = ?1 ORDER BY section")
        .unwrap();
    st.query_map([KEY], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[tokio::test]
async fn seo_output_saved_and_missing_seo_is_filled_without_touching_sections() {
    let sb = Sandbox::new("seo2_saved");
    let cfg = sb.config(&good_body(), 5_000);
    let first = run(&sb, &cfg, &job(None, false)).await.unwrap();
    assert!(first.seo_error.is_none(), "{:?}", first.seo_error);
    let seo = seo_row(&sb).expect("SEO 產出應存進 product_seo");
    assert_eq!(seo.title_zh, "BRITA 濾水壺 2.4L");
    assert_eq!(seo.tags.len(), 5);
    // 舊快取（三段都翻好、使用者審過也改過）卻沒有 SEO：要補產生 SEO，三段譯文一個字都不動
    approve_with_edits(&sb);
    delete_seo(&sb);
    let before = section_snapshot(&sb);
    let second = run(&sb, &cfg, &job(None, false)).await.unwrap();
    assert!(second.called && second.seo_only, "沒有 SEO 要補呼叫一次");
    assert_eq!((second.reused, second.drafts, second.failed), (3, 0, 0));
    assert_eq!(sb.calls(), 2);
    assert_eq!(section_snapshot(&sb), before, "三段譯文、狀態、人工修改都不可被覆蓋");
    assert_eq!(seo_row(&sb).expect("SEO 應補上").seo_title, "BRITA 濾水壺 2.4L 家用推薦");
    let line = second.status_line();
    assert!(line.contains("中文標題") && line.contains("SEO") && line.contains("沿用既有翻譯 3 段"), "{}", line);
    // 補好之後再跑：不再呼叫
    let third = run(&sb, &cfg, &job(None, false)).await.unwrap();
    assert!(!third.called);
    assert_eq!(sb.calls(), 2);
}

#[tokio::test]
async fn seo_only_prompt_carries_all_sections_as_context() {
    let sb = Sandbox::new("seo_only_prompt");
    let cfg = sb.config(&good_body(), 5_000);
    run(&sb, &cfg, &job(None, false)).await.unwrap();
    delete_seo(&sb);
    let conn = crate::db::open_db(&sb.root.join("t.db")).unwrap();
    let plan = plan(&conn, &job(None, false)).unwrap();
    assert!(plan.todo.is_empty() && plan.seo_only);
    let prompt = build_prompt(&plan, "ブリタ ポット型浄水器 2.4L");
    for (section, source) in split_sections(SOURCE) {
        assert!(prompt.contains(source.trim()), "{} 原文要給 Claude 當產 SEO 的依據", section.key());
    }
}

#[tokio::test]
async fn seo_only_invalid_or_failed_call_keeps_sections_and_reports() {
    let sb = Sandbox::new("seo_only_bad");
    let cfg = sb.config(&good_body(), 5_000);
    run(&sb, &cfg, &job(None, false)).await.unwrap();
    approve_with_edits(&sb);
    delete_seo(&sb);
    let before = section_snapshot(&sb);
    let bad = envelope("亂翻", "亂翻", "亂翻").replace("BRITA 濾水壺 2.4L 家用推薦", "Amazon 熱銷濾水壺");
    let outcome = run(&sb, &sb.config(&echo(&bad), 5_000), &job(None, false)).await.unwrap();
    assert!(outcome.seo_only && outcome.seo_error.is_some());
    assert!(outcome.status_line().contains("改用備援"), "{}", outcome.status_line());
    assert_eq!(section_snapshot(&sb), before, "SEO 不合格也不可動到三段");
    let row = seo_row(&sb).expect("T2：只丟不合格的 SEO 標題，其他照存");
    assert!(row.seo_title.is_empty() && row.title_zh == "BRITA 濾水壺 2.4L", "{row:?}");
    // 呼叫失敗也一樣不動三段（T2 起有部分 SEO 就不算缺 SEO，先清掉；也清掉當天失敗紀錄，否則今天不會再自動試）
    delete_seo(&sb);
    crate::db::open_db(&sb.root.join("t.db"))
        .unwrap()
        .execute("DELETE FROM app_kv_cache WHERE k LIKE 'seo_only_failed:%'", [])
        .unwrap();
    let failed = run(&sb, &sb.config("echo 'segfault' >&2\nexit 2", 5_000), &job(None, false)).await.unwrap();
    assert!(failed.cli_error.is_some());
    assert_eq!(section_snapshot(&sb), before);
}

#[tokio::test]
async fn invalid_seo_marked_failed_and_falls_back() {
    let sb = Sandbox::new("seo2_bad");
    // seo_title 含進貨來源字樣 → 只有 SEO 標題不合格（T2：其他四項照用）
    let bad = envelope(ZH_FEATURES, ZH_SPECS, ZH_DESCRIPTION)
        .replace("BRITA 濾水壺 2.4L 家用推薦", "Amazon 熱銷濾水壺");
    let cfg = sb.config(&echo(&bad), 5_000);
    let outcome = run(&sb, &cfg, &job(None, false)).await.unwrap();
    assert_eq!(outcome.drafts, 3, "三段譯文本身仍合格");
    assert!(outcome.seo_error.as_deref().unwrap().contains("進貨來源"), "{:?}", outcome.seo_error);
    let line = outcome.status_line();
    assert!(line.contains("改用備援") && line.starts_with("⚠️"), "SEO 有項目走備援要標 ⚠️：{line}");
    let row = seo_row(&sb).expect("合格的四項照存");
    assert!(row.seo_title.is_empty(), "不合格的 SEO 標題存空字串，61 欄走備援");
    assert_eq!(row.title_zh, "BRITA 濾水壺 2.4L");
    assert_eq!(row.handle_keywords, "brita-water-filter-pitcher");
    assert_eq!(row.tags.len(), 5);
}

#[tokio::test]
#[ignore = "真實呼叫 claude（wsl.exe），會用到 Pro 額度；SEO_E2E_DB＝使用者資料庫的複本，SEO_E2E_URL＝商品網址"]
async fn e2e_seo_only_fills_title_and_seo_for_old_cache() {
    let db = std::path::PathBuf::from(std::env::var("SEO_E2E_DB").expect("要設 SEO_E2E_DB（複本）"));
    let url = std::env::var("SEO_E2E_URL").expect("要設 SEO_E2E_URL");
    let conn = crate::db::open_db(&db).unwrap();
    let (title, description_text): (String, String) = conn
        .query_row("SELECT title, description_text FROM scrape_cache WHERE normalized_url = ?1", [&url], |r| Ok((r.get(0)?, r.get(1)?)))
        .expect("複本裡要有這個網址的抓取快取");
    let snapshot = |conn: &rusqlite::Connection| -> Vec<(String, String, String)> {
        let mut st = conn
            .prepare("SELECT section, status, coalesce(edited_translation, raw_translation, '') FROM translations WHERE product_key = ?1 ORDER BY section")
            .unwrap();
        st.query_map([&url], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
    };
    let before = snapshot(&conn);
    println!("開始前 product_seo：{:?}", crate::db::product_seo_store::load_product_seo(&conn, &url).unwrap());
    drop(conn);
    let job = TextJob { source_url: url.clone(), title, description_text, ids: None, force: false };
    let outcome = translate_text(&db, &CliConfig::wsl_default(), &job, |s| println!("status: {}", s)).await.unwrap();
    println!("狀態列：{}", outcome.status_line());
    let conn = crate::db::open_db(&db).unwrap();
    let seo = crate::db::product_seo_store::load_product_seo(&conn, &url).unwrap();
    println!("補產生的 SEO：{:#?}", seo);
    let after = snapshot(&conn);
    println!("三段譯文前後相同：{}", before == after);
    assert!(outcome.seo_only && outcome.called);
    assert_eq!(before, after, "三段譯文不可被動到");
    assert!(seo.is_some(), "SEO 應補上：{}", outcome.status_line());
}

#[tokio::test]
async fn failed_seo_only_is_not_retried_automatically_the_same_day() {
    // 使用者 2026-12-17（S1 審查質詢 1）：補產生失敗，同一件商品當天只自動試一次，之後要按「重翻」
    let sb = Sandbox::new("seo_only_once_a_day");
    run(&sb, &sb.config(&good_body(), 5_000), &job(None, false)).await.unwrap();
    delete_seo(&sb);
    let failing = sb.config("echo 'segfault' >&2\nexit 2", 5_000);
    let first = run(&sb, &failing, &job(None, false)).await.unwrap();
    assert!(first.seo_only && first.cli_error.is_some());
    let calls_after_fail = sb.calls();
    // 同一天再載入：不呼叫，狀態列說明要按重翻
    let second = run(&sb, &sb.config(&good_body(), 5_000), &job(None, false)).await.unwrap();
    assert!(!second.called, "當天失敗過就不再自動呼叫");
    assert_eq!(sb.calls(), calls_after_fail);
    assert!(second.status_line().contains("重翻"), "{}", second.status_line());
    assert!(second.seo_skipped_today && !second.seo_only);
    // 按「重翻」（force）不受限制，照樣呼叫
    let mut forced = job(None, true);
    forced.force = true;
    let manual = run(&sb, &sb.config("echo 'segfault' >&2\nexit 2", 5_000), &forced).await.unwrap();
    assert!(manual.called, "手動重翻不受當天限制");
    // 換一天（把紀錄改成昨天）：再自動試一次，成功後清掉紀錄
    {
        let conn = crate::db::open_db(&sb.root.join("t.db")).unwrap();
        conn.execute("UPDATE app_kv_cache SET v = '2000-01-01' WHERE k = ?1", [format!("seo_only_failed:{}", KEY)]).unwrap();
    }
    let next_day = run(&sb, &sb.config(&good_body(), 5_000), &job(None, false)).await.unwrap();
    assert!(next_day.seo_only && next_day.called && next_day.seo_error.is_none());
    assert!(seo_row(&sb).is_some());
    let conn = crate::db::open_db(&sb.root.join("t.db")).unwrap();
    let left: i64 = conn.query_row("SELECT count(*) FROM app_kv_cache WHERE k LIKE 'seo_only_failed:%'", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0, "成功後清掉失敗紀錄");
}

#[tokio::test]
async fn invalid_seo_counts_as_failure_for_the_day() {
    let sb = Sandbox::new("seo_only_invalid_once");
    run(&sb, &sb.config(&good_body(), 5_000), &job(None, false)).await.unwrap();
    delete_seo(&sb);
    let bad = envelope("亂翻", "亂翻", "亂翻").replace("BRITA 濾水壺 2.4L 家用推薦", "Amazon 熱銷濾水壺");
    let first = run(&sb, &sb.config(&echo(&bad), 5_000), &job(None, false)).await.unwrap();
    assert!(first.seo_only && first.seo_error.is_some());
    let second = run(&sb, &sb.config(&good_body(), 5_000), &job(None, false)).await.unwrap();
    assert!(!second.called, "SEO 不合格也算失敗，當天不再自動試");
}

#[tokio::test]
async fn offline_failure_does_not_use_up_the_daily_try() {
    // 使用者 2026-12-17（S2 r1 質詢 4）：斷線沒花額度，不算當天那一次，下次載入照樣自動試
    let sb = Sandbox::new("seo_only_offline");
    run(&sb, &sb.config(&good_body(), 5_000), &job(None, false)).await.unwrap();
    delete_seo(&sb);
    let offline = run(&sb, &sb.config(&echo(OFFLINE), 5_000), &job(None, false)).await.unwrap();
    assert!(offline.seo_only && matches!(offline.cli_error, Some((ErrorKind::Offline, _))), "{:?}", offline.cli_error);
    let again = run(&sb, &sb.config(&good_body(), 5_000), &job(None, false)).await.unwrap();
    assert!(again.called && again.seo_only && again.seo_error.is_none(), "斷線後同一天再載入要再試");
    assert!(seo_row(&sb).is_some());
}

fn edit_features(sb: &Sandbox, text: &str) {
    let conn = crate::db::open_db(&sb.root.join("t.db")).unwrap();
    store::save_edit(&conn, KEY, "features", Some(text), "draft", None).unwrap();
}

fn features_row(sb: &Sandbox) -> (String, Option<String>, Option<String>, String) {
    let conn = crate::db::open_db(&sb.root.join("t.db")).unwrap();
    conn.query_row(
        "SELECT status, raw_translation, edited_translation, COALESCE(warnings_json, '') FROM translations WHERE product_key = ?1 AND section = 'features'",
        [KEY],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .unwrap()
}

const EDITED: &str = "- BRITA 濾水壺 容量 2.4L\n- 1 個濾芯約可省 1萬日圓";
const NEW_ZH_FEATURES: &str = "- BRITA 濾水壺，容量 2.4L，日本製\n- 1 個濾芯約可省下 1萬日圓";

/// 「🌐 重翻」按鈕（force）照舊：使用者確認後覆蓋修改，不加提醒
#[tokio::test]
async fn forced_retranslate_still_overwrites_user_edit() {
    let sb = Sandbox::new("p7_force_overwrite");
    let cfg = sb.config(&good_body(), 5_000);
    run(&sb, &cfg, &job(None, false)).await.unwrap();
    edit_features(&sb, EDITED);
    run(&sb, &cfg, &job(None, true)).await.unwrap();
    let (_, raw, edited, warnings) = features_row(&sb);
    assert!(edited.is_none());
    assert_eq!(raw.as_deref(), Some(ZH_FEATURES));
    assert!(!warnings.contains(KEPT_EDIT_NOTE));
}

/// P7 裁示 1（P6 r1 質詢 1）：重抓後原文變了，自動翻譯保留使用者修改、換機器譯文、加提醒；再改或還原時提醒清掉
#[tokio::test]
async fn auto_retranslate_keeps_user_edit_and_flags_it() {
    let sb = Sandbox::new("p7_keep_edit");
    run(&sb, &sb.config(&good_body(), 5_000), &job(None, false)).await.unwrap();
    edit_features(&sb, EDITED);
    let changed = TextJob { description_text: SOURCE.replace("容量２．４Ｌ", "容量２．４Ｌ、日本製"), ..job(None, false) };
    let cfg = sb.config(&echo(&envelope(NEW_ZH_FEATURES, ZH_SPECS, ZH_DESCRIPTION)), 5_000);
    assert!(run(&sb, &cfg, &changed).await.unwrap().called);
    let (status, raw, edited, warnings) = features_row(&sb);
    assert_eq!(edited.as_deref(), Some(EDITED), "使用者的修改不可被清掉");
    assert_eq!(raw.as_deref(), Some(NEW_ZH_FEATURES), "機器譯文換成新的，供比對");
    assert_eq!(status, "draft", "待審");
    assert!(warnings.contains(KEPT_EDIT_NOTE) && warnings.contains("\"edited\""), "{}", warnings);

    let conn = crate::db::open_db(&sb.root.join("t.db")).unwrap();
    store::save_edit(&conn, KEY, "features", None, "draft", None).unwrap();
    let (_, _, edited, warnings) = features_row(&sb);
    assert!(edited.is_none());
    assert!(!warnings.contains(KEPT_EDIT_NOTE), "還原後提醒清掉：{}", warnings);
    assert!(warnings.starts_with('['), "warnings_json 仍是 JSON 陣列：{}", warnings);
}

/// P7 裁示 6（P7a r1 質詢 2）：自動重翻呼叫失敗時，有修改的段只標失敗；修改、舊機器譯文、source_hash 都不動，下次照樣重試
#[tokio::test]
async fn auto_retranslate_failure_keeps_edit_and_old_machine_text() {
    let sb = Sandbox::new("p7_keep_edit_fail");
    run(&sb, &sb.config(&good_body(), 5_000), &job(None, false)).await.unwrap();
    edit_features(&sb, EDITED);
    let changed = TextJob { description_text: SOURCE.replace("容量２．４Ｌ", "容量２．４Ｌ、日本製"), ..job(None, false) };
    let hash_before = section_hash(&sb, "features");
    let failed = run(&sb, &sb.config(&echo(AUTH), 5_000), &changed).await.unwrap();
    assert!(failed.cli_error.is_some());
    let (status, raw, edited, _) = features_row(&sb);
    assert_eq!(status, "failed");
    assert_eq!(edited.as_deref(), Some(EDITED), "修改保留");
    assert_eq!(raw.as_deref(), Some(ZH_FEATURES), "舊機器譯文保留，還原不會變空白");
    assert_eq!(section_hash(&sb, "features"), hash_before, "source_hash 不更新");

    let offline = run(&sb, &sb.config(&echo(OFFLINE), 5_000), &changed).await.unwrap();
    assert!(offline.cli_error.is_some());
    assert_eq!(features_row(&sb).0, "pending", "hash 沒更新，下次照樣重試（這次離線 → pending）");
    assert_eq!(features_row(&sb).1.as_deref(), Some(ZH_FEATURES));
}

fn section_hash(sb: &Sandbox, section: &str) -> String {
    let conn = crate::db::open_db(&sb.root.join("t.db")).unwrap();
    conn.query_row("SELECT source_hash FROM translations WHERE product_key = ?1 AND section = ?2", [KEY, section], |r| r.get(0)).unwrap()
}
