use super::*;
use crate::retext::ocr::OcrWord;
use crate::retext::Rect;
use crate::translate::image_retext::resolve;

/// B0DGLNL2H1 圖 3 第一排的實際 Windows OCR 結果
fn title_line() -> OcrLine {
    let w = |t: &str, x0, y0, x1, y1| OcrWord { t: t.into(), x0, y0, x1, y1 };
    OcrLine {
        id: 1,
        words: vec![
            w("母", 110, 128, 179, 195),
            w("の", 186, 135, 249, 188),
            w("日", 264, 128, 316, 194),
            w("ギ", 334, 125, 398, 192),
            w("フ", 408, 135, 464, 188),
            w("ト", 497, 130, 533, 191),
            w("ラ", 555, 130, 607, 192),
            w("ッ", 630, 144, 678, 190),
            w("ピ", 704, 128, 763, 187),
            w("ン", 772, 134, 829, 186),
            w("グ", 844, 124, 909, 191),
        ],
    }
}

fn block(role: &str, ja: &str, zh: &str, from: usize, to: usize) -> ImageBlock {
    serde_json::from_value(serde_json::json!({
        "role": role, "ja": ja, "zh": zh,
        "lines": [{"line": 1, "from": from, "to": to}],
        "align": "justify", "face": "sans", "bold": true
    }))
    .unwrap()
}

fn resolved(blocks: &[ImageBlock], lines: &[OcrLine]) -> Vec<Option<BlockStyle>> {
    blocks.iter().map(|b| resolve(b, lines).unwrap()).collect()
}

#[test]
fn colour_split_title_becomes_one_run_with_ocr_boxes() {
    // Claude 把「母の日」只指到「の」（第 1 個字），也就是當初存下 186～249 那個框的情況
    let blocks = vec![block("標題", "母の日", "母親節", 1, 1), block("標題", "ギフト", "禮品", 3, 5), block("標題", "ラッピング", "包裝", 6, 10)];
    let lines = vec![title_line()];
    let out = link(&blocks, resolved(&blocks, &lines), &lines);
    let boxes: Vec<Rect> = out.iter().map(|s| s.as_ref().unwrap().boxes[0]).collect();
    assert_eq!(boxes[0], Rect { x0: 110, y0: 128, x1: 316, y1: 195 }, "母の日 三個字都框到");
    assert_eq!((boxes[1].x0, boxes[1].x1), (334, 533));
    assert_eq!((boxes[2].x0, boxes[2].x1), (555, 909));
    assert!(out.iter().all(|s| s.as_ref().unwrap().run == Some(0)));
}

#[test]
fn parts_that_do_not_match_the_line_still_join_when_adjacent() {
    // 原文與 OCR 對不上（セール 不在行裡）但框同列緊接：仍合成一行排，
    // 段界才不會重疊（混色大標實例）；框沿用 resolve 的，不重算
    let blocks = vec![block("標題", "母の日", "母親節", 0, 2), block("標題", "セール", "特賣", 3, 5)];
    let lines = vec![title_line()];
    let out = link(&blocks, resolved(&blocks, &lines), &lines);
    assert!(out.iter().all(|s| s.as_ref().unwrap().run == Some(0)));
}

#[test]
fn non_heading_parts_link_but_single_part_does_not() {
    // 混色小行（特色）也要合成一行；單段不標 run
    let lines = vec![title_line()];
    let blocks = vec![block("特色", "母の日", "母親節", 0, 2), block("特色", "ギフト", "禮品", 3, 5)];
    assert!(link(&blocks, resolved(&blocks, &lines), &lines).iter().all(|s| s.as_ref().unwrap().run == Some(0)));
    let one = vec![block("標題", "母の日ギフトラッピング", "母親節禮品包裝", 0, 10)];
    assert!(link(&one, resolved(&one, &lines), &lines)[0].as_ref().unwrap().run.is_none());
}

#[test]
fn locate_finds_a_contiguous_substring() {
    assert_eq!(locate(&["ギフト", "ラッピング"], &title_line()), Some(vec![(3, 5), (6, 10)]));
    assert_eq!(locate(&["ギフト", "母"], &title_line()), None);
}
