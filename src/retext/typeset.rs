//! 中文排字（P6b）：把一組譯文依序排進原日文的行框，字高對齊原行高，放不下就逐步縮小；畫在透明的文字圖層上。

use super::mask::Rect;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::{Rgba, RgbaImage};

/// 漢字墨跡高度約為字級的 0.95 倍（實測 Noto Sans/Serif TC 粗細四款、100/200px：0.925～0.96；
/// 舊值 0.88 是推估，新字天生大約 8%，使用者裁示改量測制）
pub(super) const INK_RATIO: f32 = 0.95;

/// 量測制換算：量這段字實際渲染的墨跡高（取漢字/英數字元在 100px 字級下的
/// outline 高度中位數），回傳讓墨跡高＝實測原字高 `ink_h` 的字級。
/// 量不到（純標點）就用 INK_RATIO。裁示：原字級是多少就用多少，用量的
pub fn px_for_ink(font: &FontRef, text: &str, ink_h: f32) -> f32 {
    let mut ratios: Vec<f32> = text
        .chars()
        .filter(|c| c.is_alphanumeric())
        .filter_map(|c| {
            font.outline_glyph(font.glyph_id(c).with_scale(scale_for_em(font, 100.0)))
                .map(|o| o.px_bounds().height() / 100.0)
        })
        .filter(|r| *r > 0.3)
        .collect();
    if ratios.is_empty() {
        return ink_h / INK_RATIO;
    }
    ratios.sort_by(f32::total_cmp);
    ink_h / ratios[ratios.len() / 2]
}
/// 放不下時每次縮小的比例與下限
pub(super) const SHRINK_STEP: f32 = 0.95;
pub(super) const MIN_SCALE: f32 = 0.6;
/// 單行（或只超出一點）時寧可再縮小塞進一行，也不要換行溢出/列為放不下
/// （實例：規格最後一列譯文較長，一個字掉到第二行壓在圖上）
const SINGLE_LINE_MIN_SCALE: f32 = 0.45;
/// 譯文在原字級下超出第一行框寬這個倍數以內，優先縮字塞一行而不是換行
const SINGLE_LINE_PREFER: f32 = 1.35;
/// 原文多行的段落併成一行時，字級最多縮到原字級的這個倍數
const PARAGRAPH_SINGLE_MIN_SCALE: f32 = 0.95;
/// 段落的其他行框高至少是第一行的這個倍數（更矮的是 OCR 切出的碎塊）
const PARAGRAPH_LINE_SHARE: f32 = 0.6;
/// 兩端對齊時每個字間最多加寬（字級的倍數），超過就改靠左，避免字距散掉
const MAX_JUSTIFY_GAP: f32 = 0.15;
/// 不可放在行首的標點：不允許超出行框（裁示：超框壓到其它物品時字級小一級，
/// 絕不溢出）；標點放不下就連前一字換行或縮字塞一行
const HANG: f32 = 0.0;
pub(super) use super::wrap::NO_LINE_START;
use super::wrap;
/// 照詞換行最多縮到原字級的這個倍數；再小就寧可拆詞（字太小比拆詞更難讀）。
/// 0.9 時 B084DRZ4JQ 圖 8 水滴三行窄框退回逐字換行成「蔬菜・／豆・穀／類大量使用」；
/// 0.81 就排得出跟原文同樣斷法的「蔬菜・豆・／穀類／大量使用」
const WHOLE_WORD_MIN_SCALE: f32 = 0.8;

#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    Center,
    /// 單行時字距撐滿整個框（同一行分成兩色、兩段時用，讓後段位置不變）
    Justify,
    /// 裁示 56：標籤靠左、結尾的數字貼框右緣（原圖單位保留在框右邊，數字要接著單位）
    ValueEnd,
}

/// 排好的一個字：字元、左上角 x、基線 y；size 是這個字自己的字級（大小字混排用，None＝用整組字級）
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub ch: char,
    pub x: f32,
    pub baseline: f32,
    pub size: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// 字級（一個全形字的寬，像素）
    pub px: f32,
    pub glyphs: Vec<Placed>,
    /// 用了幾個行框
    pub lines_used: usize,
}

