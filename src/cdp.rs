//! CDP 預檢：送出會用到 9222 Chrome 的工作前，先確認 Chrome 還連得上（全域規則「CDP 預檢」）。
//! 程式啟動時連過一次，但電腦睡眠／喚醒後連線可能已失效；只負責老實回報，不嘗試自動修復。

use std::time::Duration;

pub const CDP_VERSION_URL: &str = "http://127.0.0.1:9222/json/version";
const PRECHECK_TIMEOUT: Duration = Duration::from_secs(2);

pub const MSG_CDP_OFFLINE: &str = "CDP 未連線，請確認 Windows 端 Chrome 已以 `--remote-debugging-port=9222` 啟動。\
若電腦曾經睡眠/喚醒，這通常是 WSL2 的 `/mnt/c/` 掛載失效造成的，\
請在 Windows PowerShell 執行 `wsl --shutdown` 後等待 WSL2 重新啟動，再重試一次。";

/// 2 秒內向 `url` 要 CDP 版本資訊；連不上、逾時或非 2xx 都回傳固定的離線訊息
pub async fn precheck(url: &str) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(PRECHECK_TIMEOUT)
        .build()
        .map_err(|e| format!("{}（{}）", MSG_CDP_OFFLINE, e))?;
    match client.get(url).send().await {
        Ok(resp) if resp.status().is_success() => Ok(()),
        Ok(resp) => Err(format!("{}（HTTP {}）", MSG_CDP_OFFLINE, resp.status())),
        Err(e) => Err(format!("{}（{}）", MSG_CDP_OFFLINE, e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[tokio::test]
    async fn offline_cdp_is_rejected_quickly_with_fixed_message() {
        // port 9 (discard) 在本機沒有服務：連線被拒，應在 2 秒內回報
        let started = Instant::now();
        let err = precheck("http://127.0.0.1:9/json/version").await.unwrap_err();
        assert!(err.starts_with(MSG_CDP_OFFLINE), "{}", err);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[tokio::test]
    async fn non_success_status_is_rejected() {
        use crate::test_http::{serve, Route};
        let route = Route { status: 500, content_type: "text/plain", body: b"x".to_vec() };
        let server = serve([("/json/version", route)].into_iter().collect()).await;
        let err = precheck(&format!("{}/json/version", server.base_url)).await.unwrap_err();
        assert!(err.contains("HTTP 500"), "{}", err);
    }
}
