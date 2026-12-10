use super::*;

const T: Option<TranslateJob> = Some(TranslateJob::Text);
const I: Option<TranslateJob> = Some(TranslateJob::Images);

fn p(stored: usize, translated: usize) -> ImageProgress {
    ImageProgress { stored, translated }
}

#[test]
fn text_button_has_three_states_with_distinct_colors() {
    let todo = text_look(None, false);
    let running = text_look(T, false);
    let done = text_look(None, true);
    assert_eq!(todo.label, "🌐 翻譯文字");
    assert_eq!(running.label, "⏳ 文字翻譯中");
    assert_eq!(done.label, "✅ 文字已翻譯（重翻）");
    assert_ne!(todo.rgb, running.rgb);
    assert_ne!(running.rgb, done.rgb);
    assert_ne!(todo.rgb, done.rgb);
}

#[test]
fn image_button_has_three_states_with_distinct_colors() {
    let todo = image_look(None, p(0, 0), 17);
    let running = image_look(I, p(17, 8), 17);
    let done = image_look(None, p(17, 17), 17);
    assert_eq!(todo.label, "🖼 翻譯圖片（17 張）");
    assert_eq!(running.label, "⏳ 圖片翻譯中");
    assert_eq!(done.label, "✅ 圖片已翻譯（重翻）");
    assert_ne!(todo.rgb, running.rgb);
    assert_ne!(running.rgb, done.rgb);
    assert_ne!(todo.rgb, done.rgb);
}

#[test]
fn only_the_running_job_shows_running() {
    // 圖片翻譯中：文字顯示自己的狀態（已翻譯），不是「翻譯中」
    assert_eq!(text_look(I, true).label, "✅ 文字已翻譯（重翻）");
    assert_eq!(text_look(I, false).label, "🌐 翻譯文字");
    // 文字翻譯中：圖片顯示自己的狀態
    assert_eq!(image_look(T, p(5, 0), 5).label, "🖼 翻譯圖片（5 張）");
    assert_eq!(image_look(T, p(5, 5), 5).label, "✅ 圖片已翻譯（重翻）");
}

#[test]
fn partly_translated_images_count_as_todo_with_remaining() {
    let look = image_look(None, p(17, 10), 17);
    assert_eq!(look.label, "🖼 翻譯圖片（剩 7 / 17 張）");
    assert_eq!(look.rgb, IMAGE_TODO_RGB);
}

#[test]
fn no_stored_image_is_not_done() {
    assert!(!p(0, 0).all_done());
    assert_eq!(image_look(None, p(0, 0), 3).rgb, IMAGE_TODO_RGB);
}

#[test]
fn review_button_color_differs_from_done() {
    assert_ne!(REVIEW_RGB, DONE_RGB);
}

#[test]
fn running_hint_names_the_other_job() {
    assert_eq!(running_hint(T), Some("文字翻譯中，翻完才能按"));
    assert_eq!(running_hint(I), Some("圖片翻譯中，翻完才能按"));
    assert_eq!(running_hint(None), None);
}
