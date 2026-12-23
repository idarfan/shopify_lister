//! 名稱的文字種類（P1 決定 1）：漢字、英文、假名、混合；比對用的正規化（決定 2）。

/// 一段名稱的文字種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    /// 有漢字、沒有假名（可夾英數字）
    Kanji,
    /// 有英文字母、沒有漢字和假名
    Latin,
    /// 只有假名（可夾數字、符號）
    Kana,
    /// 假名和漢字或英文混在一起（例：`山田のキッチン`）：需要使用者確認
    Mixed,
    /// 沒有文字（只有數字或符號）
    Other,
}

pub fn is_kanji(c: char) -> bool {
    matches!(c, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '\u{F900}'..='\u{FAFF}' | '々' | '〆')
}

pub fn is_kana(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{309F}' | '\u{30A0}'..='\u{30FF}' | '\u{FF66}'..='\u{FF9F}')
}

pub fn is_latin(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, 'Ａ'..='Ｚ' | 'ａ'..='ｚ')
}

pub fn classify(text: &str) -> Script {
    let kanji = text.chars().any(is_kanji);
    let kana = text.chars().any(is_kana);
    let latin = text.chars().any(is_latin);
    match (kanji, kana, latin) {
        (_, true, true) | (true, true, _) => Script::Mixed,
        (true, false, _) => Script::Kanji,
        (false, true, false) => Script::Kana,
        (false, false, true) => Script::Latin,
        (false, false, false) => Script::Other,
    }
}

pub fn has_kana(text: &str) -> bool {
    text.chars().any(is_kana)
}

/// 全形英數符號轉半形、全形空白轉半形
pub fn to_halfwidth(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '\u{3000}' => ' ',
            _ => c,
        })
        .collect()
}

/// 比對用（決定 2）：全形轉半形、去前後空白、連續空白當一個、不分大小寫
pub fn compare_key(text: &str) -> String {
    to_halfwidth(text).split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_names() {
        assert_eq!(classify("三菱電機"), Script::Kanji);
        assert_eq!(classify("晃祐堂"), Script::Kanji);
        assert_eq!(classify("MITSUBISHI ELECTRIC"), Script::Latin);
        assert_eq!(classify("ＫＡＧＯＭＥ"), Script::Latin, "全形英文也算英文");
        assert_eq!(classify("ぎんやんま"), Script::Kana);
        assert_eq!(classify("キャプテンスタッグ"), Script::Kana);
        assert_eq!(classify("ｶｺﾞﾒ"), Script::Kana, "半形片假名");
        assert_eq!(classify("山田のキッチン"), Script::Mixed);
        assert_eq!(classify("三菱ケミカル・クリンスイ"), Script::Mixed);
        assert_eq!(classify("LION電動アシストブラシ"), Script::Mixed);
        assert_eq!(classify("123-45"), Script::Other);
        assert_eq!(classify("可果美"), Script::Kanji);
    }

    #[test]
    fn compare_key_normalizes_width_case_space() {
        assert_eq!(compare_key(" ＢＡＳＴＩＯＮ "), "bastion");
        assert_eq!(compare_key("CL-9301C"), compare_key("ｃｌ－９３０１ｃ"));
        assert_eq!(compare_key("A\u{3000} B"), "a b");
    }
}