/// 中日文字面框（em box）的中心在基線上方 0.38 em（Noto CJK：字面框 -0.12～0.88 em）
pub(super) const IDEO_CENTER: f32 = 0.38;

/// 讓一個 em（全形字寬）等於 `em` 像素的 PxScale（ab_glyph 的 PxScale 是上緣到下緣的總高）
pub fn scale_for_em(font: &FontRef, em: f32) -> PxScale {
    let units = font.units_per_em().unwrap_or(1000.0);
    PxScale::from(em * font.height_unscaled() / units)
}

fn median_height(boxes: &[Rect]) -> f32 {
    let mut hs: Vec<i32> = boxes.iter().map(Rect::height).collect();
    hs.sort();
    hs[hs.len() / 2] as f32
}

/// 依序把字放進各行框；放不下回 None。
/// `whole_words`：只在詞與詞之間換行（裁示 66），一行連一個詞都放不下就算放不下；
/// false 是舊排法（任兩字之間都可換行，只避開標點放行首）
fn fill(font: &FontRef, px: f32, text: &str, boxes: &[Rect], whole_words: bool) -> Option<Vec<Vec<(char, f32)>>> {
    let scaled = font.as_scaled(scale_for_em(font, px));
    let chars: Vec<char> = text.chars().filter(|c| *c != '\n').collect();
    let can_break = wrap::breaks(&chars);
    let mut lines: Vec<Vec<(char, f32)>> = vec![Vec::new()];
    // 每行第一個字在 chars 的位置
    let mut starts = vec![0usize];
    let mut width = 0.0;
    for (k, ch) in chars.iter().copied().enumerate() {
        let adv = scaled.h_advance(font.glyph_id(ch));
        let limit = boxes[lines.len() - 1].width() as f32;
        let hang = if NO_LINE_START.contains(ch) {
            HANG * px
        } else {
            0.0
        };
        if width + adv > limit + hang && !lines.last().is_some_and(Vec::is_empty) {
            if lines.len() == boxes.len() {
                return None;
            }
            let start = *starts.last()?;
            // 這一行裡最後一個可換行的位置：之後的字一起移到下一行
            let cut = if whole_words {
                (start + 1..=k).rev().find(|i| can_break[*i])?
            } else if NO_LINE_START.contains(ch) && k - start > 1 {
                // 避頭點：標點不放行首，連前一個字一起移到下一行
                k - 1
            } else {
                k
            };
            let moved = lines.last_mut()?.split_off(cut - start);
            width = moved.iter().map(|(_, a)| a).sum();
            lines.push(moved);
            starts.push(cut);
        }
        lines.last_mut()?.push((ch, adv));
        width += adv;
    }
    Some(lines)
}

/// 先照詞換行，字縮到 WHOLE_WORD_MIN_SCALE 以下還放不下才退回任兩字間可換行
fn fill_any(font: &FontRef, px: f32, base: f32, text: &str, boxes: &[Rect]) -> Option<Vec<Vec<(char, f32)>>> {
    fill(font, px, text, boxes, true).or_else(|| {
        (px < base * WHOLE_WORD_MIN_SCALE).then(|| fill(font, px, text, boxes, false)).flatten()
    })
}

