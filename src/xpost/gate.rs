//! 「填入 X 發文」的啟用條件、附圖候選與勾選、填入前檢查（P2；與介面分開，可單元測試）。
//! 使用者裁示（2026-12-07）：
//! - 用到的文字段（features、specs；有 description 也算）全部 approved 才能按。
//! - 推文放入圖片文字的「注意事項」後（裁示 38），有 image_text 也必須 approved（使用者選「擋下填入 X」）。
//! - 附圖只能用翻譯好的圖：上傳的翻譯圖優先，其次換字圖；原圖、以圖為主的圖不列入。

use super::template::Evaluation;
use crate::db::image_text_store::{StoredBlock, StoredImage};
use crate::db::translation_store::SectionRow;

/// 必須存在且 approved 的段落
const REQUIRED_SECTIONS: [(&str, &str); 2] = [("features", "商品特色"), ("specs", "商品規格")];
/// 有的話也必須 approved
const OPTIONAL_SECTIONS: [(&str, &str); 2] = [("description", "商品說明"), ("image_text", "圖片文字")];

/// 按鍵能不能按；不能按時回傳原因（滑鼠移上去顯示）
pub fn text_gate(sections: &[SectionRow]) -> Result<(), String> {
    let find = |name: &str| sections.iter().find(|s| s.section == name);
    let mut reasons = Vec::new();
    for (name, label) in REQUIRED_SECTIONS {
        match find(name) {
            None => reasons.push(format!("{}還沒有譯文", label)),
            Some(s) if s.status != "approved" => reasons.push(format!("{}還沒送出（目前 {}）", label, s.status)),
            Some(_) => {}
        }
    }
    for (name, label) in OPTIONAL_SECTIONS {
        if let Some(s) = find(name).filter(|s| s.status != "approved") {
            reasons.push(format!("{}還沒送出（目前 {}）", label, s.status));
        }
    }
    if reasons.is_empty() {
        Ok(())
    } else {
        Err(format!("要先在「翻譯審閱」送出：{}", reasons.join("、")))
    }
}

/// 按鍵的完整啟用條件：文字段全部 approved，而且至少有 1 張翻譯好的圖
pub fn button_gate(sections: &[SectionRow], candidates: &Candidates) -> Result<(), String> {
    text_gate(sections)?;
    if candidates.images.is_empty() {
        let mut reason = "沒有翻譯好的圖：先按「🖼 翻譯圖片」換字，或在審閱頁上傳翻譯好的圖（原圖不能附）".to_owned();
        for note in &candidates.stale_notes {
            reason.push('\n');
            reason.push_str(note);
        }
        return Err(reason);
    }
    Ok(())
}

/// 可以附的圖（依上架順序）
#[derive(Debug, Clone, PartialEq)]
pub struct PostImage {
    pub idx: i64,
    /// 相對於安裝目錄的路徑
    pub path: String,
    pub uploaded: bool,
}

/// 附圖候選與排除提醒
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Candidates {
    pub images: Vec<PostImage>,
    /// 因「圖上還是舊譯文」被排除的圖（使用者裁示 2026-12-07：排除並提醒）
    pub stale_notes: Vec<String>,
}

/// 翻譯好的圖：上傳的翻譯圖優先，其次換字圖；兩者都沒有的不列入。
/// 換字圖若有區塊改了譯文還沒重畫（圖上還是舊譯文），排除並列提醒；上傳的翻譯圖不受影響。
pub fn candidate_images(images: &[StoredImage], blocks: &[StoredBlock]) -> Candidates {
    let stale = |idx: i64| blocks.iter().any(|b| b.image_idx == idx && !b.keep_original && b.retext_stale());
    let mut out = Candidates::default();
    // 整張改用原圖的不列入（原圖不能附，裁示 43）
    for i in images.iter().filter(|i| !i.use_original) {
        match (&i.replacement_path, &i.retext_path) {
            (Some(p), _) => out.images.push(PostImage { idx: i.idx, path: p.clone(), uploaded: true }),
            (None, Some(_)) if stale(i.idx) => out
                .stale_notes
                .push(format!("圖 {} 還是舊譯文，沒有列入附圖；請先到「翻譯審閱」按這張圖的「🖼 重畫這張圖」", i.idx)),
            (None, Some(p)) => out.images.push(PostImage { idx: i.idx, path: p.clone(), uploaded: false }),
            (None, None) => {}
        }
    }
    out
}

/// 預設勾選：前 min(上限, 張數) 張
pub fn default_selection(count: usize, max: usize) -> Vec<bool> {
    (0..count).map(|i| i < max).collect()
}

/// 勾選／取消第 i 張；勾到超過上限時擋下並回傳原因，勾選不變
pub fn toggle(selection: &[bool], i: usize, max: usize) -> Result<Vec<bool>, String> {
    let mut next = selection.to_vec();
    let Some(slot) = next.get_mut(i) else {
        return Err("沒有這張圖".to_owned());
    };
    if !*slot && selection.iter().filter(|s| **s).count() >= max {
        return Err(format!("最多附 {} 張圖，請先取消其他圖", max));
    }
    *slot = !*slot;
    Ok(next)
}

/// 售價不是數字時的擋下原因（使用者裁示 19）
pub const PRICE_INVALID: &str = "售價只能填數字（例：2397）；私訊報價的商品請留空";

/// 「填入 X 分頁」前的檢查：全部原因列出（空＝可以填入）
pub fn fill_blockers(eval: &Evaluation, selected: usize) -> Vec<String> {
    let mut out: Vec<String> = eval.missing.iter().map(|m| format!("{}還沒填", m)).collect();
    if eval.price_invalid {
        out.push(PRICE_INVALID.to_owned());
    }
    if eval.over_limit() {
        out.push(format!("字數 {} 超過上限 {}", eval.weighted, eval.limit));
    }
    out.extend(eval.problems.iter().map(|p| p.message()));
    if selected == 0 {
        out.push("至少要勾 1 張圖".to_owned());
    }
    out
}
