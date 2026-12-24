use super::*;

#[test]
fn configured_path_is_used_as_is() {
    assert_eq!(claude_from(r#"{"claude_path": " /home/someone/.local/bin/claude "}"#), "/home/someone/.local/bin/claude");
}

#[test]
fn blank_missing_or_broken_config_falls_back_to_claude_on_path() {
    for json in [r#"{"claude_path": ""}"#, "{}", "not json"] {
        assert_eq!(claude_from(json), FALLBACK_CLAUDE, "{json}");
    }
}

#[test]
fn missing_file_writes_a_blank_template() {
    let dir = std::env::temp_dir().join(format!("claude_cfg_{}", crate::test_dirs::run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let _ = std::fs::remove_file(dir.join(TRANSLATE_CONFIG_FILE));
    assert_eq!(claude_in(&dir), FALLBACK_CLAUDE);
    let written: TranslateConfig = serde_json::from_str(&std::fs::read_to_string(dir.join(TRANSLATE_CONFIG_FILE)).unwrap()).unwrap();
    assert_eq!(written, TranslateConfig::default());
    std::fs::write(dir.join(TRANSLATE_CONFIG_FILE), r#"{"claude_path": "/opt/claude"}"#).unwrap();
    assert_eq!(claude_in(&dir), "/opt/claude");
    let _ = std::fs::remove_dir_all(&dir);
}
