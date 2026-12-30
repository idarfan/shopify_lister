use super::*;

fn fill(img: &mut RgbaImage, r: Rect, c: [u8; 3]) {
    for y in r.y0..r.y1 {
        for x in r.x0..r.x1 {
            img.put_pixel(x as u32, y as u32, Rgba([c[0], c[1], c[2], 255]));
        }
    }
}

fn rect(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    Rect { x0, y0, x1, y1 }
}

const GREY: [u8; 3] = [235, 233, 236];
const PINK: [u8; 3] = [230, 166, 166];

/// 圖 17 的樣子：灰底上的粉紅底牌，底牌上白字；底牌只比字框大 4～13 像素
fn plate_image() -> RgbaImage {
    let mut img = RgbaImage::from_pixel(300, 300, Rgba([GREY[0], GREY[1], GREY[2], 255]));
    fill(&mut img, rect(109, 47, 274, 94), PINK);
    for x0 in [118, 150, 182, 214] {
        fill(&mut img, rect(x0, 58, x0 + 4, 82), [255, 255, 255]);
        fill(&mut img, rect(x0, 68, x0 + 22, 72), [255, 255, 255]);
    }
    img
}

#[test]
fn white_text_on_a_small_plate_keeps_the_plate() {
    let img = plate_image();
    let ocr = rect(113, 52, 261, 85);
    let mut mask = GrayImage::new(300, 300);
    let got = mark_text_sized(&img, &ocr, PAD, ocr.height(), &mut mask);
    assert_eq!(got.text_color, [255, 255, 255], "字色是白字，不是底牌");
    assert_eq!(got.background, PINK);
    assert_eq!(mask.get_pixel(240, 80).0[0], 0, "底牌（字以外）不可擦");
    assert_eq!(mask.get_pixel(120, 70).0[0], 255, "白字要擦");
}

#[test]
fn ordinary_text_still_uses_the_outer_ring() {
    let mut img = RgbaImage::from_pixel(300, 300, Rgba([GREY[0], GREY[1], GREY[2], 255]));
    fill(&mut img, rect(118, 58, 122, 82), [20, 20, 20]);
    fill(&mut img, rect(118, 68, 140, 72), [20, 20, 20]);
    let mut mask = GrayImage::new(300, 300);
    let got = mark_text_sized(&img, &rect(116, 56, 142, 84), PAD, 28, &mut mask);
    assert_eq!(got.background, GREY);
    assert_eq!(got.text_color, [20, 20, 20]);
}

#[test]
fn white_text_on_an_orange_band_keeps_the_band() {
    // 實例：圖11 橘色標籤帶「バックパックに装着」貼著照片，
    // 外圈取樣被照片污染時整條色帶被當筆畫擦掉；框內主色是橘色，應認定為底牌背景
    let mut img = RgbaImage::from_pixel(500, 200, Rgba([120, 140, 160, 255])); // 照片底
    fill(&mut img, rect(200, 60, 500, 110), [232, 116, 24]); // 橘標籤帶（延伸到圖邊）
    for x0 in [260, 310, 360, 410] {
        fill(&mut img, rect(x0, 72, x0 + 6, 98), [255, 255, 255]);
        fill(&mut img, rect(x0, 80, x0 + 34, 86), [255, 255, 255]);
    }
    let ocr = rect(255, 68, 455, 102);
    let mut mask = GrayImage::new(500, 200);
    let got = mark_text_sized(&img, &ocr, PAD, ocr.height(), &mut mask);
    assert_eq!(got.background, [232, 116, 24], "背景是橘色帶");
    assert_eq!(mask.get_pixel(480, 85).0[0], 0, "色帶（字以外）不可擦");
    assert_eq!(mask.get_pixel(263, 85).0[0], 255, "白字要擦");
}

#[test]
fn grey_antialiased_strokes_are_erased_not_smeared() {
    // 深底小字：筆畫核心白、邊緣灰（色差 60～120），Otsu 門檻定太高時灰筆畫留下來被修補抹糊
    let mut img = RgbaImage::from_pixel(400, 120, Rgba([8, 32, 24, 255]));
    for x0 in [40, 90, 140] {
        fill(&mut img, rect(x0, 40, x0 + 20, 80), [105, 108, 105]); // 灰筆畫
        fill(&mut img, rect(x0 + 6, 40, x0 + 12, 80), [245, 245, 240]); // 白核心
    }
    let mut mask = GrayImage::new(400, 120);
    mark_text_sized(&img, &rect(40, 40, 165, 80), PAD, 40, &mut mask);
    assert_eq!(mask.get_pixel(43, 60).0[0], 255, "灰筆畫要擦");
}

