use super::config::*;

fn temp_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("xpost_cfg_{}_{}", name, crate::test_dirs::run_id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn defaults_match_user_decisions() {
    let c = XPostConfig::default();
    assert_eq!(c.x_char_limit, 25_000);
    assert_eq!(c.x_max_images, 20);
    assert!(c.template.contains("#團購開始"));
    // 寄送方式、價格說明改由預覽按鍵產生，不在範本裡（使用者裁示 14、15）
    assert!(!c.template.contains("EZ WAY") && !c.template.contains("此價格"));
}

#[test]
fn missing_file_writes_defaults() {
    let d = temp_dir("missing");
    let c = XPostConfig::load_or_create(&d).unwrap();
    assert_eq!(c, XPostConfig::default());
    assert!(d.join(CONFIG_FILE).exists());
    assert_eq!(XPostConfig::load_or_create(&d).unwrap(), c, "讀回相同");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn partial_file_fills_defaults() {
    let d = temp_dir("partial");
    std::fs::write(d.join(CONFIG_FILE), r#"{"default_emoji":"🍲","x_max_images":4}"#).unwrap();
    let c = XPostConfig::load_or_create(&d).unwrap();
    assert_eq!((c.default_emoji.as_str(), c.x_max_images, c.x_char_limit), ("🍲", 4, 25_000));
    // 舊設定檔沒有 price_note_lines：用預設值，不必改檔
    assert_eq!(c.price_note_lines, ["此價格含稅含郵寄費用"]);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn invalid_file_is_an_error() {
    let d = temp_dir("invalid");
    std::fs::write(d.join(CONFIG_FILE), "{ not json").unwrap();
    assert!(XPostConfig::load_or_create(&d).is_err());
    std::fs::write(d.join(CONFIG_FILE), r#"{"x_char_limit":0}"#).unwrap();
    assert!(XPostConfig::load_or_create(&d).is_err());
    std::fs::remove_dir_all(&d).unwrap();
}

/// 裁示 37：沒改過的舊預設範本，讀取時換成新預設並寫回；其他欄位與自訂範本不動
#[test]
fn untouched_old_default_template_is_upgraded() {
    for (i, old) in OLD_DEFAULT_TEMPLATES.iter().enumerate() {
        let d = temp_dir(&format!("upgrade{i}"));
        let file = XPostConfig { template: (*old).to_owned(), default_emoji: "🍲".into(), ..XPostConfig::default() };
        std::fs::write(d.join(CONFIG_FILE), serde_json::to_string_pretty(&file).unwrap()).unwrap();
        let c = XPostConfig::load_or_create(&d).unwrap();
        assert_eq!((c.template.as_str(), c.default_emoji.as_str()), (DEFAULT_TEMPLATE, "🍲"));
        let saved: XPostConfig = serde_json::from_str(&std::fs::read_to_string(d.join(CONFIG_FILE)).unwrap()).unwrap();
        assert_eq!(saved, c, "寫回檔案");
        std::fs::remove_dir_all(&d).unwrap();
    }
    let d = temp_dir("custom");
    let custom = format!("{}\n自訂", OLD_DEFAULT_TEMPLATES[0]);
    std::fs::write(d.join(CONFIG_FILE), serde_json::json!({ "template": custom }).to_string()).unwrap();
    assert_eq!(XPostConfig::load_or_create(&d).unwrap().template, custom, "使用者改過的範本不動");
    std::fs::remove_dir_all(&d).unwrap();
}
