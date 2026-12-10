//! 翻譯按鈕三態（x-post-spec 裁示 40）：未翻譯／翻譯中／已翻譯，各用不同底色。
//! 「翻譯中」只標在正在跑的那顆；另一顆顯示自己的狀態但鎖住。已翻譯仍可按，按了是重翻。

/// 目前背景在跑哪一種翻譯
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TranslateJob {
    Text,
    Images,
}

/// 這次圖片清單的翻譯進度（只算有存到本機的圖，同「翻譯圖片」整批重翻的判斷）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct ImageProgress {
    pub stored: usize,
    pub translated: usize,
}

impl ImageProgress {
    pub fn all_done(&self) -> bool {
        self.stored > 0 && self.translated == self.stored
    }
}

/// 按鈕的字與底色
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ButtonLook {
    pub label: String,
    pub rgb: (u8, u8, u8),
}

pub(super) const TEXT_TODO_RGB: (u8, u8, u8) = (37, 99, 235);
pub(super) const IMAGE_TODO_RGB: (u8, u8, u8) = (124, 58, 237);
pub(super) const RUNNING_RGB: (u8, u8, u8) = (234, 88, 12);
pub(super) const DONE_RGB: (u8, u8, u8) = (22, 101, 52);
/// 「前往翻譯審閱」原本是亮綠，跟「已翻譯」深綠太像，改藍綠（裁示 40）
pub(super) const REVIEW_RGB: (u8, u8, u8) = (15, 118, 110);

pub(super) fn text_look(running: Option<TranslateJob>, done: bool) -> ButtonLook {
    if running == Some(TranslateJob::Text) {
        ButtonLook { label: "⏳ 文字翻譯中".into(), rgb: RUNNING_RGB }
    } else if done {
        ButtonLook { label: "✅ 文字已翻譯（重翻）".into(), rgb: DONE_RGB }
    } else {
        ButtonLook { label: "🌐 翻譯文字".into(), rgb: TEXT_TODO_RGB }
    }
}

/// `total`：編輯器目前的圖片張數
pub(super) fn image_look(running: Option<TranslateJob>, progress: ImageProgress, total: usize) -> ButtonLook {
    if running == Some(TranslateJob::Images) {
        ButtonLook { label: "⏳ 圖片翻譯中".into(), rgb: RUNNING_RGB }
    } else if progress.all_done() {
        ButtonLook { label: "✅ 圖片已翻譯（重翻）".into(), rgb: DONE_RGB }
    } else if progress.translated > 0 {
        let left = progress.stored - progress.translated;
        ButtonLook { label: format!("🖼 翻譯圖片（剩 {} / {} 張）", left, progress.stored), rgb: IMAGE_TODO_RGB }
    } else {
        ButtonLook { label: format!("🖼 翻譯圖片（{} 張）", total), rgb: IMAGE_TODO_RGB }
    }
}

/// 另一顆在翻時，滑鼠移上去說明為什麼不能按
pub(super) fn running_hint(running: Option<TranslateJob>) -> Option<&'static str> {
    match running {
        Some(TranslateJob::Text) => Some("文字翻譯中，翻完才能按"),
        Some(TranslateJob::Images) => Some("圖片翻譯中，翻完才能按"),
        None => None,
    }
}

#[cfg(test)]
#[path = "translate_state_tests.rs"]
mod tests;