#[test]
fn red_brush_band_is_background_not_strokes() {
    // 實例：紅色筆刷帶「2026改良モデル」黃白字，深淺不一的紅底被當筆畫擦糊
    let mut img = RgbaImage::from_pixel(600, 200, Rgba([8, 28, 20, 255]));
    for y in 60..110 {
        for x in 40..560 {
            let c = if (x + y) % 3 == 0 {
                [165, 22, 18]
            } else if (x / 40) % 2 == 0 {
                [205, 32, 24]
            } else {
                [185, 26, 20]
            };
            img.put_pixel(x, y, Rgba([c[0], c[1], c[2], 255]));
        }
    }
    for x0 in [80, 130, 180] {
        fill(&mut img, rect(x0, 72, x0 + 8, 100), [250, 205, 40]); // 黃字 2026
    }
    for x0 in [260, 320, 380, 440] {
        fill(&mut img, rect(x0, 72, x0 + 8, 100), [250, 250, 248]); // 白字
        fill(&mut img, rect(x0, 82, x0 + 36, 88), [250, 250, 248]);
    }
    let ocr = rect(75, 68, 500, 104);
    let mut mask = GrayImage::new(600, 200);
    let got = mark_text_sized(&img, &ocr, PAD, ocr.height(), &mut mask);
    assert!(
        got.background[0] > 140 && got.background[1] < 70,
        "背景是紅色帶：{:?}",
        got.background
    );
    assert_eq!(mask.get_pixel(540, 85).0[0], 0, "色帶（字以外）不可擦");
    assert_eq!(mask.get_pixel(84, 85).0[0], 255, "黃字要擦");
    assert_eq!(mask.get_pixel(264, 85).0[0], 255, "白字要擦");
}

#[test]
fn gold_logo_below_big_title_is_kept() {
    // 實例：規格圖標題「產品規格」下方金色山形 logo 被擦糊
    use crate::retext::{erase, typeset::Align, Face, Group};
    let mut img = RgbaImage::from_pixel(700, 340, Rgba([6, 24, 18, 255]));
    for x0 in [60, 180, 300, 420] {
        fill(&mut img, rect(x0, 40, x0 + 20, 140), [248, 248, 246]);
        fill(&mut img, rect(x0, 80, x0 + 90, 102), [248, 248, 246]);
    }
    // 山形 logo：厚三角＋橫線，在標題正下方
    for y in 160..195 {
        let half = (y - 160) * 2;
        fill(
            &mut img,
            rect(250 - half, y, 250 + half, y + 1),
            [196, 152, 62],
        );
    }
    fill(&mut img, rect(60, 198, 560, 202), [196, 152, 62]);
    let g = Group {
        boxes: vec![rect(60, 40, 540, 140)],
        zh: "x".into(),
        align: Align::Left,
        face: Face::Serif,
        light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: true,
        region: false,
        pieces: vec![],
        box_colors: vec![],
        keep: vec![],
        glyphs: vec![],
        unchanged: false,
        slant: None,
        run: None,
        second_color: None, ink_height: None, ink_center: None,
    };
    let (_, bg, _) = erase(&img, &[g]);
    assert_eq!(
        bg.get_pixel(250, 175).0[..3],
        [196, 152, 62],
        "logo 山形保留"
    );
    assert_eq!(
        bg.get_pixel(400, 200).0[..3],
        [196, 152, 62],
        "logo 橫線保留"
    );
    assert!(bg.get_pixel(100, 120).0[0] < 80, "標題白字擦掉");
}

#[test]
fn second_colour_is_sampled_from_orange_numbers() {
    // 裁示：原本字是什麼色就應該是什麼色（白標籤＋橘數字）
    let mut img = RgbaImage::from_pixel(500, 120, Rgba([8, 32, 24, 255]));
    for x0 in [40, 90, 140] {
        fill(&mut img, rect(x0, 40, x0 + 10, 80), [245, 245, 240]);
        fill(&mut img, rect(x0, 55, x0 + 36, 62), [245, 245, 240]);
    }
    for x0 in [240, 290, 340] {
        fill(&mut img, rect(x0, 36, x0 + 12, 84), [245, 130, 20]);
        fill(&mut img, rect(x0, 52, x0 + 36, 60), [245, 130, 20]);
    }
    let mut mask = GrayImage::new(500, 120);
    let got = mark_text_sized(&img, &rect(40, 36, 385, 84), PAD, 48, &mut mask);
    let second = got.second_color.expect("要取樣到橘色第二字色");
    assert!(
        second[0] > 180 && second[1] > 70 && second[1] < 190 && second[2] < 90,
        "第二字色是橘色：{:?}",
        second
    );
}