/// 裁示 58：末行只剩一個字（不算標點）時，從上一行拉最後一個詞下來（「按下按鈕噴／射。」→「按下按鈕／噴射。」）。
/// 裁示 66：拉整個詞，不拆詞；上一行至少留兩個字、末行放得下才拉
fn fix_widow(mut lines: Vec<Vec<(char, f32)>>, boxes: &[Rect]) -> Vec<Vec<(char, f32)>> {
    let n = lines.len();
    let words = |l: &[(char, f32)]| l.iter().filter(|(c, _)| !NO_LINE_START.contains(*c)).count();
    if n < 2 || words(&lines[n - 1]) != 1 || words(&lines[n - 2]) < 3 {
        return lines;
    }
    let prev: Vec<char> = lines[n - 2].iter().chain(&lines[n - 1]).map(|(c, _)| *c).collect();
    let can_break = wrap::breaks(&prev);
    let len = lines[n - 2].len();
    // 上一行最後一個詞的開頭（上一行至少留兩個字）
    let Some(cut) = (2..len).rev().find(|i| can_break[*i]) else {
        return lines;
    };
    let moved: f32 = lines[n - 2][cut..].iter().map(|(_, a)| a).sum();
    let last_width: f32 = lines[n - 1].iter().map(|(_, a)| a).sum();
    // 末行原文常比較短（「なる。」），拉下來的字只要不超過段落最寬的行就放得下
    let room = boxes.iter().map(|b| b.width()).max().unwrap_or(0) as f32;
    if last_width + moved > room {
        return lines;
    }
    let tail = lines[n - 2].split_off(cut);
    lines[n - 1].splice(0..0, tail);
    lines
}

/// 排版：字級從原行高推算，放不下就縮小；回傳每個字的位置
pub fn layout(font: &FontRef, text: &str, boxes: &[Rect], align: Align) -> Option<Layout> {
    layout_capped(font, text, boxes, align, f32::INFINITY)
}

/// 同 `layout`，但字級不超過 cap（段落各行字級一致用）
pub fn layout_capped(
    font: &FontRef,
    text: &str,
    boxes: &[Rect],
    align: Align,
    cap: f32,
) -> Option<Layout> {
    layout_measured(font, text, boxes, align, cap, None, None)
}

/// 同 `layout_capped`，但字級以實測原字墨跡高 `ink_h` 為準（量測制），
/// 框高只當上限夾制；`ink_center` 是實測筆畫的垂直中心，基線對齊它
/// （框被筆刷帶撐高時新字不跟著往上壓色帶）
pub fn layout_measured(
    font: &FontRef,
    text: &str,
    boxes: &[Rect],
    align: Align,
    cap: f32,
    ink_h: Option<f32>,
    ink_center: Option<f32>,
) -> Option<Layout> {
    if boxes.is_empty() || text.trim().is_empty() {
        return None;
    }
    let box_cap = median_height(boxes) / INK_RATIO;
    let base = ink_h
        .filter(|h| *h > 0.0)
        .map_or(box_cap, |h| px_for_ink(font, text, h).min(box_cap))
        .min(cap);
    // 只超出一點就縮字塞進第一行，不換行（換行會壓到下一列/圖上）
    let width_at_base: f32 = {
        let scaled = font.as_scaled(scale_for_em(font, base));
        text.chars()
            .filter(|c| *c != '\n')
            .map(|c| scaled.h_advance(font.glyph_id(c)))
            .sum()
    };
    // 第二個框離第一行很遠（清單下一列/碎片框）時更要塞一行：換行會壓到下一列
    let far_next = boxes.len() > 1 && boxes[1].y0 - boxes[0].y1 > boxes[0].height() * 4 / 5;
    let prefer_single = boxes.len() == 1
        || width_at_base <= boxes[0].width() as f32 * SINGLE_LINE_PREFER
        || (far_next && width_at_base <= boxes[0].width() as f32 * 1.9);
    // 裁示 58：原文本來就排成好幾行（框上下緊接）時，只在幾乎不用縮字就塞得進一行時才併一行；
    // 否則照原字級換行（圖 4「將安全扣環拔除。」原本被縮到 0.77 塞成一行小字）
    // 後面的框要夠高才算真的一行（B0G2HHNF2D 圖 5「アイボリー」的「ー」尾巴被 OCR 切成 39×13 的小框）
    let lines_tall = boxes.iter().skip(1).all(|b| b.height() as f32 >= boxes[0].height() as f32 * PARAGRAPH_LINE_SHARE);
    let paragraph = boxes.len() > 1 && !far_next && lines_tall;
    let single_min = if paragraph { PARAGRAPH_SINGLE_MIN_SCALE } else { SINGLE_LINE_MIN_SCALE };
    let (use_boxes, min_scale) = if prefer_single {
        (&boxes[..1], single_min)
    } else {
        (boxes, MIN_SCALE)
    };
    let mut px = base;
    let lines = loop {
        if let Some(lines) = fill_any(font, px, base, text, use_boxes) {
            break lines;
        }
        px *= SHRINK_STEP;
        if px < base * min_scale {
            // 塞不進一行就退回原本的多行排法
            if use_boxes.len() < boxes.len() {
                let mut px2 = base;
                let lines = loop {
                    if let Some(lines) = fill_any(font, px2, base, text, boxes) {
                        break lines;
                    }
                    px2 *= SHRINK_STEP;
                    if px2 < base * MIN_SCALE {
                        return None;
                    }
                };
                px = px2;
                break lines;
            }
            // 多行縮到下限仍放不下：字級再小一級塞進第一行，
            // 也不要溢出框外壓到其它物品（裁示）
            if boxes.len() > 1 {
                let mut px2 = base * MIN_SCALE;
                let lines = loop {
                    if let Some(lines) = fill_any(font, px2, base, text, &boxes[..1]) {
                        break lines;
                    }
                    px2 *= SHRINK_STEP;
                    if px2 < base * SINGLE_LINE_MIN_SCALE {
            return None;
        }
    };
                px = px2;
                break lines;
            } else {
                return None;
            }
        }
    };
    Some(place(fix_widow(lines, boxes), boxes, px, align, ink_center))
}

