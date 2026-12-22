use super::*;
use crate::db::opener_store::{load_opener, save_opener_edit};
use crate::db::translation_store::{save_translation, upsert_product, TranslationRecord};
use crate::models::ProductIds;
use crate::translate::cli::tests::{Sandbox, OFFLINE};

const MUSE: &str = "停電時最怕手電筒剛好沒電。這顆三菱的露營燈 3 號、4 號電池都能用，家裡剩哪種電池就塞哪種，不用另外囤專用電池。你家防災包裡現在放的是幾號電池？";

fn input() -> OpenerInput {
    OpenerInput {
        title_zh: "LED露營燈 手電筒兩用 150流明".into(),
        features: "- 3號、4號電池都能用\n- 防滴 IPX4\n- 容量 3.5 公升".into(),
        specs: "- **尺寸**：7.6×12.5cm\n- **重量**：1500 g".into(),
    }
}

fn no_digits_input() -> OpenerInput {
    OpenerInput { title_zh: "露營燈".into(), features: "- 防滴".into(), specs: "- **顏色**：白".into() }
}

/// n 個字、最後是全形問號、沒有數字
fn of_len(n: usize) -> String {
    format!("{}？", "好".repeat(n - 1))
}

fn check(text: &str) -> Result<(), String> {
    check_opener(text, &input(), &["Amazon".to_owned(), "樂天".to_owned()])
}

// ---- 檢查：字數 ----

#[test]
fn length_bounds_30_to_120() {
    assert!(check(&of_len(29)).is_err());
    assert!(check(&of_len(30)).is_ok());
    assert!(check(&of_len(120)).is_ok());
    assert!(check(&of_len(121)).is_err());
    // 頭尾空白與換行不算字
    assert!(check(&format!("  {}\n", of_len(30))).is_ok());
    assert!(check(&format!("{}\n{}", "好".repeat(14), of_len(15))).is_err(), "換行不算，只有 29 字");
}

// ---- 檢查：問號 ----

#[test]
fn must_end_with_fullwidth_question_mark() {
    assert!(check(&format!("{}。", "好".repeat(40))).is_err());
    assert!(check(&format!("{}?", "好".repeat(40))).is_err(), "半形 ? 刻意擋下（P50spec r2 質詢 2）");
    assert!(check(&format!("{}？  ", "好".repeat(40))).is_ok(), "結尾空白不算");
}

// ---- 檢查：禁用字串 ----

#[test]
fn banned_strings_are_rejected() {
    let base = "好".repeat(30);
    for bad in ["http://x.co", "https://x.co", "NT$", "ＮＴ＄", "團購", "#防災", "＃防災", "Amazon", "樂天"] {
        assert!(check(&format!("{bad}{base}？")).is_err(), "應擋下：{bad}");
    }
}

#[test]
fn exaggerations_are_rejected_but_zui_pa_passes() {
    let base = "好".repeat(30);
    for bad in EXAGGERATIONS {
        assert!(check(&format!("{bad}{base}？")).is_err(), "應擋下：{bad}");
    }
    assert!(check(&format!("１００％{base}？")).is_err(), "全形 100% 也擋");
    assert!(check(&format!("停電時最怕{base}？")).is_ok());
}

#[test]
fn price_yuan_after_digits_rejected_but_words_pass() {
    let base = "好".repeat(30);
    // 輸入沒有 1162 也會被數字檢查擋，所以用有 1500 的輸入確認是「元」這條擋的
    for bad in ["1500元", "1,500 元", "１５００元", "1500 元"] {
        let err = check(&format!("{bad}{base}？")).unwrap_err();
        assert!(err.contains("元"), "{bad}：{err}");
    }
    assert!(check(&format!("元素{base}？")).is_ok());
    assert!(check(&format!("單元{base}？")).is_ok());
}

#[test]
fn emoji_and_kana_rejected() {
    let base = "好".repeat(30);
    assert!(check(&format!("🔦{base}？")).is_err());
    assert!(check(&format!("☀{base}？")).is_err());
    assert!(check(&format!("ランタン{base}？")).is_err());
    assert!(check(&format!("すごい{base}？")).is_err());
}

// ---- 檢查：數字 ----

#[test]
fn digits_must_appear_in_input() {
    let base = "好".repeat(30);
    let err = check(&format!("200流明{base}？")).unwrap_err();
    assert!(err.contains("200"), "{err}");
    assert!(check(&format!("150 流明{base}？")).is_ok(), "輸入有「150流明」");
    assert!(check(&format!("１５０流明{base}？")).is_ok(), "全形先轉半形");
    assert!(check(&format!("3.5公升{base}？")).is_ok(), "3.5 取成 3、5");
    // 子字串不算：輸入只有 1500，寫 150 要擋……但輸入也有 150，所以另用只有 1500 的輸入
    let only_1500 = OpenerInput { title_zh: String::new(), features: "- 重 1500 g".into(), specs: String::new() };
    assert!(check_opener(&format!("約150克{base}？"), &only_1500, &[]).is_err());
    assert!(check_opener(&format!("約1500克{base}？"), &only_1500, &[]).is_ok());
}