#[test]
fn big_title_repair_does_not_bleed_the_gold_frame_into_a_patch() {
    // 實例（v0.11.2 規格圖）：標題「產品規格」左後方出現 tan 色塊。
    // 大字擦字把框內乾淨深綠底整塊標成重補，修補從左邊金色邊框取色滲入。
    use crate::retext::{erase, typeset::Align, Face, Group};
    let mut img = RgbaImage::from_pixel(700, 300, Rgba([2, 14, 8, 255]));
    fill(&mut img, rect(12, 10, 15, 290), [170, 132, 64]); // 金色邊框
    fill(&mut img, rect(12, 10, 690, 13), [170, 132, 64]);
    for x0 in [38, 150, 262, 374] {
        fill(&mut img, rect(x0, 55, x0 + 18, 145), [248, 248, 246]);
        fill(&mut img, rect(x0, 92, x0 + 82, 112), [248, 248, 246]);
    }
    let g = Group {
        boxes: vec![rect(20, 55, 470, 145)],
        zh: "x".into(),
        align: Align::Left,
        face: Face::Serif,
        light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: true,
        region: false,
        pieces: vec![],
        box_colors: vec![],
        keep: vec![],
        glyphs: vec![],
        unchanged: false,
        slant: None,
        run: None,
        second_color: None, ink_height: None, ink_center: None,
    };
    let (mask, bg, _) = erase(&img, &[g]);
    assert_eq!(mask.get_pixel(26, 100).0[0], 0, "乾淨深綠底不可整塊重補");
    assert_eq!(
        bg.get_pixel(26, 100).0[..3],
        [2, 14, 8],
        "標題左後方不可有色塊：{:?}",
        bg.get_pixel(26, 100).0
    );
    assert_eq!(bg.get_pixel(13, 100).0[..3], [170, 132, 64], "金色邊框保留");
    assert!(bg.get_pixel(70, 130).0[0] < 80, "標題白字擦掉");
}

#[test]
fn big_text_over_photo_does_not_smear_the_fur_between_strokes() {
    // 實例（圖7）：「配合」大字壓在熊毛上，擦字把整塊框重補，熊臉糊成一塊。
    // 裁示：修補不可傷及背景照片主體，筆畫之間的毛皮原樣保留。
    use crate::retext::{erase, typeset::Align, Face, Group};
    let mut img = RgbaImage::new(600, 300);
    for y in 0..300 {
        for x in 0..600 {
            let c = match (x / 7 + y / 11) % 3 {
                0 => [92, 64, 38],
                1 => [128, 94, 58],
                _ => [70, 48, 30],
            };
            img.put_pixel(x, y, Rgba([c[0], c[1], c[2], 255]));
        }
    }
    for x0 in [300, 410] {
        fill(&mut img, rect(x0, 70, x0 + 16, 180), [248, 248, 246]);
        fill(&mut img, rect(x0, 115, x0 + 84, 133), [248, 248, 246]);
    }
    let original = img.clone();
    let g = Group {
        boxes: vec![rect(300, 70, 500, 180)],
        zh: "x".into(),
        align: Align::Left,
        face: Face::Sans,
        light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: true,
        region: false,
        pieces: vec![],
        box_colors: vec![],
        keep: vec![],
        glyphs: vec![],
        unchanged: false,
        slant: None,
        run: None,
        second_color: None, ink_height: None, ink_center: None,
    };
    let (mask, bg, _) = erase(&img, &[g]);
    // 兩字之間、離筆畫遠的毛皮：不標、不補、原樣
    assert_eq!(mask.get_pixel(390, 90).0[0], 0, "字間毛皮不可整塊重補");
    assert_eq!(
        bg.get_pixel(390, 90).0,
        original.get_pixel(390, 90).0,
        "熊毛保留"
    );
    assert_eq!(
        bg.get_pixel(340, 160).0,
        original.get_pixel(340, 160).0,
        "筆畫旁毛皮保留"
    );
    assert!(
        bg.get_pixel(308, 160).0[0] < 170,
        "白字擦掉：{:?}",
        bg.get_pixel(308, 160).0
    );
}

