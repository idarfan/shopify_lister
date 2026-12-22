//! 填入 X 發文的設定檔（JSON，放在 products.db 同一個資料夾的 `x_post_config.json`）。
//! 沒有檔案時用預設值並寫出一份，使用者可以直接修改；缺的欄位用預設值補。

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const CONFIG_FILE: &str = "x_post_config.json";

/// 團購文定稿範本（x-post-button-reply.md 二、3）。
/// `{賣點}`＝前 3 點以「｜」相接；含 `{特色}` 的那一行每點商品特色（標題＋說明全文）重複一次；
/// 含 `{規格}` 的那一行每列規格重複一次；含 `{注意事項}` 的那一行每點注意事項（取自圖片文字翻譯）重複一次；
/// 特色、規格或注意事項是空的，那一行連同上面的標題行一起拿掉（裁示 37、38）；
/// `{適用情境}` 送出時仍空白就刪掉整行。
/// 「#團購開始」下面不放價格，留一行空白（裁示 39，使用者：「團購開始底下多了一個價格」）。
/// 價格說明（含稅等）與寄送方式改由預覽的 6 個按鍵產生，不寫在範本裡（使用者裁示 14、15）：
/// 價格說明放在最後一個含 `{台幣售價}` 的行底下；寄送行放在最後一行上面。
pub const DEFAULT_TEMPLATE: &str = "{開場白}

{emoji} {品名規格}｜團購預購
#團購開始

{賣點}
{適用情境}

📌 商品特色
・{特色}

🔆 {品名}｜售價: NT${台幣售價}

📐 商品規格
・{規格}

⚠️ 注意事項
・{注意事項}

✋ 要跟團的請在下方留言＋1";

/// 以前版本寫出的預設範本。設定檔的範本和其中一個完全相同（使用者沒改過）時，
/// 讀取時換成新預設並寫回檔案；使用者改過的範本不動（裁示 37）。
pub const OLD_DEFAULT_TEMPLATES: [&str; 3] = [
    // P6～v0.6.1：只有賣點摘要與沒有標題的規格列
    "{emoji} {品名規格}｜團購預購\n#團購開始\n{品名} NT${台幣售價}\n{賣點}\n{適用情境}\n\n🔆 {品名}｜售價: NT${台幣售價}\n\n・{規格}\n\n✋ 要跟團的請在下方留言＋1",
    // P5 以前：固定的價格說明與寄送行寫在範本裡
    "{emoji} {品名規格}｜團購預購\n#團購開始\n{品名} NT${台幣售價}\n此價格含稅含郵寄費用，價格遠低於國內通路售價\n{賣點}\n{適用情境}\n\n🔆 {品名}｜售價: NT${台幣售價}\n\n・{規格}\n\n📦 台灣國內採郵局寄送，請務必提供郵局收件地址\n📲 需以個人名義申報通關，你必須安裝並設定好 EZ WAY 易利委\n✋ 要跟團的請在下方留言＋1",
    // 裁示 37～v0.15.25：沒有 {開場白}（裁示 72 起最上面加開場白）；放最後，前兩筆的索引不變
    "{emoji} {品名規格}｜團購預購\n#團購開始\n\n{賣點}\n{適用情境}\n\n📌 商品特色\n・{特色}\n\n🔆 {品名}｜售價: NT${台幣售價}\n\n📐 商品規格\n・{規格}\n\n⚠️ 注意事項\n・{注意事項}\n\n✋ 要跟團的請在下方留言＋1",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct XPostConfig {
    /// 單則上限（加權字數；P0 實測 25,000）
    pub x_char_limit: usize,
    /// 單則最多附圖張數
    pub x_max_images: usize,
    /// 單張圖超過這個大小先壓縮（位元組；P0 實測 12MB PNG 也能上傳，使用者裁示保留壓縮、門檻放設定檔）
    pub x_image_max_bytes: u64,
    pub template: String,
    pub default_emoji: String,
    /// 賣點每點截成短句的上限（字）
    pub selling_point_max_chars: usize,
    /// 進貨來源、賣家名稱（出現就擋；不分大小寫）
    pub forbidden_words: Vec<String>,
    /// 範本裡含這些文字的行是舊的固定價格說明，渲染時拿掉，改由價格 3 鍵產生（使用者裁示 14）
    pub price_note_lines: Vec<String>,
}

impl Default for XPostConfig {
    fn default() -> Self {
        Self {
            x_char_limit: 25_000,
            x_max_images: 20,
            x_image_max_bytes: 20 * 1024 * 1024,
            template: DEFAULT_TEMPLATE.to_owned(),
            default_emoji: "🎉".to_owned(),
            selling_point_max_chars: 20,
            forbidden_words: [
                "Amazon", "アマゾン", "亞馬遜", "亞瑪遜", "樂天", "楽天", "Rakuten", "BicCamera",
                "ビックカメラ", "Yahoo", "メルカリ", "Mercari",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            price_note_lines: vec!["此價格含稅含郵寄費用".to_owned()],
        }
    }
}

impl XPostConfig {
    /// 讀設定檔；檔案不存在時寫出預設值並回傳預設值
    pub fn load_or_create(dir: &Path) -> Result<Self> {
        let path = dir.join(CONFIG_FILE);
        if !path.exists() {
            let config = Self::default();
            let json = serde_json::to_string_pretty(&config)?;
            std::fs::write(&path, json).with_context(|| format!("寫出 {} 失敗", path.display()))?;
            return Ok(config);
        }
        let text = std::fs::read_to_string(&path).with_context(|| format!("讀取 {} 失敗", path.display()))?;
        let config: Self = serde_json::from_str(&text).with_context(|| format!("{} 格式錯誤", path.display()))?;
        config.validate()?;
        if !OLD_DEFAULT_TEMPLATES.contains(&config.template.as_str()) {
            return Ok(config);
        }
        let upgraded = Self { template: DEFAULT_TEMPLATE.to_owned(), ..config };
        let json = serde_json::to_string_pretty(&upgraded)?;
        std::fs::write(&path, json).with_context(|| format!("更新 {} 的範本失敗", path.display()))?;
        Ok(upgraded)
    }

    fn validate(&self) -> Result<()> {
        anyhow::ensure!(self.x_char_limit > 0, "x_char_limit 必須大於 0");
        anyhow::ensure!(self.x_max_images > 0, "x_max_images 必須大於 0");
        anyhow::ensure!(!self.template.trim().is_empty(), "template 不能是空的");
        Ok(())
    }
}