/// 排好的各行放到框上（字面框中心對齊行框中心、對齊方式、數值靠右）
fn place(lines: Vec<Vec<(char, f32)>>, boxes: &[Rect], px: f32, align: Align, ink_center: Option<f32>) -> Layout {
    let boxes = if lines.len() == 1 { &boxes[..1] } else { boxes };
    // 字面框中心對齊原行框中心
    let center_offset = IDEO_CENTER * px;
    let mut glyphs = Vec::new();
    for (line, rect) in lines.iter().zip(boxes) {
        let used: f32 = line.iter().map(|(_, a)| a).sum();
        let room = rect.width() as f32 - used;
        let gaps = line.len().saturating_sub(1) as f32;
        let justify = align == Align::Justify
            && lines.len() == 1
            && gaps > 0.0
            && room / gaps <= MAX_JUSTIFY_GAP * px;
        let (mut x, extra) = match align {
            _ if justify => (rect.x0 as f32, room.max(0.0) / gaps),
            Align::Center => (rect.x0 as f32 + room.max(0.0) / 2.0, 0.0),
            _ => (rect.x0 as f32, 0.0),
        };
        let rect_center = (rect.y0 + rect.y1) as f32 / 2.0;
        let center = if lines.len() == 1 {
            // 實測中心被鄰列/裝飾污染時不可整列漂移：夾在框中心 ±0.3 框高內
            ink_center
                .map(|c| c.clamp(rect_center - rect.height() as f32 * 0.3, rect_center + rect.height() as f32 * 0.3))
                .unwrap_or(rect_center)
        } else {
            (rect.y0 + rect.y1) as f32 / 2.0
        };
        let baseline = center + center_offset;
        // 數值靠右：結尾連續的數字往右推到框右緣，空白留在標籤與數字之間
        let tail = line.iter().rev().take_while(|(ch, _)| ch.is_ascii_digit() || *ch == '.' || *ch == ',').count();
        let value_start = if align == Align::ValueEnd && lines.len() == 1 && tail < line.len() { line.len() - tail } else { line.len() };
        for (i, (ch, adv)) in line.iter().enumerate() {
            if i == value_start {
                let value: f32 = line[i..].iter().map(|(_, a)| a).sum();
                x = x.max(rect.x1 as f32 - value);
            }
            glyphs.push(Placed {
                ch: *ch,
                x,
                baseline,
                size: None,
            });
            x += adv + extra;
        }
    }
    Layout {
        px,
        glyphs,
        lines_used: lines.len(),
    }
}