#[test]
fn duplicate_unchanged_block_does_not_block_erasing_the_translated_one() {
    // 實例（傷害件數圖）：「10万本」未擦、「萬瓶」疊上。重複區塊一段判 unchanged、
    // 一段要翻譯時，unchanged 的保護不可擋住同位置譯文段的擦字。
    use crate::retext::{erase, typeset::Align, Face, Group};
    let mut img = RgbaImage::from_pixel(500, 200, Rgba([8, 24, 16, 255]));
    for x0 in [100, 170] {
        fill(&mut img, rect(x0, 60, x0 + 14, 130), [245, 170, 60]);
        fill(&mut img, rect(x0, 88, x0 + 52, 104), [245, 170, 60]);
    }
    let g = |unchanged: bool| Group {
        boxes: vec![rect(100, 60, 230, 130)],
        zh: "萬瓶".into(),
        align: Align::Left,
        face: Face::Sans,
        light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None, bold: true,
        region: false,
        pieces: vec![],
        box_colors: vec![],
        keep: vec![],
        glyphs: vec![],
        unchanged,
        slant: None,
        run: None,
        second_color: None, ink_height: None, ink_center: None,
    };
    let (_, bg, _) = erase(&img, &[g(true), g(false)]);
    assert!(
        bg.get_pixel(107, 120).0[0] < 100,
        "原字要擦掉：{:?}",
        bg.get_pixel(107, 120).0
    );
}

#[test]
fn orange_band_text_ends_outside_the_box_are_erased() {
    // 實例（圖11）：橘標籤帶「バックパックに装着」兩端白字在 OCR 框外，擦不乾淨留殘影
    let mut img = RgbaImage::from_pixel(700, 200, Rgba([90, 110, 80, 255]));
    fill(&mut img, rect(150, 60, 650, 110), [232, 116, 24]);
    // P25：字距照實際（字寬 36、間隔 8）；舊版間隔 24（0.7 字高）比「OK」前的空白還寬，擦字範圍會停在空白
    for x0 in [189, 233, 277, 321, 365, 409, 453, 497, 541] {
        fill(&mut img, rect(x0, 72, x0 + 7, 98), [250, 250, 248]);
        fill(&mut img, rect(x0, 82, x0 + 36, 88), [250, 250, 248]);
    }
    // OCR 框只蓋中間，兩端各少一個字
    let ocr = rect(235, 68, 520, 102);
    let mut mask = GrayImage::new(700, 200);
    mark_text_sized(&img, &ocr, PAD, ocr.height(), &mut mask);
    assert_eq!(mask.get_pixel(192, 85).0[0], 255, "行首字要擦");
    assert_eq!(mask.get_pixel(560, 85).0[0], 255, "行尾字要擦");
    assert_eq!(mask.get_pixel(640, 85).0[0], 0, "色帶本身保留");
}

#[test]
fn stroke_ratio_tells_thin_from_bold() {
    // 裁示 56：同樣 60px 高的字，筆畫 4px（細）與 10px（粗）；筆畫寬÷字高跟框大小無關
    let bars = |w: i32| {
        let mut img = RgbaImage::from_pixel(400, 120, Rgba([20, 40, 30, 255]));
        for i in 0..8 {
            fill(&mut img, rect(40 + i * 40, 30, 40 + i * 40 + w, 90), [245, 245, 240]);
        }
        let mut mask = GrayImage::new(400, 120);
        mark_text(&img, &rect(36, 28, 364, 92), &mut mask).stroke.unwrap()
    };
    let (thin, bold) = (bars(4), bars(10));
    assert!(thin < 0.0725, "細：{thin}");
    assert!(bold >= 0.1275, "粗：{bold}");
}

/// P25：底牌外的灰底不能被當成底牌上的字擦掉（圖 17 標籤補成箭頭、刷子被抹糊）
#[test]
fn plate_widening_stops_where_the_plate_ends() {
    let img = plate_image();
    let (x0, x1) = plate_span(&img, &rect(113, 52, 261, 85), (PINK, GREY), 33, PAD);
    assert!(x0 >= 109 && x1 <= 274, "擦字範圍超出底牌：{x0}..{x1}");
}

