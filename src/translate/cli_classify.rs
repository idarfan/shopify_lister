//! `claude -p --output-format json` 的回傳解析與錯誤分類（translation-spec P3）。
//! 判斷成敗看 `is_error`／`api_error_status`，不看 `subtype`（P0：錯誤時 subtype 仍是 "success"）。

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Auth,
    Quota,
    Offline,
    Mount,
    Timeout,
    Schema,
    Other,
}

impl ErrorKind {
    /// 只有逾時與 schema 錯誤重試（規格 P3）
    pub fn retryable(self) -> bool {
        matches!(self, ErrorKind::Timeout | ErrorKind::Schema)
    }

    /// 狀態列顯示的處理方式
    pub fn hint(self) -> &'static str {
        match self {
            ErrorKind::Auth => "Claude 未登入或登入已過期：請在 WSL 執行 claude，輸入 /login 重新登入",
            ErrorKind::Quota => "Claude Pro 使用額度不足：請稍後再試",
            ErrorKind::Offline => "無法連線到 Claude：連線恢復後會再翻譯",
            ErrorKind::Mount => "WSL 讀不到 /mnt/c/（電腦睡眠／喚醒後常見）：請在 Windows PowerShell 執行 wsl --shutdown，等 WSL 重新啟動後再試",
            ErrorKind::Timeout => "Claude 回應逾時",
            ErrorKind::Schema => "Claude 回傳的格式不符",
            ErrorKind::Other => "呼叫 Claude 失敗",
        }
    }
}

/// 成功時取出的內容：`structured_output`（有 --json-schema 時）優先，其次 `result`
#[derive(Debug, PartialEq)]
pub struct Payload {
    pub text: String,
    pub cost_usd: f64,
}

#[derive(Debug, Deserialize)]
struct Envelope {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    is_error: bool,
    api_error_status: Option<u16>,
    result: Option<String>,
    structured_output: Option<serde_json::Value>,
    total_cost_usd: Option<f64>,
}

const AUTH_MARKERS: [&str; 4] = ["Not logged in", "Failed to authenticate", "Please run /login", "OAuth access token"];
const QUOTA_MARKERS: [&str; 3] = ["out of usage credits", "usage limit", "rate limit"];
// 【未驗證】離線時的實際訊息未實測（P0 第 9 項），先比對常見的連線錯誤字樣
const OFFLINE_MARKERS: [&str; 8] = [
    "Connection error", "ECONNREFUSED", "ENOTFOUND", "EAI_AGAIN", "getaddrinfo", "fetch failed", "Unable to connect", "ETIMEDOUT",
];
// 【未驗證】睡眠／喚醒後 /mnt/c 失效的訊息（全域 CLAUDE.md 記錄的 Input/output error）
const MOUNT_MARKERS: [&str; 3] = ["Input/output error", "Cannot allocate memory", "chdir("];

fn contains_any(text: &str, markers: &[&str]) -> bool {
    markers.iter().any(|m| text.contains(m))
}

/// 從錯誤訊息判斷類型；`status` 是 api_error_status
fn kind_from_text(status: Option<u16>, text: &str) -> ErrorKind {
    match status {
        Some(401) => ErrorKind::Auth,
        Some(429) => ErrorKind::Quota,
        _ if contains_any(text, &AUTH_MARKERS) => ErrorKind::Auth,
        _ if contains_any(text, &QUOTA_MARKERS) => ErrorKind::Quota,
        _ if contains_any(text, &MOUNT_MARKERS) => ErrorKind::Mount,
        _ if contains_any(text, &OFFLINE_MARKERS) => ErrorKind::Offline,
        _ => ErrorKind::Other,
    }
}

fn shorten(text: &str) -> String {
    let text = text.trim();
    let short: String = text.chars().take(300).collect();
    if short.len() < text.len() { format!("{}…", short) } else { short }
}

/// 一次呼叫的結果分類；`stdout`／`stderr` 為程序輸出
pub fn classify(stdout: &str, stderr: &str) -> Result<Payload, (ErrorKind, String)> {
    let envelope: Envelope = match serde_json::from_str(stdout.trim()) {
        Ok(e) => e,
        Err(_) => {
            let text = format!("{}\n{}", stdout, stderr);
            return Err((kind_from_text(None, &text), shorten(&text)));
        }
    };
    if envelope.kind != "result" {
        return Err((ErrorKind::Other, format!("非預期的回傳類型：{}", envelope.kind)));
    }
    let result = envelope.result.unwrap_or_default();
    if envelope.is_error || envelope.api_error_status.is_some() {
        return Err((kind_from_text(envelope.api_error_status, &result), shorten(&result)));
    }
    let text = match envelope.structured_output {
        Some(value) => value.to_string(),
        None => result,
    };
    Ok(Payload { text, cost_usd: envelope.total_cost_usd.unwrap_or(0.0) })
}
