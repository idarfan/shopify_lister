//! claude 執行檔路徑設定（`translate_config.json`，跟 products.db 放在同一個資料夾，不進版控）。
//! 原本寫死在 `CliConfig::wsl_default` 裡，路徑含使用者帳號，別人下載也用不了；公開原始碼前改成設定檔（使用者裁示）。
//! `wsl.exe -e` 不經過 shell，`~`、`$HOME` 都不會展開，所以要填 WSL 裡的絕對路徑。
//! 沒有檔案時寫出範本；沒填就用 `claude`，靠 WSL 的 PATH 找。

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const TRANSLATE_CONFIG_FILE: &str = "translate_config.json";
/// 沒填路徑時的預設值
pub const FALLBACK_CLAUDE: &str = "claude";

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct TranslateConfig {
    /// WSL 裡 claude 的絕對路徑，例：/home/<使用者>/.local/bin/claude
    #[serde(default)]
    pub claude_path: String,
}

/// 設定檔內容 → claude 路徑；JSON 壞掉或沒填都用預設值
pub fn claude_from(json: &str) -> String {
    serde_json::from_str::<TranslateConfig>(json)
        .ok()
        .map(|c| c.claude_path.trim().to_owned())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| FALLBACK_CLAUDE.to_owned())
}

/// 讀 dir 底下的設定檔；沒有檔案就寫出空白範本（寫不出來不影響，照樣用預設值）
pub fn claude_in(dir: &Path) -> String {
    let path = dir.join(TRANSLATE_CONFIG_FILE);
    if !path.exists() {
        if let Ok(template) = serde_json::to_string_pretty(&TranslateConfig::default()) {
            let _ = std::fs::write(&path, template);
        }
    }
    std::fs::read_to_string(&path).map_or_else(|_| FALLBACK_CLAUDE.to_owned(), |json| claude_from(&json))
}

#[cfg(test)]
#[path = "claude_path_tests.rs"]
mod tests;