#[test]
fn muse_example_passes() {
    assert_eq!(check(MUSE), Ok(()));
    // 數字比對以外全部通過：換成沒有 3、4 的輸入時，只有數字這條擋
    let err = check_opener(MUSE, &no_digits_input(), &[]).unwrap_err();
    assert!(err.contains("數字"), "{err}");
}

// ---- 提示詞 ----

#[test]
fn prompt_lists_every_rule_and_no_price() {
    let p = build_prompt(&input(), &["Amazon".to_owned(), "樂天".to_owned()]);
    for must in ["30～120 字", "全形「？」", "emoji", "#", "＃", "NT$", "「元」", "團購", "網址", "Amazon、樂天", "平假名或片假名", "不編數字"] {
        assert!(p.contains(must), "提示詞少了：{must}");
    }
    for e in EXAGGERATIONS {
        assert!(p.contains(e), "提示詞少了誇大詞：{e}");
    }
    assert!(p.contains("150流明") && p.contains("1500 g"));
    // 輸入沒有價格欄位；商品資料段落不含價格
    let data = &p[p.find("商品名稱：").unwrap()..];
    assert!(!data.contains("NT$") && !data.contains("售價"), "{data}");
}

#[test]
fn parse_output_strict() {
    assert_eq!(parse_opener_output(r#"{"opener":" 好？ "}"#).unwrap(), "好？");
    assert!(parse_opener_output(r#"{"opener":"好？","extra":1}"#).is_err());
    assert!(parse_opener_output("不是 JSON").is_err());
}

// ---- 產生流程（假 CLI） ----

fn reply(opener: &str) -> String {
    let inner = serde_json::json!({ "opener": opener }).to_string();
    serde_json::json!({
        "type": "result", "subtype": "success", "is_error": false, "api_error_status": null,
        "result": inner, "structured_output": { "opener": opener }, "total_cost_usd": 0.01
    })
    .to_string()
}

fn seed(db: &Path, key: &str) {
    let conn = crate::db::open_db(db).unwrap();
    upsert_product(&conn, key, key, &ProductIds::default()).unwrap();
    for (section, text) in [("features", input().features), ("specs", input().specs)] {
        save_translation(&conn, &TranslationRecord {
            product_key: key,
            section,
            source_hash: "h",
            source_text: "原文",
            raw_translation: Some(&text),
            status: "draft",
            warnings_json: "[]",
            error: None,
            model: "m",
        })
        .unwrap();
    }
}

fn fake(sb: &Sandbox, body_reply: &str) -> CliConfig {
    let path = sb.root.join("reply.json");
    std::fs::write(&path, body_reply).unwrap();
    sb.config(&format!("cat '{}'", path.display()), 5000)
}

const KEY: &str = "https://www.amazon.co.jp/dp/B0OPENER01";

#[tokio::test]
async fn generated_opener_is_saved() {
    let sb = Sandbox::new("opener_saved");
    let db = sb.root.join("products.db");
    seed(&db, KEY);
    let ok = format!("家裡停電時{}只要 3 號電池就能亮？", "好".repeat(20));
    let out = generate_opener(&db, &fake(&sb, &reply(&ok)), KEY, &[], false).await.unwrap();
    assert_eq!(out, OpenerOutcome::Saved(ok.clone()));
    let conn = crate::db::open_db(&db).unwrap();
    let stored = load_opener(&conn, KEY).unwrap().unwrap();
    assert_eq!(stored.raw_text, ok);
    assert_eq!(stored.source_hash, load_input(&conn, KEY).unwrap().hash());
    assert_eq!(sb.calls(), 1);
}

#[tokio::test]
async fn rejected_or_failed_opener_is_not_saved() {
    let sb = Sandbox::new("opener_rejected");
    let db = sb.root.join("products.db");
    seed(&db, KEY);
    let bad = format!("{}最強？", "好".repeat(30));
    let out = generate_opener(&db, &fake(&sb, &reply(&bad)), KEY, &[], false).await.unwrap();
    assert!(matches!(&out, OpenerOutcome::Rejected(w) if w.contains("最強")), "{out:?}");
    assert!(out.is_warning());
    assert_eq!(sb.calls(), 1, "檢查不合格不自動重試");
    let out = generate_opener(&db, &fake(&sb, OFFLINE), KEY, &[], false).await.unwrap();
    assert!(matches!(out, OpenerOutcome::Failed(_)), "{out:?}");
    let conn = crate::db::open_db(&db).unwrap();
    assert_eq!(load_opener(&conn, KEY).unwrap(), None);
}

#[tokio::test]
async fn auto_mode_respects_unchanged_and_edited() {
    let sb = Sandbox::new("opener_auto");
    let db = sb.root.join("products.db");
    seed(&db, KEY);
    let ok = format!("家裡停電時{}只要 3 號電池就能亮？", "好".repeat(20));
    let config = fake(&sb, &reply(&ok));
    generate_opener(&db, &config, KEY, &[], false).await.unwrap();
    // 輸入沒變：不呼叫
    assert_eq!(generate_opener(&db, &config, KEY, &[], false).await.unwrap(), OpenerOutcome::Unchanged);
    assert_eq!(sb.calls(), 1);
    // 使用者改過、輸入也變了：自動不蓋
    {
        let conn = crate::db::open_db(&db).unwrap();
        save_opener_edit(&conn, KEY, "我自己寫的？").unwrap();
        conn.execute("UPDATE translations SET edited_translation = '- 新特色：3號電池' WHERE section = 'features'", []).unwrap();
    }
    assert_eq!(generate_opener(&db, &config, KEY, &[], false).await.unwrap(), OpenerOutcome::KeptEdited);
    assert_eq!(sb.calls(), 1);
    // 按鈕（force）：照寫，蓋掉修改
    let out = generate_opener(&db, &config, KEY, &[], true).await.unwrap();
    assert_eq!(out, OpenerOutcome::Saved(ok.clone()));
    let conn = crate::db::open_db(&db).unwrap();
    assert_eq!(load_opener(&conn, KEY).unwrap().unwrap().edited_text, None);
}

#[tokio::test]
async fn no_translation_means_no_call() {
    let sb = Sandbox::new("opener_noinput");
    let db = sb.root.join("products.db");
    let out = generate_opener(&db, &fake(&sb, &reply("x")), KEY, &[], true).await.unwrap();
    assert_eq!(out, OpenerOutcome::NoInput);
    assert_eq!(sb.calls(), 0);
}

#[test]
fn opener_written_only_after_new_drafts_without_error() {
    use crate::translate::cli_classify::ErrorKind;
    use crate::translate::text::TextOutcome;
    // 有譯出新段落、沒錯誤：寫
    assert!(should_write_opener(&TextOutcome { called: true, drafts: 2, ..Default::default() }));
    // 快取命中（沒譯新段落）：不寫，舊商品載入不自動補寫
    assert!(!should_write_opener(&TextOutcome { reused: 3, ..Default::default() }));
    // 只補 SEO、段落沿用：不寫
    assert!(!should_write_opener(&TextOutcome { called: true, seo_only: true, ..Default::default() }));
    // 呼叫失敗：不寫
    let failed = TextOutcome { called: true, drafts: 1, cli_error: Some((ErrorKind::Offline, "x".into())), ..Default::default() };
    assert!(!should_write_opener(&failed));
}

#[test]
fn outcome_notes() {
    assert_eq!(OpenerOutcome::Unchanged.note(), None);
    assert_eq!(OpenerOutcome::KeptEdited.note().unwrap(), "ℹ️ 開場白是你改過的，沒有重寫");
    assert!(OpenerOutcome::Rejected("x".into()).note().unwrap().starts_with("⚠️ 開場白沒寫成"));
    assert!(!OpenerOutcome::Saved("x".into()).is_warning());
}

/// 真實資料 e2e（P50 驗證）：只寫進正式資料的「複本」，真的呼叫 Claude。
/// `P50_DIR=… cargo test --lib e2e_real_products_opener -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn e2e_real_products_opener() {
    use crate::translate::cli::Launcher;
    let dir = std::path::PathBuf::from(std::env::var("P50_DIR").expect("P50_DIR"));
    let db = dir.join("products.db");
    let forbidden = crate::xpost::config::XPostConfig::load_or_create(&dir).unwrap().forbidden_words;
    let claude = std::env::var("CLAUDE_BIN").unwrap_or_else(|_| format!("{}/.local/bin/claude", std::env::var("HOME").unwrap()));
    let config = CliConfig {
        launcher: Launcher::Direct { program: claude.into() },
        timeout: std::time::Duration::from_secs(180),
        tmp_root: dir.join("translate_tmp"),
        ..CliConfig::wsl_default()
    };
    for asin in ["B07WPDDKGT", "B0HFJBNHFL", "B0G2HHNF2D", "B0DGLNL2H1"] {
        let key = format!("https://www.amazon.co.jp/dp/{asin}");
        let input = load_input(&crate::db::open_db(&db).unwrap(), &key).unwrap();
        let out = generate_opener(&db, &config, &key, &forbidden, true).await.unwrap();
        println!("===== {asin}\n--- 標題：{}\n--- 特色：\n{}\n--- 規格：\n{}\n--- 結果：{out:?}", input.title_zh, input.features, input.specs);
        if let OpenerOutcome::Saved(t) = &out {
            println!("--- 字數 {}", t.chars().filter(|c| *c != '\n').count());
        }
        assert!(matches!(out, OpenerOutcome::Saved(_)), "{asin} 沒寫成：{out:?}");
    }
}
