//! 翻譯審閱頁的文案與小判斷（v0.9.0 換 Tauri 時從 egui 審閱頁搬出，文字不變）：
//! 狀態徽章、警告訊息、問題分頁標籤、區塊收合標題、單張重翻確認文案。

/// 段落狀態徽章文字（顏色由前端依 status 決定）
pub fn status_badge(status: &str) -> &'static str {
    match status {
        "approved" => "✅ 已送出",
        "failed" => "❌ 有問題，不能送出",
        "pending" => "⏸ 尚未翻譯",
        _ => "📝 待審",
    }
}

/// warnings_json 裡的訊息
pub fn warning_messages(json: Option<&str>) -> Vec<String> {
    let parsed: Vec<serde_json::Value> = json.and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default();
    parsed.iter().filter_map(|v| v.get("message")?.as_str().map(str::to_owned)).collect()
}

/// 沒有問題、只有提醒時，送出鍵旁的提示；有問題時已有「見「❌ 問題」分頁」，不重複
pub fn reminder_note(issues: usize, reminders: usize) -> Option<String> {
    (issues == 0 && reminders > 0).then(|| format!("⚠️ 有 {} 則提醒（不擋送出），見「⚠️ 提醒」分頁", reminders))
}

/// 問題分頁的標籤：有問題標 ❌、只有提醒標 ⚠️
pub fn problems_tab_label(issues: usize, reminders: usize) -> String {
    match (issues, reminders) {
        (0, 0) => "✅ 問題（0）".to_owned(),
        (0, r) => format!("⚠️ 提醒（{}）", r),
        (n, 0) => format!("❌ 問題（{}）", n),
        (n, r) => format!("❌ 問題（{}）　⚠️ 提醒 {}", n, r),
    }
}

/// 圖片區塊收合標題：段數與狀態
pub fn blocks_title(count: usize, problems: usize) -> String {
    if problems == 0 {
        format!("原文 ↔ 譯文對照（{} 段，全部沒問題）", count)
    } else {
        format!("原文 ↔ 譯文對照（{} 段，❌ {} 段有問題）", count, problems)
    }
}

/// 「🔁 重翻這張」確認視窗的說明（裁示 55）
pub fn confirm_lines(idx: i64) -> [String; 2] {
    [
        format!("只重翻圖 {idx}（呼叫 Claude 一次，約 12 秒，會用到 Claude 額度）；其他圖不動。"),
        "這張圖的譯文修改、確認、取消（用原圖）與「併入說明」勾選會被新的翻譯覆蓋；已上傳的翻譯圖保留。".to_owned(),
    ]
}

#[cfg(test)]
#[path = "review_notes_tests.rs"]
mod tests;

#[cfg(test)]
mod problems_tab_tests {
    use super::{problems_tab_label, reminder_note};

    #[test]
    fn problems_tab_label_shows_counts() {
        assert_eq!(problems_tab_label(0, 0), "✅ 問題（0）");
        assert_eq!(problems_tab_label(8, 0), "❌ 問題（8）");
        assert_eq!(problems_tab_label(0, 3), "⚠️ 提醒（3）");
        assert_eq!(problems_tab_label(8, 3), "❌ 問題（8）　⚠️ 提醒 3");
    }

    #[test]
    fn reminder_note_only_when_reminders_without_issues() {
        assert_eq!(reminder_note(0, 2).as_deref(), Some("⚠️ 有 2 則提醒（不擋送出），見「⚠️ 提醒」分頁"));
        assert_eq!(reminder_note(3, 2), None);
        assert_eq!(reminder_note(0, 0), None);
    }

    #[test]
    fn collapsed_title_shows_count_and_problems() {
        assert_eq!(super::blocks_title(3, 0), "原文 ↔ 譯文對照（3 段，全部沒問題）");
        assert_eq!(super::blocks_title(3, 1), "原文 ↔ 譯文對照（3 段，❌ 1 段有問題）");
    }
}