/// P25：OCR 框比字窄時，框外的字尾仍要擦到
#[test]
fn plate_widening_still_reaches_glyphs_just_outside_the_box() {
    // 框外的字（214..236）有一道佔整欄七成的直筆，底牌色不到三成，但上下兩端還是底牌
    let img = plate_image();
    let (_, x1) = plate_span(&img, &rect(113, 52, 200, 85), (PINK, GREY), 33, PAD);
    assert!(x1 >= 236, "框外的字尾（214..236）沒擦到：{x1}");
}

/// P25：字後面隔一段空白的別的字（「刻名・雕刻」後的「OK」）不算這個框的字尾
#[test]
fn plate_widening_stops_at_a_blank_gap_before_the_next_word() {
    let mut img = plate_image();
    fill(&mut img, rect(109, 47, 400 - 101, 94), PINK);
    fill(&mut img, rect(262, 56, 290, 84), [255, 255, 255]);
    fill(&mut img, rect(268, 62, 284, 78), PINK);
    let (_, x1) = plate_span(&img, &rect(113, 52, 240, 85), (PINK, GREY), 33, PAD);
    assert!(x1 < 262, "擦到後面的「O」：{x1}");
}

#[test]
fn text_on_a_saturated_plate_is_on_a_plate() {
    // P26：橘／粉紅標籤上的小字不交給照片修補
    assert!(on_plate(&plate_image(), &rect(113, 52, 261, 85)));
}

#[test]
fn text_on_a_pale_plate_is_on_a_plate() {
    // 淡綠標籤（不飽和）：框內延伸到框外的底色跟外圈不同
    let mut img = RgbaImage::from_pixel(300, 300, Rgba([GREY[0], GREY[1], GREY[2], 255]));
    fill(&mut img, rect(109, 47, 274, 94), [190, 220, 190]);
    fill(&mut img, rect(118, 58, 122, 82), [30, 30, 30]);
    assert!(on_plate(&img, &rect(113, 52, 261, 85)));
}

#[test]
fn text_on_a_plain_background_is_not_on_a_plate() {
    let mut img = RgbaImage::from_pixel(300, 300, Rgba([GREY[0], GREY[1], GREY[2], 255]));
    fill(&mut img, rect(118, 58, 122, 82), [30, 30, 30]);
    fill(&mut img, rect(118, 68, 140, 72), [30, 30, 30]);
    assert!(!on_plate(&img, &rect(113, 52, 261, 85)));
}

#[test]
fn second_color_must_stand_out_from_the_background() {
    // P26：黑底白字的橘數字（真的第二種字色）留下；白字背後的火光（離背景近）不算
    let (bg, white) = ([10, 10, 10], [250, 250, 250]);
    assert!(far_enough_second([230, 120, 20], bg, white));
    assert!(!far_enough_second([90, 50, 20], bg, white));
}


/// P27：字只壓在色帶下半（「各種4袋入り」），框左邊是包裝袋（印刷＋深咖啡色斜邊框）
fn half_band_image() -> RgbaImage {
    let cream = [241, 231, 210];
    let mut img = RgbaImage::from_pixel(300, 140, Rgba([cream[0], cream[1], cream[2], 255]));
    fill(&mut img, rect(30, 70, 280, 96), [226, 202, 161]);
    // 框左邊上半是包裝袋的印刷（不是色帶色、也不是字色）
    fill(&mut img, rect(36, 48, 90, 60), [150, 130, 110]);
    // 包裝袋邊框是斜的細線，每欄只佔幾列
    for y in 20..130 {
        let x = 40 + (y - 20) / 6;
        fill(&mut img, rect(x, y, x + 3, y + 1), [120, 60, 40]);
    }
    for x0 in [100, 130, 160] {
        fill(&mut img, rect(x0, 50, x0 + 6, 92), [38, 34, 31]);
        fill(&mut img, rect(x0, 70, x0 + 22, 75), [38, 34, 31]);
    }
    img
}

#[test]
fn plate_widening_ignores_the_outside_ground_above_a_half_band() {
    // 包裝袋印刷不是筆畫：以前每欄都有「非色帶色」像素，一路放寬到色帶盡頭、擦掉包裝袋邊框（B084DRZ4JQ 圖 3）
    let img = half_band_image();
    let (x0, _) = plate_span(&img, &rect(98, 48, 184, 94), ([226, 202, 161], [241, 231, 210]), 46, PAD);
    assert!(x0 > 60, "放寬到邊框：{x0}");
}

#[test]
fn plate_ink_is_the_text_colour_not_the_ground() {
    let img = half_band_image();
    let ink = plate_ink(&img, &rect(98, 48, 184, 94), [226, 202, 161], [241, 231, 210]);
    assert_eq!(ink, Some([38, 34, 31]));
}

