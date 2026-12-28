//! S4 裁示 7：背景工作在視窗開始收訊息前就送出「已連接 Chrome」時，訊息會丟失。
//! 這裡記住最後一次的連線結果，介面開始收訊息後再主動查一次。

use serde_json::{json, Value};
use std::sync::Mutex;

/// 最後一次 9222 Chrome 連線結果（還沒連完時是 None）
#[derive(Default)]
pub struct ChromeLink(Mutex<Option<(bool, String)>>);

impl ChromeLink {
    /// 記住這次的連線結果（之後的結果蓋掉之前的）
    pub fn remember(&self, ok: bool, text: &str) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some((ok, text.to_owned()));
        }
    }

    /// 給介面的訊息，與背景事件的 connected 格式相同；還沒連完回 None
    pub fn payload(&self) -> Option<Value> {
        let slot = self.0.lock().ok()?;
        slot.as_ref().map(|(ok, text)| json!({ "type": "connected", "ok": ok, "text": text }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn none_until_connect_finishes() {
        assert_eq!(ChromeLink::default().payload(), None);
    }

    #[test]
    fn payload_matches_connected_event_and_keeps_latest() {
        let link = ChromeLink::default();
        link.remember(false, "🔴 未連接");
        link.remember(true, "🟢 已連接");
        assert_eq!(link.payload(), Some(json!({ "type": "connected", "ok": true, "text": "🟢 已連接" })));
    }
}
