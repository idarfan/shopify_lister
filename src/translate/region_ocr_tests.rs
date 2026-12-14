use super::*;
use crate::retext::ocr::OcrWord;

/// 數字字框比漢字高（大小字混排的規格列）
fn line(id: u32, words: &[&str]) -> OcrLine {
    let words = words
        .iter()
        .enumerate()
        .map(|(k, t)| {
            let y0 = if t.chars().any(|c| c.is_ascii_digit()) { 0 } else { 10 };
            OcrWord { t: (*t).into(), x0: k as i32 * 30, y0, x1: k as i32 * 30 + 28, y1: 40 }
        })
        .collect();
    OcrLine { id, words }
}

fn region_block(ja: &str) -> ImageBlock {
    ImageBlock { role: "規格".into(), ja: ja.into(), zh: ja.into(), lines: vec![], align: None, face: None, bold: None, region: vec![0, 0, 400, 50], cells: vec![], region_ocr: false }
}

#[test]
fn picks_the_row_and_trims_the_neighbouring_column() {
    // 裁切到隔壁欄的「重」：頭尾不在原文裡的字去掉
    let found = vec![line(1, &["全", "長", "約", "220mm", "重"])];
    let (l, from, to) = pick(&found, "全長 約220mm", true).unwrap();
    assert_eq!((l.words.len(), from, to), (5, 0, 3));
}

#[test]
fn unrelated_text_is_not_picked() {
    assert_eq!(pick(&[line(1, &["使", "用"])], "全長約220mm", true), None);
}

#[test]
fn found_row_gets_a_new_line_id_and_every_tried_block_is_marked() {
    let lines = vec![line(1, &["見", "出"]), line(4, &["他"])];
    let raw = vec![region_block("容量"), region_block("全長220"), region_block("重量")];
    let rerun = vec![(1, vec![line(1, &["全", "長", "220"])]), (2, vec![])];
    let (lines, raw) = attach(&lines, &raw, &rerun);
    assert_eq!(lines.last().map(|l| l.id), Some(5), "新行號接在最大行號後");
    assert_eq!(raw[1].lines, vec![LineSpan { line: 5, from: 0, to: 2 }]);
    assert!(raw[1].region_ocr && raw[2].region_ocr && raw[2].lines.is_empty(), "沒找到也記著跑過");
    assert!(!raw[0].region_ocr && waiting(&raw[0], &lines).is_some(), "沒跑的不動");
    assert!(waiting(&raw[2], &lines).is_none(), "跑過的不再跑");
}

#[test]
fn stored_block_without_the_flag_still_reads() {
    let b: ImageBlock = serde_json::from_str(r#"{"role":"規格","ja":"全長","zh":"全長","region":[0,0,9,9]}"#).unwrap();
    assert!(!b.region_ocr);
    assert!(!serde_json::to_string(&b).unwrap().contains("region_ocr"), "沒跑過的不多存欄位");
}

#[test]
fn row_missing_a_character_is_not_used() {
    // 實例：B0HFJBNHFL 圖 8「10万本」重跑只讀到「0万本」，用了會漏擦「1」
    assert_eq!(pick(&[line(1, &["0", "万", "本"])], "10万本", true), None);
    // 標點、符號讀錯不算（「×」讀成「><」、全形冒號讀成半形）
    assert!(pick(&[line(1, &["約", "5", "cm", "><", "高", ":"])], "約5cm × 高：", true).is_some());
}

#[test]
fn same_size_row_keeps_the_rough_region() {
    // 實例：B0HFJBNHFL 圖 13「緊急時の」字一樣大，改用 OCR 字框會擴到旁邊的盾牌圖示
    assert_eq!(pick(&[line(1, &["緊", "急", "時", "の"])], "緊急時の", true), None);
}

#[test]
fn misplaced_block_reruns_its_row_and_moves_to_the_found_words() {
    // 裁示 59 實例：B0HFJBNHFL 圖 9「万本」，Claude 指到麥穗、盾牌被讀成的「第〇」（第 56 行第 2～3 個字）
    let lines = vec![line(56, &["も", "10", "第", "〇"])];
    let block = ImageBlock { lines: vec![LineSpan { line: 56, from: 2, to: 3 }], region: vec![], ..region_block("万本") };
    assert_eq!(waiting(&block, &lines), Some(Rect { x0: 0, y0: 0, x1: 118, y1: 40 }), "裁整行");
    // 字一樣大也採用（不限大小字混排）
    let (out_lines, raw) = attach(&lines, std::slice::from_ref(&block), &[(0, vec![line(1, &["累", "10", "万", "本"])])]);
    assert_eq!(raw[0].lines, vec![LineSpan { line: 57, from: 2, to: 3 }]);
    assert!(raw[0].region_ocr && !unrelated(&raw[0], &out_lines));
    // 沒找到：維持原本的行（換字時保留日文），標成跑過
    let (_, raw) = attach(&lines, &[block], &[(0, vec![line(1, &["累", "計"])])]);
    assert_eq!(raw[0].lines, vec![LineSpan { line: 56, from: 2, to: 3 }]);
    assert!(raw[0].region_ocr && waiting(&raw[0], &lines).is_none());
}

#[test]
fn block_whose_words_match_is_not_rerun() {
    let lines = vec![line(56, &["10", "万", "本"])];
    let block = ImageBlock { lines: vec![LineSpan { line: 56, from: 1, to: 2 }], region: vec![], ..region_block("万本") };
    assert_eq!(waiting(&block, &lines), None);
}
