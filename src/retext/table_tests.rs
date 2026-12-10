use super::*;
use crate::retext::ocr::OcrWord;

fn line(id: u32, t: &str, x0: i32, y0: i32, x1: i32, y1: i32) -> OcrLine {
    OcrLine { id, words: vec![OcrWord { t: t.into(), x0, y0, x1, y1 }] }
}

fn r(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    Rect { x0, y0, x1, y1 }
}

/// 實例（第 2 張第一個表）的 OCR：名稱欄漏了「脂質」整格；數字「67kcal」讀成「67k(」；下面是表外的註記與別的表
fn kagome_table() -> Vec<OcrLine> {
    vec![
        line(43, "栄養成分表示", 748, 90, 838, 103),
        line(44, "(1袋/160g当たり)", 728, 104, 856, 118),
        line(45, "エネルギー", 716, 124, 790, 137),
        line(46, "たんぱく", 716, 138, 773, 152),
        line(47, "水化物", 736, 169, 791, 183),
        line(48, "糖質", 732, 184, 791, 198),
        line(49, "食物感", 732, 199, 776, 213),
        line(50, "食塩相当量", 715, 214, 791, 228),
        line(51, "カリウム", 716, 230, 791, 243),
        line(52, "67k(", 822, 124, 856, 137),
        line(53, "23g", 839, 139, 869, 153),
        line(54, "1.4g", 840, 154, 869, 168),
        line(55, "12.3g", 832, 169, 869, 183),
        line(56, "10.2g", 832, 184, 869, 198),
        line(57, "21g", 840, 199, 869, 213),
        line(58, "0.9g", 839, 214, 869, 228),
        line(59, "330mg", 821, 229, 869, 243),
        line(60, "・数価は分析による推定値です", 708, 249, 879, 264),
        line(61, "栄養成分表示", 751, 318, 839, 331),
        line(62, "81kcal", 822, 352, 869, 364),
    ]
}

#[test]
fn rows_come_from_the_number_column_and_headers_from_above() {
    // Claude 給的表格範圍（大約）；10 格＝表頭 2＋名稱 8
    let cells = locate(&kagome_table(), &r(705, 85, 880, 247), 10).expect("找得到表格");
    assert_eq!(cells.len(), 10);
    assert!(cells[0].header && cells[1].header && !cells[2].header);
    assert_eq!(cells[0].rect, r(748, 90, 838, 103));
    assert_eq!(cells[2].rect, r(715, 124, 817, 137), "第一列：名稱欄從表格左緣到數字欄左緣");
    assert_eq!(cells[4].rect, r(715, 154, 817, 168), "OCR 漏掉的「脂質」那列也有位置");
    assert_eq!(cells[9].rect.y0, 229);
}

/// 實例（第 2 張第四個表，菇類湯）：8 列數字 OCR 只讀到 5 列、還讀錯（「9.」「08g」）
fn mushroom_table() -> Vec<OcrLine> {
    vec![
        line(95, "栄養成分表示", 751, 770, 839, 783),
        line(96, "(1袋/160g当たり)", 731, 786, 857, 800),
        line(103, "50k(", 825, 807, 857, 819),
        line(104, "9.", 841, 851, 853, 864),
        line(105, "7.68", 841, 866, 871, 879),
        line(106, "08g", 841, 896, 871, 909),
        line(107, "9901g", 831, 910, 871, 924),
        line(108, "カリウム", 716, 911, 791, 924),
    ]
}

#[test]
fn missing_number_rows_are_filled_by_row_pitch() {
    let cells = locate(&mushroom_table(), &r(705, 765, 880, 928), 10).expect("補齊漏讀的列");
    assert_eq!(cells.len(), 10);
    let ys: Vec<i32> = cells[2..].iter().map(|c| c.rect.y0).collect();
    assert_eq!(ys[0], 807);
    assert_eq!(ys[3], 851, "讀到的列放回原本的格位");
    assert_eq!(ys[7], 910);
    assert!((ys[1] - 822).abs() <= 1 && (ys[2] - 836).abs() <= 1, "漏掉的列照列距補：{ys:?}");
}

#[test]
fn cell_count_mismatch_or_no_table_gives_none() {
    assert_eq!(locate(&kagome_table(), &r(705, 85, 880, 247), 9), None, "Claude 列的格數對不上");
    assert_eq!(locate(&kagome_table(), &r(0, 0, 100, 100), 10), None, "範圍內沒有表格");
}