/// P7f：照所有行框換行（不縮字塞一行），字級從 px 起放不下就縮，最小到 px×MIN_SCALE
pub(super) fn layout_wrapped(font: &FontRef, text: &str, boxes: &[Rect], align: Align, px: f32) -> Option<Layout> {
    if boxes.is_empty() || text.trim().is_empty() {
        return None;
    }
    let mut size = px;
    loop {
        if let Some(lines) = fill_any(font, size, px, text, boxes) {
            return Some(place(fix_widow(lines, boxes), boxes, size, align, None));
        }
        size *= SHRINK_STEP;
        if size < px * MIN_SCALE {
            return None;
        }
    }
}

fn saturation(c: [u8; 3]) -> u8 {
    c.iter().max().unwrap_or(&0) - c.iter().min().unwrap_or(&0)
}

fn luma(c: [u8; 3]) -> f32 {
    0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32
}

/// 數字類字元（規格清單裡橘色的是數字與其符號，單位字母/標籤是白色）
fn is_number_char(c: char) -> bool {
    c.is_ascii_digit() || "%°+-～~.,/×".contains(c)
}

/// 混色行畫字（裁示：原本字是什麼色就應該是什麼色）：主色淺、第二色飽和時
/// 數字用第二色（白標籤＋橘數字）；主色飽和、第二色淺時非數字用第二色。
/// 兩色性質不明就全用主色，不亂分
/// `fonts`：（標籤用、數字用）；混色行的數字可以比標籤粗（裁示 56）
pub fn draw_colored(
    layer: &mut RgbaImage,
    fonts: (&FontRef, &FontRef),
    layout: &Layout,
    main: [u8; 3],
    second: Option<[u8; 3]>,
) {
    let (font, number_font) = fonts;
    let Some(second) = second else {
        return draw(layer, font, layout, main);
    };
    let number_color = if luma(main) > 170.0 && saturation(main) < 70 && saturation(second) > 60 {
        Some(second)
    } else if saturation(main) > 60 && luma(second) > 170.0 && saturation(second) < 70 {
        Some(main)
    } else {
        None
    };
    let Some(number_color) = number_color else {
        return draw(layer, font, layout, main);
    };
    let other_color = if number_color == second { main } else { second };
    for (color, want_number) in [(other_color, false), (number_color, true)] {
        let part = Layout {
            px: layout.px,
            glyphs: layout
                .glyphs
                .iter()
                .filter(|g| is_number_char(g.ch) == want_number)
                .cloned()
                .collect(),
            lines_used: layout.lines_used,
        };
        draw(layer, if want_number { number_font } else { font }, &part, color);
    }
}

/// 把排好的字畫到文字圖層（透明底）；覆蓋率當 alpha，已有的取較大值
pub fn draw(layer: &mut RgbaImage, font: &FontRef, layout: &Layout, color: [u8; 3]) {
    let (w, h) = layer.dimensions();
    for g in &layout.glyphs {
        let scale = scale_for_em(font, g.size.unwrap_or(layout.px));
        let glyph = font
            .glyph_id(g.ch)
            .with_scale_and_position(scale, ab_glyph::point(g.x, g.baseline));
        let Some(outlined) = font.outline_glyph(glyph) else {
            continue;
        };
        let bounds = outlined.px_bounds();
        outlined.draw(|gx, gy, coverage| {
            let (x, y) = (
                bounds.min.x as i32 + gx as i32,
                bounds.min.y as i32 + gy as i32,
            );
            if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                return;
            }
            let alpha = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
            let px = layer.get_pixel_mut(x as u32, y as u32);
            if alpha > px.0[3] {
                *px = Rgba([color[0], color[1], color[2], alpha]);
            }
        });
    }
}