#[test]
fn white_text_close_to_the_ground_falls_back_to_the_old_rule() {
    // 粉紅底牌白字、外面灰底：白字跟灰底太近量不出字色，照舊（P25 的三個測試靠這條）
    assert_eq!(plate_ink(&plate_image(), &rect(113, 52, 261, 85), PINK, GREY), None);
}

/// 大字白字（x 60..200、y 40..130）＋一圈柔和陰影（筆畫外 10px 內漸淡）在 `bg` 上；
/// 大字的擦字外擴比陰影寬，量底色的外圈在陰影外（跟金色帶標題一樣）
fn shadowed_text(bg: [u8; 3]) -> RgbaImage {
    RgbaImage::from_fn(260, 200, |x, y| {
        let (x, y) = (x as i32, y as i32);
        if (60..200).contains(&x) && (40..130).contains(&y) && (x % 30 < 10 || (80..90).contains(&y)) {
            return Rgba([255, 255, 250, 255]);
        }
        let r = (60 - x).max(x - 199).max(40 - y).max(y - 129).max(0);
        let dark = if r <= 10 { 14 - 14 * r / 11 } else { 0 };
        let c = |v: u8| (v as i32 - dark).clamp(0, 255) as u8;
        Rgba([c(bg[0]), c(bg[1]), c(bg[2]), 255])
    })
}

#[test]
fn soft_band_shadow_is_painted_flat_but_a_solid_plate_is_left_alone() {
    // P27：金色帶（飽和度約 87）擦陰影、修補後塗底色；橘水滴（約 210）照舊不擦陰影
    let text = rect(60, 40, 200, 130);
    let mut mask = GrayImage::new(260, 200);
    let gold = mark_text_sized(&shadowed_text([216, 187, 129]), &text, PAD, text.height(), &mut mask);
    assert!(gold.flat_shadow.is_some(), "金色帶要塗底色：{gold:?}");
    let mut mask = GrayImage::new(260, 200);
    let orange = mark_text_sized(&shadowed_text([228, 72, 20]), &text, PAD, text.height(), &mut mask);
    assert!(orange.flat_shadow.is_none(), "實心色塊不塗");
    assert_eq!(mask.get_pixel(130, 138).0[0], 0, "實心色塊的陰影不擦");
}

/// 裁示 66：字框左緣外的字筆畫（OCR 少框到「日」的左直筆）只在字高範圍內，不是直線；
/// 框線比字長，字框上下的外擴區也有（B0G2HHNF2D 圖 4 黑標籤前的白直槓）
#[test]
fn a_stroke_just_outside_the_box_is_not_a_rule() {
    let rect = rect(336, 114, 728, 152);
    let inner = rect.expand_by(PAD);
    let mut glyph: Vec<(i32, i32, f32)> = (114..152).map(|y| (334, y, 1.0)).collect();
    let (_, cols) = drop_rules(&mut glyph, &rect, &inner);
    assert!(cols.is_empty(), "字筆畫被當成直線：{cols:?}");
    assert_eq!(glyph.len(), 38, "筆畫要留著擦");
    let mut rule: Vec<(i32, i32, f32)> = (inner.y0..inner.y1).map(|y| (334, y, 1.0)).collect();
    let (_, cols) = drop_rules(&mut rule, &rect, &inner);
    assert_eq!(cols, vec![334]);
}

/// P7h 圖 4：紅圓上的白字，嚴格擦字不把紅圓當成第二種字色（「20秒」被畫成淡粉紅）
#[test]
fn strict_erase_has_no_second_color() {
    let mut img = RgbaImage::from_pixel(200, 160, Rgba([30, 70, 170, 255]));
    fill(&mut img, rect(20, 10, 180, 150), [230, 70, 40]);
    for (x0, y0) in [(45, 40), (80, 40), (115, 40), (45, 85), (80, 85), (115, 85)] {
        fill(&mut img, rect(x0, y0, x0 + 26, y0 + 4), [255, 255, 255]);
        fill(&mut img, rect(x0 + 11, y0, x0 + 15, y0 + 30), [255, 255, 255]);
    }
    let mut m = GrayImage::new(200, 160);
    let b = mark_text_strict(&img, &rect(35, 30, 150, 125), PAD, 31, 31.0, &mut m);
    assert_eq!(b.second_color, None);
}
