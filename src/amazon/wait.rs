//! 等 Amazon 商品頁載入的判斷規則（規格裁示 22，2026-12-08）。
//! 使用者：「讀取時限應彈性延長等待，不要一再時限內取消又再度向 amazon.co.jp 反覆讀取」。
//! - 有進度（DOM 變大或資源數增加）就一直等；完全沒進度累計 `STALL_LIMIT`（90 秒）才暫停。
//! - 看到驗證碼頁立刻暫停。
//! - 看到 Amazon 的「找不到頁面」立刻停下來回報錯誤（使用者裁示 33：「不要盲目等下去」；判斷依據見 PROBE_JS，裁示 35）。
//! - 暫停時分頁保留，由使用者選「再等一下」（同一分頁繼續等，不重新請求）或「放棄」。
//!
//! 與時間有關的判斷都傳入 `Instant`，方便單元測試。

use std::time::{Duration, Instant};

/// 完全沒進度多久才暫停（使用者裁示：最多 90 秒）
pub const STALL_LIMIT: Duration = Duration::from_secs(90);
/// 狀態列多久更新一次等待秒數
pub const STATUS_EVERY: Duration = Duration::from_secs(5);

/// 一次輪詢頁面讀到的狀態
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probe {
    pub has_title: bool,
    pub captcha: bool,
    /// Amazon 的「找不到頁面」錯誤頁
    pub not_found: bool,
    pub dom_len: usize,
    pub res_count: usize,
}

impl Probe {
    /// 進度分數：DOM 長度與載入資源數都算
    fn score(&self) -> usize {
        self.dom_len / 512 + self.res_count * 10
    }
}

/// 為什麼暫停
#[derive(Debug, Clone, PartialEq)]
pub enum PauseReason {
    Captcha,
    Stalled { waited: Duration },
}

impl PauseReason {
    /// 畫面上的說明
    pub fn message(&self) -> String {
        match self {
            PauseReason::Captcha => "Amazon 顯示驗證碼頁：請到 Chrome 那個分頁完成驗證，再按「⏳ 再等一下」".to_owned(),
            PauseReason::Stalled { waited } => format!(
                "頁面已 {} 秒沒有新進度（分頁保留中）：可以到 Chrome 看看，按「⏳ 再等一下」繼續等同一個分頁，或「放棄」",
                waited.as_secs()
            ),
        }
    }
}

/// 判斷結果
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Ready,
    /// 商品不存在：立刻停下來回報錯誤
    NotFound,
    Pause(PauseReason),
    Keep,
}

/// 找不到商品時回報的錯誤
pub const NOT_FOUND_MESSAGE: &str = "這個網址在 Amazon 找不到商品（Amazon 顯示「找不到頁面」），請確認網址是否正確或商品已下架";

/// 一輪等待的狀態（「再等一下」時重新建立，沒進度的計時歸零）
#[derive(Debug, Clone)]
pub struct WaitState {
    started: Instant,
    last_progress_at: Instant,
    last_score: usize,
}

impl WaitState {
    pub fn new(now: Instant) -> Self {
        Self { started: now, last_progress_at: now, last_score: 0 }
    }

    /// 已等了多久
    pub fn elapsed(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.started)
    }

    /// 多久沒進度
    pub fn idle(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.last_progress_at)
    }

    /// 讀到一次頁面狀態（`None`＝這次讀不到，例如頁面還在跳轉）
    pub fn judge(&mut self, probe: Option<Probe>, now: Instant) -> Verdict {
        if let Some(p) = probe {
            if p.has_title {
                return Verdict::Ready;
            }
            if p.captcha {
                return Verdict::Pause(PauseReason::Captcha);
            }
            if p.not_found {
                return Verdict::NotFound;
            }
            if p.score() > self.last_score {
                self.last_score = p.score();
                self.last_progress_at = now;
            }
        }
        let idle = self.idle(now);
        if idle >= STALL_LIMIT {
            return Verdict::Pause(PauseReason::Stalled { waited: idle });
        }
        Verdict::Keep
    }

    /// 等待中的狀態列文字
    pub fn status(&self, now: Instant) -> String {
        format!(
            "⏳ 正在載入 Amazon 商品頁（已 {} 秒；{} 秒沒有新進度，滿 {} 秒才暫停）...",
            self.elapsed(now).as_secs(),
            self.idle(now).as_secs(),
            STALL_LIMIT.as_secs()
        )
    }
}

/// 頁面狀態探測腳本：只讀 DOM（不呼叫 Amazon 內部 API）
pub const PROBE_JS: &str = r#"
(() => {
    const hasTitle = Boolean(document.getElementById('productTitle'));
    const captcha = Boolean(document.querySelector('form[action*="validateCaptcha"], #captchacharacters'));
    // 「找不到頁面」：只認 2026-12-08 實機讀到的錯誤頁內容（使用者提供原文，裁示 35）：
    // 頁面文字有「入力されたウェブアドレスは当社サイトの有効なページではない」，或標題正好是「ページが見つかりません」。
    // 狗狗連結、錯誤圖網址、英文字樣實機都沒命中，已拿掉（太寬，商品頁載到一半可能誤判）。
    const text = document.body ? document.body.innerText : '';
    const notFound = !hasTitle && (text.includes('入力されたウェブアドレスは当社サイトの有効なページではない')
        || document.title.trim() === 'ページが見つかりません');
    const domLen = document.body ? document.body.innerHTML.length : 0;
    const resCount = performance.getEntriesByType('resource').length;
    return JSON.stringify({ hasTitle, captcha, notFound, domLen, resCount });
})()
"#;

/// 解析探測腳本的回傳
pub fn parse_probe(raw: &str) -> Option<Probe> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    Some(Probe {
        has_title: v["hasTitle"].as_bool()?,
        captcha: v["captcha"].as_bool().unwrap_or(false),
        not_found: v["notFound"].as_bool().unwrap_or(false),
        dom_len: v["domLen"].as_u64().unwrap_or(0) as usize,
        res_count: v["resCount"].as_u64().unwrap_or(0) as usize,
    })
}

#[cfg(test)]
#[path = "wait_tests.rs"]
mod tests;
