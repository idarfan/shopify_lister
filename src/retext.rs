//! 圖片換字（translation-spec P6b，使用者裁示）：分圖層把圖中日文換成中文。
//! 原圖（只讀）→ 文字遮罩（只含筆畫）→ 修補好的背景圖層 → 中文字圖層（透明底）→ 合成圖。
//! 修改譯文時只要重畫文字圖層再合成，不用重跑 OCR 或 Claude。

pub mod band;
mod carry;
pub mod density;
pub mod files;
pub mod glyph;
pub(crate) mod ink;
pub mod inpaint;
pub mod lama;
mod lift;
pub mod mask;
mod outline;
mod two_tone;
pub mod mixed;
pub mod ocr;
pub mod paragraph;
pub mod photo;
pub mod runs;
mod shadow;
pub mod slant;
pub mod table;
pub mod typeset;
mod wrap;

use ab_glyph::FontRef;
use anyhow::{anyhow, Context, Result};
use image::{GrayImage, Luma, RgbaImage};
pub use mask::Rect;
use std::path::Path;
use typeset::Align;

/// 字型資料夾（安裝目錄下；開發時由 tools/fetch_fonts.sh 下載）
pub const FONT_DIR: &str = "assets/fonts";

#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Face {
    Sans,
    Serif,
}

/// 一組要換的字：原日文所在的行框（依閱讀順序）與譯文
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Group {
    pub boxes: Vec<Rect>,
    pub zh: String,
    pub align: Align,
    pub face: Face,
    pub bold: bool,
    /// boxes 是 Claude 給的大約範圍（OCR 沒抓到），要先依筆畫分出每行
    #[serde(default)]
    pub region: bool,
    /// 表格：每個框各畫各的字（跟 boxes 一一對應）；空＝zh 依序流進各框
    #[serde(default)]
    pub pieces: Vec<Piece>,
    /// 表格：每個框的原字顏色（表頭白字、內容黑字）；去字時取得
    #[serde(default)]
    pub box_colors: Vec<[u8; 3]>,
    /// 不可擦的位置：緊接在範圍前面、OCR 認出的項目符號（例：「●数値は…」的「●」；擦字外擴會擦掉半個）
    #[serde(default)]
    pub keep: Vec<Rect>,
    /// 大小字混排：原圖這一行每個字的 OCR 字框（只有一行、字高差夠大時才有；空＝一般排字）
    #[serde(default)]
    pub glyphs: Vec<mixed::GlyphBox>,
    /// 譯文跟原文一樣（例：「1袋90kcal以下」日中同字）：不擦不畫，保留原圖（擦掉重畫會毀掉字後面的筆刷線、字也變小）
    #[serde(default)]
    pub unchanged: bool,
    /// 裁示 51：斜字的角度（度）；有值時 boxes 是每個字的框，逐字擦、沿角度畫
    #[serde(default)]
    pub slant: Option<f32>,
    /// 裁示 51：同一行被拆成幾段的標題，同一個 run 的各段合成一行排（各用自己的顏色）
    #[serde(default)]
    pub run: Option<u32>,
    /// 第二種字色（擦字時取樣，混色行白標籤＋橘數字）；畫字時數字照原色
    #[serde(default)]
    pub second_color: Option<[u8; 3]>,
    /// 實測原字墨跡高（擦字時量筆畫；量測制字級依據，框高只當上限）
    #[serde(default)]
    pub ink_height: Option<f32>,
    /// 實測筆畫垂直中心（基線對齊）
    #[serde(default)]
    pub ink_center: Option<f32>,
    /// 裁示 56：原字是細體（筆畫寬量得），黑體用細體字型畫
    #[serde(default)]
    pub light: bool,
    /// 裁示 56：混色行的數字比標籤粗，數字用粗體字型
    #[serde(default)]
    pub number_bold: bool,
    /// 裁示 59：數字後面 OCR 沒認出的單位（「300ml」的「ml」）：一起擦掉，原圖筆畫搬到畫好的數字後面
    #[serde(default)]
    pub carry: Option<Rect>,
    /// P7f：原日文的字寬（全形字＝1、半形＝0.5）；字級從框高推算放不下時，用它推回原字級並把框分行
    #[serde(default)]
    pub ja_em: Option<f32>,
    /// P7f：多行擠一框的段縮到實際手寫字範圍後，推回的原字級（縮框後框高只有字的行數那麼高，不能再用框推字級）
    #[serde(skip)]
    pub text_px: Option<f32>,
    /// P7i：推回原字級的段所在底牌的形狀（每條細帶在底牌內的左右範圍）；圓角白框的角落不排字。空＝不限
    #[serde(skip)]
    pub plate: Vec<Rect>,
    /// P7j：外框字的外框色（獎牌紅字的白邊）；有就畫外框，擦字後用照片修補補底
    #[serde(skip)]
    pub outline: Option<outline::Outline>,
    /// P7j：外框字下面另一種顏色的小字（獎牌的黑色小字）；譯文切兩段，下段畫在這裡
    #[serde(skip)]
    pub lower: Option<two_tone::Lower>,
}

/// 表格的一格譯文
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Piece {
    pub text: String,
    /// 表頭置中，內容靠左
    pub center: bool,
}

/// 表格格子擦字時往外多取的像素：內容列要蓋到字的上下緣（OCR 列框貼得很緊）；
/// 表頭常是深色底，多取會碰到底色邊界、取錯字色，只取 1
const TABLE_PAD: i32 = 2;
const TABLE_HEADER_PAD: i32 = 1;

/// 斜字逐字擦時字框外擴：字框是逐字的、貼得緊；外擴太多，背景取樣圈會落到字牌外（深色字牌上的白字被判成深色字、把字牌擦掉）
const SLANT_PAD: i32 = 2;

/// 五個字型檔（黑體／明體 × 一般／粗，加黑體細體）
pub struct Fonts {
    data: [Vec<u8>; 5],
}

const FONT_FILES: [&str; 5] = [
    "NotoSansTC-Regular.otf",
    "NotoSansTC-Bold.otf",
    "NotoSerifTC-Regular.otf",
    "NotoSerifTC-Bold.otf",
    "NotoSansTC-Light.otf",
];

impl Fonts {
    pub fn load(dir: &Path) -> Result<Self> {
        let read = |name: &str| {
            std::fs::read(dir.join(name))
                .with_context(|| format!("讀不到字型 {}", dir.join(name).display()))
        };
        Ok(Self {
            data: [
                read(FONT_FILES[0])?,
                read(FONT_FILES[1])?,
                read(FONT_FILES[2])?,
                read(FONT_FILES[3])?,
                read(FONT_FILES[4])?,
            ],
        })
    }

    pub(crate) fn get(&self, face: Face, bold: bool) -> Result<FontRef<'_>> {
        let i = match face {
            Face::Sans => 0,
            Face::Serif => 2,
        } + bold as usize;
        self.at(i)
    }

    /// 這組字要用的字型：原字是細體的黑體用細體字型（明體沒有細體，用一般）（裁示 56）
    pub(crate) fn for_group(&self, g: &Group) -> Result<FontRef<'_>> {
        if g.light && !g.bold && g.face == Face::Sans {
            self.at(4)
        } else {
            self.get(g.face, g.bold)
        }
    }

    /// 混色行的數字用的字型：量得比標籤粗就用粗體（裁示 56）
    pub(crate) fn for_numbers(&self, g: &Group) -> Result<FontRef<'_>> {
        if g.number_bold && !g.bold {
            self.get(g.face, true)
        } else {
            self.for_group(g)
        }
    }

    fn at(&self, i: usize) -> Result<FontRef<'_>> {
        FontRef::try_from_slice(&self.data[i])
            .map_err(|e| anyhow!("字型解不開（{}）：{}", FONT_FILES[i], e))
    }
}

/// 換字的各圖層（樣品測試用；正式流程走 files.rs 分步存檔）
#[cfg(test)]
pub struct Layers {
    /// 去掉的筆畫（白＝去掉）
    pub mask: GrayImage,
    /// 修補好的背景（已無日文）
    pub background: RgbaImage,
    /// 中文字（透明底）
    pub text: RgbaImage,
    /// 背景＋中文字
    pub composite: RgbaImage,
    /// 排不進行框的組（譯文太長），列給使用者處理
    pub overflow: Vec<String>,
    /// 裁示 60：照片大字 AI 修補失敗（已改用一般修補）的原因
    pub repair_failed: Option<String>,
}


/// 譯文比對用：去掉空白
fn compact_text(t: &str) -> String {
    t.chars().filter(|c| !c.is_whitespace()).collect()
}

fn union_rect(boxes: &[Rect]) -> Option<Rect> {
    Some(Rect {
        x0: boxes.iter().map(|b| b.x0).min()?,
        y0: boxes.iter().map(|b| b.y0).min()?,
        x1: boxes.iter().map(|b| b.x1).max()?,
        y1: boxes.iter().map(|b| b.y1).max()?,
    })
}

/// 同一組的框被 OCR/Claude 拆成同列碎框（標籤框＋數字框＋單位框）時
/// 合成聯集一框：不合的話排字只塞第一個碎框、字縮成小字，碎框之間
/// 的原字（橘數字）沒被擦掉留殘影（圖10重翻實例；整行一框的圖3正常）。
/// 上下堆疊的多行框、間距太大的欄位不合。
fn collapse_same_row_boxes(groups: &[Group]) -> Vec<Group> {
    groups
        .iter()
        .map(|g| {
            if g.boxes.len() < 2 || !g.pieces.is_empty() || g.slant.is_some() || g.region {
                return g.clone();
            }
            let mut boxes = g.boxes.clone();
            boxes.sort_by_key(|b| b.x0);
            let same_row = boxes.windows(2).all(|w| {
                let overlap_y = w[0].y1.min(w[1].y1) - w[0].y0.max(w[1].y0);
                let h = w[0].height().min(w[1].height()).max(1);
                let gap = w[1].x0 - w[0].x1;
                overlap_y * 2 >= h && gap <= 3 * w[0].height().max(w[1].height())
            });
            if same_row {
                if let Some(union) = union_rect(&boxes) {
                    return Group { boxes: vec![union], ..g.clone() };
                }
            }
            g.clone()
        })
        .collect()
}

/// 同列重複段吸收（規格圖/攜帶圖實例）：OCR 依顏色把一行拆成白標籤段＋
/// 橘數字/橘字尾段，其中一段的譯文是整行、另一段（常被判 unchanged，
/// 例：橘「50」「簡單」「攜帶方便」）的文字已包含在整行譯文裡。
/// 不吸收的話：保留段像素被還原、整行譯文又重畫一份＝雙層殘影，
/// 且整行段只量到標籤高、數字畫得比原字小又低。
/// 吸收＝整行段框擴成聯集（擦字涵蓋兩段、量測含大字），被吸收段改
/// unchanged 不再重畫；2026 這種譯文不含它的保留段不受影響。
fn absorb_duplicate_segments(groups: &[Group]) -> Vec<Group> {
    let mut out = groups.to_vec();
    for b in 0..groups.len() {
        let bt = compact_text(&groups[b].zh);
        if bt.is_empty() || groups[b].boxes.is_empty() || !groups[b].pieces.is_empty() {
            continue;
        }
        let Some(bb) = union_rect(&groups[b].boxes) else {
            continue;
        };
        for a in 0..groups.len() {
            if a == b {
                continue;
            }
            let g = &groups[a];
            let at = compact_text(&g.zh);
            // 碎段文字已含在整行譯文裡；或碎段是保留的數字/單位段、整行
            // 譯文也有數字（OCR 碎段文字跟譯文寫法不同，例：「50mm」對
            // 「約50mm」含得住、「5O」含不住）也吸收。2026 這種鄰段譯文
            // 沒數字的保留段不吸收，照舊保護。
            let numeric_fragment = groups[b].unchanged
                && bt.chars().any(|c| c.is_ascii_digit())
                && at.chars().any(|c| c.is_ascii_digit());
            if g.unchanged || g.boxes.is_empty() || !g.pieces.is_empty() || g.slant.is_some()
                || at.len() <= bt.len() || !(at.contains(&bt) || numeric_fragment)
            {
                continue;
            }
            // P7h：多行段落（框不只一個，同列的框已在 collapse_same_row_boxes 併好）不吸收：
            // 聯集框高是好幾行，距離上限跟著放大，左邊別欄的「，」被吸進來，框伸進照片、前兩行沒畫（圖 5「長期保存…」）
            if out[a].boxes.len() > 1 {
                continue;
            }
            // 已吸收過碎段的整行段用目前聯集框續算，多個碎段全吸收
            let Some(ab) = union_rect(&out[a].boxes) else {
                continue;
            };
            let overlap_y = ab.y1.min(bb.y1) - ab.y0.max(bb.y0);
            let h = ab.height().min(bb.height()).max(1);
            let gap = (bb.x0 - ab.x1).max(ab.x0 - bb.x1);
            // 標籤框到數字框的間距常有兩三個字寬（約＋空白）：上限太嚴
            // 就不吸收，整行譯文塞進標籤小框縮成小字、數字留殘影（圖10）
            if overlap_y * 2 < h || gap > 4 * ab.height().max(bb.height()) {
                continue;
            }
            // 吸收：聯集框＋字框合併（混排照原大小：標籤小、數字大）
            let union = Rect {
                x0: ab.x0.min(bb.x0),
                y0: ab.y0.min(bb.y0),
                x1: ab.x1.max(bb.x1),
                y1: ab.y1.max(bb.y1),
            };
            let mut glyphs = out[a].glyphs.clone();
            if glyphs.is_empty() && (bb.height() as f32) > ab.height() as f32 * 1.15 {
                // 標籤段沒有逐字框：依譯文單位合成，標籤單位用標籤高、
                // 被吸收的數字/字尾單位用它自己的框高，混排才照原比例
                let mut x = ab.x0;
                let unit_w = (ab.width() / at.chars().count().max(1) as i32).max(1);
                let mut chars = at.chars().peekable();
                while let Some(c) = chars.next() {
                    let mut unit = c.to_string();
                    if c.is_ascii_alphanumeric() {
                        // 數字與單位字母分開：「50mm」整串用數字框高會把
                        // mm 也放大、寬度膨脹逼整列縮小；原圖 mm 跟標籤一樣大
                        while chars
                            .peek()
                            .is_some_and(|n| n.is_ascii_alphanumeric() && n.is_ascii_digit() == c.is_ascii_digit())
                        {
                            unit.push(chars.next().unwrap());
                        }
                    }
                    let rect = if unit.contains(&bt) || bt.contains(&unit) && unit.chars().any(|c| c.is_ascii_digit()) {
                        bb
                    } else {
                        Rect { x0: x, y0: ab.y0, x1: x + unit_w, y1: ab.y1 }
                    };
                    glyphs.push(mixed::GlyphBox { t: unit, rect });
                    x += unit_w;
                }
            } else {
                glyphs.extend(groups[b].glyphs.iter().cloned());
                if groups[b].glyphs.is_empty() && !glyphs.is_empty() {
                    glyphs.push(mixed::GlyphBox { t: groups[b].zh.clone(), rect: bb });
                }
                glyphs.sort_by_key(|gl| gl.rect.x0);
            }
            out[a].boxes = vec![union];
            out[a].glyphs = glyphs;
            out[b].unchanged = true;
            break;
        }
    }
    out
}


/// 保留段（2026）落在鄰段框內、鄰段譯文不含它時，把鄰段框裁到保留段
/// 旁邊：否則譯文從框左緣畫起蓋掉 2026，擦字也把紅筆刷帶抹糊
fn trim_around_kept(groups: &[Group]) -> Vec<Group> {
    groups
        .iter()
        .map(|g| {
            if g.unchanged || g.boxes.len() != 1 || !g.pieces.is_empty() {
                return g.clone();
            }
            let mut b = g.boxes[0];
            for o in groups.iter().filter(|o| o.unchanged && o.boxes.len() == 1) {
                let k = o.boxes[0];
                let overlap_y = b.y1.min(k.y1) - b.y0.max(k.y0);
                if overlap_y * 2 < b.height().min(k.height())
                    || compact_text(&g.zh).contains(&compact_text(&o.zh))
                {
                    continue;
                }
                if k.x0 <= b.x0 + b.height() / 2 && k.x1 > b.x0 && k.x1 < b.x1 - b.height() / 2 {
                    b.x0 = k.x1 + 2;
                } else if k.x1 >= b.x1 - b.height() / 2 && k.x0 < b.x1 && k.x0 > b.x0 + b.height() / 2 {
                    b.x1 = k.x0 - 2;
                }
            }
            Group { boxes: vec![b], ..g.clone() }
        })
        .collect()
}

/// 審查 P19 r1 問題 1：不可擦的位置（範圍旁沒翻的字、數字後的單位）只看自己這段的原文，
/// 同一行被拆成兩段時會把下一段要翻的字（例：「サイズ約5cm」旁「2026年モデル」的「2026」）也保護起來。
/// 壓到其他要翻譯的段的字框就丟掉：那些字由那一段自己擦、自己畫
fn drop_keep_over_others(groups: &[Group]) -> Vec<Group> {
    // 被其他段的框蓋住超過自己面積一半才算壓到（只是邊緣碰到下一行大標題的框不算：圖 8「2026」貼著「熊撃退スプレー」）。
    // 保護的字與旁邊的空隙是邊貼邊的兩塊：只拿字判斷（合在一起時空隙寬、字窄，比例到不了一半：審查 P19 r2 問題 1），
    // 字丟了，貼著它的空隙跟著丟
    let covered = |k: &Rect, b: &Rect| {
        let area = (k.x1.min(b.x1) - k.x0.max(b.x0)).max(0) * (k.y1.min(b.y1) - k.y0.max(b.y0)).max(0);
        area * 2 > k.width().max(1) * k.height().max(1)
    };
    let touches = |a: &Rect, b: &Rect| (a.x1 == b.x0 || b.x1 == a.x0) && a.y0 == b.y0 && a.y1 == b.y1;
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let over: Vec<bool> = g
                .keep
                .iter()
                .map(|k| {
                    groups
                        .iter()
                        .enumerate()
                        .any(|(j, o)| j != i && !o.unchanged && o.boxes.iter().any(|b| covered(k, b)))
                })
                .collect();
            let gone = |k: &Rect| g.keep.iter().zip(&over).any(|(d, &o)| o && (d == k || touches(k, d)));
            let keep = g.keep.iter().filter(|k| !gone(k)).copied().collect();
            Group { keep, ..g.clone() }
        })
        .collect()
}

/// 每組的框換成緊貼筆畫的框（OCR 框偏移、大約範圍分行）；範圍內找不到字的組 boxes 變空
pub fn refine(original: &RgbaImage, groups: &[Group]) -> Vec<Group> {
    let groups = &drop_keep_over_others(&trim_around_kept(&absorb_duplicate_segments(&collapse_same_row_boxes(groups))));
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            // 斜字、合成一行的標題：框直接用 OCR 每個字的位置（貼筆畫會被別色的字帶偏，例：「母の日」只剩墨綠的「の」）
            let boxes =
                if !g.pieces.is_empty() || g.unchanged || g.slant.is_some() || g.run.is_some() {
                g.boxes.clone()
            } else if g.region {
                    g.boxes
                        .iter()
                        .flat_map(|b| glyph::rows_in_region(original, b))
                        .collect()
            } else {
                let others: Vec<Rect> = groups
                    .iter()
                    .enumerate()
                        .flat_map(|(j, o)| {
                            o.boxes
                                .iter()
                                .filter(move |_| {
                                    j != i
                                        && !(o.unchanged
                                            && compact_text(&g.zh)
                                                .contains(&compact_text(&o.zh)))
                                })
                                .chain(&o.keep)
                                .copied()
                        })
                    .collect();
                    g.boxes
                        .iter()
                        .map(|b| {
                            glyph::clip_to_neighbours(glyph::refine_line(original, b), b, &others)
                        })
                        .collect()
            };
            trimmed_group(g, boxes)
        })
        .collect()
}

/// P26：貼筆畫會把字兩旁同色的裝飾（標題兩側的「＼ ／」）也收進框、跟著擦掉；
/// 有每個字的 OCR 框時，超出頭尾字太多的部分切掉並設為不可擦。
/// 只限大字標題：小字行尾常是 OCR 沒認出、歸到下一段的字（B0G2HHNF2D 圖 9「で」），
/// 數字後面的單位（carry）也不是裝飾
fn trimmed_group(g: &Group, boxes: Vec<Rect>) -> Group {
    let trim = g.carry.is_none();
    let (boxes, extra_keep): (Vec<Rect>, Vec<Vec<Rect>>) = boxes
        .into_iter()
        .map(|b| if trim { trim_to_glyphs(b, &g.glyphs) } else { (b, Vec::new()) })
        .unzip();
    Group {
        boxes,
        region: false,
        keep: g.keep.iter().copied().chain(extra_keep.into_iter().flatten()).collect(),
        ..g.clone()
    }
}

/// 框超出頭尾字（OCR 每個字的框）這麼多字高以上，才算收進了旁邊的裝飾
const GLYPH_OVERRUN: f32 = 0.5;
/// 切回頭尾字時留的邊（字高的比例；OCR 字框可能略窄）
const GLYPH_MARGIN: f32 = 0.125;

/// 框切回頭尾字的範圍；切掉的部分回傳為不可擦的位置。沒有同列的字框、不是大字、或沒超出太多就照舊
fn trim_to_glyphs(b: Rect, glyphs: &[mixed::GlyphBox]) -> (Rect, Vec<Rect>) {
    let row: Vec<&Rect> = glyphs
        .iter()
        .map(|g| &g.rect)
        .filter(|r| r.y0 < b.y1 && b.y0 < r.y1)
        .collect();
    let (Some(gx0), Some(gx1), Some(h)) = (
        row.iter().map(|r| r.x0).min(),
        row.iter().map(|r| r.x1).max(),
        mixed::median_height(glyphs),
    ) else {
        return (b, Vec::new());
    };
    if h < mask::BIG_TEXT {
        return (b, Vec::new());
    }
    let over = (h as f32 * GLYPH_OVERRUN) as i32;
    let margin = (h as f32 * GLYPH_MARGIN) as i32;
    let left = (gx0 - b.x0 > over).then(|| Rect { x1: gx0 - margin, ..b });
    let right = (b.x1 - gx1 > over).then(|| Rect { x0: gx1 + margin, ..b });
    let trimmed = Rect {
        x0: left.map_or(b.x0, |r| r.x1),
        x1: right.map_or(b.x1, |r| r.x0),
        ..b
    };
    (trimmed, left.into_iter().chain(right).collect())
}

/// 每組的字色與每個框的字色
pub struct Colors {
    pub main: Vec<[u8; 3]>,
    pub per_box: Vec<Vec<[u8; 3]>>,
    /// 原字筆畫粗（筆畫佔字框 HEAVY_COVERAGE 以上）
    pub heavy: Vec<bool>,
    /// 裁示 56：原字筆畫細（細體），畫字用細體
    pub light: Vec<bool>,
    /// 裁示 56：混色行的數字筆畫粗，數字用粗體
    pub number_bold: Vec<bool>,
    /// 每組的第二種字色（混色行數字色）
    pub second: Vec<Option<[u8; 3]>>,
    /// 每組實測原字墨跡高與筆畫中心（量測制）
    pub measured: Vec<(Option<f32>, Option<f32>)>,
    /// 裁示 60：照片大字的 LaMa 修補失敗（改用舊修補）的原因；None＝沒失敗或沒用到
    pub repair_failed: Option<String>,
    /// 裁示 66：受保護或接回的裝飾線（標題下的筆刷線）＝255；收尾括號不壓在上面
    pub decorations: GrayImage,
}

/// 原字筆畫佔字框的比例到這裡就算粗體（實測：粗體 0.21～0.38、明體細字 0.14～0.15；「各種4袋入り」0.38，Claude 判成細體）
const HEAVY_COVERAGE: f32 = 0.25;

/// 裁示 56：筆畫寬÷字高的門檻（實測 Noto Sans TC 細體約 0.06、一般 0.08～0.09、粗體 0.14～0.20；
/// 取中點。B0HFJBNHFL 圖 7 原圖：細副標 0.077、粗標題 0.12～0.15）
const BOLD_STROKE: f32 = 0.1275;
const LIGHT_STROKE: f32 = 0.0725;
/// 混色行的數字筆畫寬至少是標籤的這個倍數就用粗體
const NUMBER_BOLD_RATIO: f32 = 1.6;

/// 原字筆畫粗的組改用粗體（只會細→粗；表格本來就粗體）
pub fn with_weights(groups: &[Group], heavy: &[bool], light: &[bool], number_bold: &[bool]) -> Vec<Group> {
    groups
        .iter()
        .zip(heavy.iter().chain(std::iter::repeat(&false)))
        .zip(light.iter().chain(std::iter::repeat(&false)))
        .zip(number_bold.iter().chain(std::iter::repeat(&false)))
        .map(|(((g, h), l), n)| Group {
            number_bold: *n,
            bold: g.bold || *h,
            light: *l && !(g.bold || *h),
            ..g.clone()
        })
        .collect()
}

/// 把擦字實測的原字高/中心填進各組（量測制：字級照量的，不照框高推估）
pub fn with_measured(groups: &[Group], measured: &[(Option<f32>, Option<f32>)]) -> Vec<Group> {
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let (h, c) = measured.get(i).copied().unwrap_or((None, None));
            Group {
                ink_height: h.or(g.ink_height),
                ink_center: c.or(g.ink_center),
                ..g.clone()
            }
        })
        .collect()
}

/// 把擦字取樣的第二字色填進各組（畫字時數字照原色）
pub fn with_second_colors(groups: &[Group], second: &[Option<[u8; 3]>]) -> Vec<Group> {
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| Group {
            second_color: second.get(i).copied().flatten().or(g.second_color),
            ..g.clone()
        })
        .collect()
}

/// 做出遮罩與背景，記下每組的字色（之後改譯文只重畫文字圖層）；`groups` 要先經過 `refine`
/// 混色行的數字（第二種字色）要不要用粗體：筆畫寬÷字高達粗體門檻，或是標籤的 `NUMBER_BOLD_RATIO` 倍以上
fn numbers_bold(label: Option<f32>, numbers: Option<f32>) -> bool {
    numbers.is_some_and(|s| s >= BOLD_STROKE || label.is_some_and(|l| s >= l * NUMBER_BOLD_RATIO))
}

pub fn erase(original: &RgbaImage, groups: &[Group]) -> (GrayImage, RgbaImage, Colors) {
    let (w, h) = original.dimensions();
    let mut mask = GrayImage::new(w, h);
    let mut per_box = Vec::new();
    let mut marks_bg = Vec::new();
    let mut shadow_flat: Vec<(Rect, [u8; 3], [u8; 3])> = Vec::new();
    let mut heavy = Vec::new();
    let mut light = Vec::new();
    let mut number_bold = Vec::new();
    let mut second = Vec::new();
    let mut measured = Vec::new();
    let main = groups
        .iter()
        .map(|g| {
            if g.unchanged {
                per_box.push(Vec::new());
                marks_bg.push(Vec::new());
                heavy.push(false);
                light.push(false);
                number_bold.push(false);
                second.push(None);
                measured.push((None, None));
                return [0, 0, 0];
            }
            let pad = |i: usize| match g.pieces.get(i) {
                None if g.slant.is_some() => SLANT_PAD,
                None => mask::PAD,
                Some(p) if p.center => TABLE_HEADER_PAD,
                Some(_) => TABLE_PAD,
            };
            // 大小字混排：用一般字（字高中位數）判斷是不是大字標題（「各種4袋入り」被「4」撐高，其他字其實不到大字）
            let line_h = |b: &Rect| mixed::median_height(&g.glyphs).unwrap_or(b.height());
            let dense = g.text_px;
            let marks: Vec<mask::BoxMask> = g
                .boxes
                .iter()
                .enumerate()
                .map(|(i, b)| match dense {
                    // P7f：原文是多行字擠在一個框裡：只擦字，不擦框內的箭頭、格線、底牌
                    // 字高用推回的原字級：框高是多行合起來的，當字高會誤用大標題的擦法（擦掉框內的大括號）
                    Some(px) => mask::mark_text_strict(original, b, pad(i), px as i32, px, &mut mask),
                    None => mask::mark_text_sized(original, b, pad(i), line_h(b), &mut mask),
                })
                .collect();
            // 裁示 59：數字後面的單位一起擦（筆畫畫完字後搬到數字後面，見 carry_units）
            if let Some(c) = g.carry {
                mask::mark_text_sized(original, &c, mask::PAD, line_h(&c), &mut mask);
            }
            per_box.push(table_text_colors(g, &marks));
            marks_bg.push(marks.iter().map(|m| m.background).collect::<Vec<_>>());
            shadow_flat.extend(marks.iter().filter_map(|m| m.flat_shadow.map(|r| (r, m.background, m.text_color))));
            // 大小字混排的行框被大字撐高，其他字上方是空的；改用每個字自己的框算面積
            let area: i32 = if g.glyphs.is_empty() {
                g.boxes.iter().map(|b| b.width() * b.height()).sum()
            } else {
                g.glyphs
                    .iter()
                    .map(|b| b.rect.width() * b.rect.height())
                    .sum()
            };
            let ink: usize = marks.iter().map(|m| m.pixels).sum();
            // 裁示 56：粗細看筆畫寬÷字高（擦字遮罩是擴張過的，覆蓋率會把細字判成粗體：圖 7 細副標 0.32 被畫成粗體）；
            // 量不到筆畫寬才退回覆蓋率
            let mut strokes: Vec<f32> = marks.iter().filter_map(|m| m.stroke).collect();
            strokes.sort_by(f32::total_cmp);
            match strokes.get(strokes.len() / 2) {
                Some(&s) => {
                    heavy.push(s >= BOLD_STROKE);
                    light.push(s < LIGHT_STROKE);
                }
                None => {
                    heavy.push(area > 0 && ink as f32 / area as f32 >= HEAVY_COVERAGE);
                    light.push(false);
                }
            }
            // 混色行的數字（第二種字色）另外量：比標籤粗就用粗體畫（圖 3 規格列：細標籤＋粗橘數字）
            let mut seconds: Vec<f32> = marks.iter().filter_map(|m| m.second_stroke).collect();
            seconds.sort_by(f32::total_cmp);
            // 裁示 58：數字筆畫寬是標籤的 1.6 倍以上也算粗（圖 3「2%」0.125 只差門檻一點，但標籤 0.071，明顯比標籤粗）
            number_bold.push(numbers_bold(strokes.get(strokes.len() / 2).copied(), seconds.get(seconds.len() / 2).copied()));
            second.push(marks.iter().filter_map(|m| m.second_color).next());
            // 量測制：各框實測墨跡高取中位數，中心取墨跡最高那框的
            let mut hs: Vec<f32> = marks.iter().filter_map(|m| m.ink_height).collect();
            hs.sort_by(f32::total_cmp);
            let ink_h = hs.get(hs.len() / 2).copied();
            let ink_c = marks
                .iter()
                .filter(|m| m.ink_height.is_some())
                .max_by_key(|m| m.pixels)
                .and_then(|m| m.ink_center);
            measured.push((ink_h, ink_c));
            // 組的字色取筆畫最多的那個框（避免框內只有標點時取色偏掉）
            marks
                .iter()
                .max_by_key(|m| m.pixels)
                .map(|m| m.text_color)
                .unwrap_or([0, 0, 0])
        })
        .collect();
    // 項目符號、譯文同原文的段（例：2026）不擦：鄰段擦字外擴碰到也清掉，
    // 否則保留的原文被擦糊（紅筆刷帶上的 2026）
    // 重複區塊：unchanged 段與要翻譯的段同位置重疊時，保護會擋住擦字
    // （「10万本」未擦、「萬瓶」疊上），這種 unchanged 框不保護
    // 保留段被「涵蓋」而放棄保護的條件（2026 消失實例）：鄰段框把保留段
    // 整個包住不算——鄰段譯文不含保留文字（改良款不含 2026）時必須保護；
    // 只有譯文已包含保留文字（重畫一份，例：整行譯文含橘數字），或兩框
    // 大小相近、同位置重複區塊，才放棄保護讓它被擦掉
    let covered = |b: &Rect, zh: &str| {
        let bt = compact_text(zh);
        groups.iter().filter(|g| !g.unchanged).any(|g| {
            let duplicate = !bt.is_empty() && compact_text(&g.zh).contains(&bt);
            g.boxes.iter().any(|c| {
                let overlap = (b.x1.min(c.x1) - b.x0.max(c.x0)).max(0)
                    * (b.y1.min(c.y1) - b.y0.max(c.y0)).max(0);
                let b_area = b.width().max(1) * b.height().max(1);
                let c_area = c.width().max(1) * c.height().max(1);
                overlap * 4 >= b_area * 3 && (duplicate || overlap * 4 >= c_area * 3)
            })
        })
    };
    let keep_boxes: Vec<Rect> = groups
        .iter()
        .flat_map(|g| {
            g.keep.iter().copied().chain(if g.unchanged {
                g.boxes.iter().copied().filter(|b| !covered(b, &g.zh)).collect()
            } else {
                Vec::new()
            })
        })
        .collect();
    for k in &keep_boxes {
        for y in k.y0.max(0)..k.y1.min(h as i32) {
            for x in k.x0.max(0)..k.x1.min(w as i32) {
                mask.put_pixel(x as u32, y as u32, image::Luma([0]));
            }
        }
    }
    let colors = Colors {
        main,
        per_box,
        heavy,
        light,
        number_bold,
        second,
        measured,
        repair_failed: None,
        decorations: GrayImage::new(0, 0),
    };
    let shadow_tones: Vec<(Rect, [u8; 3], [u8; 3])> = shadow_flat
        .iter()
        .flat_map(|&(r, bg, text)| shadow_columns(original, &mask, &r, bg).into_iter().map(move |(c, tone)| (c, tone, text)))
        .collect();
    let flat = flat_fills(original, groups, &marks_bg);
    let boxes: Vec<Rect> = groups
        .iter()
        .flat_map(|g| g.boxes.iter().copied())
        .collect();
    let soft: Vec<Rect> = shadow_flat.iter().map(|(r, _, _)| *r).collect();
    let (mut background, bridged) = inpaint::inpaint_with_bridges(original, &mask, &boxes, &soft);
    // P23 審查觀察（圖 2 暗色長方塊）：平底色先塗，照片段再交給 AI 蓋過去；
    // 以前塗在 AI 之後，AI 修好的暗樹林又被整塊蓋成單色
    paint_flat(&mut background, &mask, &flat);
    clamp_to_tone(&mut background, original, &mask, &bridged, &shadow_tones);
    // 裁示 60：照片上的大字改用 LaMa 修補；失敗就保留上面的舊修補，原因記下來給畫面列警告
    let stretches = photo_boxes(original, groups);
    let photo_boxes: Vec<(Rect, i32)> = stretches.iter().map(|s| (s.b, s.line_h)).collect();
    let regions = |dim: bool| -> Vec<Rect> {
        stretches
            .iter()
            .filter(|s| s.dim == dim)
            .map(|s| s.b.expand_by(mask::PAD + s.line_h * 2 / 5))
            .fold(Vec::new(), merge_overlapping)
    };
    let (dim, bright) = (regions(true), regions(false));
    let mut colors = colors;
    colors.decorations = GrayImage::from_fn(w, h, |x, y| {
        let deco = mask.get_pixel(x, y).0[0] == inpaint::PROTECTED || bridged.get_pixel(x, y).0[0] == 255;
        Luma([if deco { 255 } else { 0 }])
    });
    if !stretches.is_empty() {
        // 暗照片先補、遮罩放寬（否則模型在暗底上照字形畫出淡黃細線）；亮照片後補、遮罩不放寬（熊毛邊才接得上），重疊處以亮的為準
        let both = lama::inpaint(&background, &mask, &dim, lama::DIM_GROW).and_then(|d| lama::inpaint(&d, &mask, &bright, 0));
        match both {
            Ok(repaired) => {
                // P7j：外框字的框裡全用 AI 修補（外框、陰影在舊修補沒動到，會被當裝飾放回）
                let outlined: Vec<Rect> = groups.iter().filter_map(|g| g.outline.map(|o| o.area)).collect();
                background = keep_decorations(&repaired, &background, original, &mask, &photo_boxes, &outlined);
            }
            Err(e) => colors.repair_failed = Some(format!("照片大字的 AI 修補失敗，改用一般修補（{e:#}）")),
        }
    }
    // 保留段（2026 等）像素原樣還原：鄰段擦字擴張/修補不許碰（裁示）
    for k in &keep_boxes {
        for y in k.y0.max(0)..k.y1.min(h as i32) {
            for x in k.x0.max(0)..k.x1.min(w as i32) {
                background.put_pixel(x as u32, y as u32, *original.get_pixel(x as u32, y as u32));
            }
        }
    }
    (mask, background, colors)
}

/// 裁示 60：照片上的大字與字高：框高（混排用一般字高）達大字門檻的框裡，上下背景是照片的小段（`photo::photo_stretches`）。
/// 修補範圍是框往外放寬擦字外擴（PAD＋字高 1/5）再加陰影（字高 1/5），重疊的併成一個
fn photo_boxes(original: &RgbaImage, groups: &[Group]) -> Vec<photo::PhotoStretch> {
    let all_boxes: Vec<Rect> = groups.iter().flat_map(|g| g.boxes.iter().copied()).collect();
    let all_boxes = &all_boxes;
    let measured = groups
        .iter()
        .filter(|g| !g.unchanged && g.pieces.is_empty())
        .flat_map(|g| {
            let line_h = |b: &Rect| mixed::median_height(&g.glyphs).unwrap_or(b.height());
            g.boxes
                .iter()
                // P26：小字也交給照片修補（營火照片上的第二行小字留下糊塊），
                // 但橘標籤等底牌上的小字照舊，否則標籤形狀被 AI 修補改掉
                .filter(move |b| line_h(b) >= mask::BIG_TEXT || !mask::on_plate(original, b))
                .map(move |b| {
                    if line_h(b) >= mask::BIG_TEXT {
                        photo::measure(original, b, line_h(b))
                    } else {
                        photo::measure_small(original, b, line_h(b), all_boxes)
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    // P7j：外框字（獎牌）擦字後整框用照片修補（使用者裁示：金底用照片 AI 修補）
    let outlined = groups.iter().filter_map(|g| {
        let line_h = g.text_px.map_or(g.boxes[0].height(), |p| p.round() as i32);
        g.outline.map(|o| photo::PhotoStretch { b: o.area, line_h, dim: false })
    });
    photo::photo_regions(&measured).into_iter().chain(outlined).collect()
}

/// 字框外、舊修補原樣放回的裝飾（遮罩內、跟原圖一模一樣的像素：標題下的山形、盾牌圖示）照舊保留；
/// LaMa 會把它們當成字一起補掉（B0HFJBNHFL 圖 10 山形、圖 12 盾牌被吃掉一角）。
/// 字框內的不保留：舊修補也會把熊毛、筆刷邊當裝飾放回，那正是要 LaMa 修掉的橫條（圖 7「素」後面、圖 13 筆刷上緣）。
/// 框邊不一刀切：框內靠邊一段由原圖慢慢過渡到 AI 修補（`ai_weight`）
fn keep_decorations(repaired: &RgbaImage, old: &RgbaImage, original: &RgbaImage, mask: &GrayImage, boxes: &[(Rect, i32)], all_ai: &[Rect]) -> RgbaImage {
    RgbaImage::from_fn(repaired.width(), repaired.height(), |x, y| {
        let (o, r) = (original.get_pixel(x, y), repaired.get_pixel(x, y));
        let shadow = luma(o) + SHADOW_DARKER < luma(r) && boxes.iter().any(|(b, line_h)| near_box(b, *line_h, x as i32, y as i32));
        let in_ai = all_ai.iter().any(|b| (b.x0..b.x1).contains(&(x as i32)) && (b.y0..b.y1).contains(&(y as i32)));
        let restored = mask.get_pixel(x, y).0[0] > 0 && old.get_pixel(x, y) == o && !shadow && !in_ai;
        if !restored {
            return *r;
        }
        let w = boxes.iter().map(|(b, line_h)| ai_weight(b, *line_h, x as i32, y as i32)).fold(0.0_f32, f32::max);
        image::Rgba(std::array::from_fn(|c| (o.0[c] as f32 + (r.0[c] as f32 - o.0[c] as f32) * w).round() as u8))
    })
}

/// 比 AI 修補暗這麼多（亮度）的原圖像素是日文字的陰影，不放回（P23 r3：圖 7 熊毛上的暗色階梯）。
/// 要保留的裝飾（山形、盾牌）都比補出來的背景亮
const SHADOW_DARKER: u32 = 24;

fn luma(p: &image::Rgba<u8>) -> u32 {
    (p.0[0] as u32 * 299 + p.0[1] as u32 * 587 + p.0[2] as u32 * 114) / 1000
}

/// AI 修補的比重：框外 0（保留原圖）；框內離邊越遠越大，進框 `FEATHER` 以上（字高 1/5，至少 8px）全用 AI。
/// P23 r3：原本框邊一刀切，原圖熊毛清楚、AI 補的較糊，邊上成一條直線與橫的階梯（使用者 12-14「直線真的太明顯」）
/// 字的陰影只會在框裡或框外一個過渡寬度內；更遠、比 AI 結果暗的是深色裝飾，要放回原圖（P23 審查觀察）
fn near_box(b: &Rect, line_h: i32, x: i32, y: i32) -> bool {
    let outside = (b.x0 - x).max(x - (b.x1 - 1)).max(b.y0 - y).max(y - (b.y1 - 1));
    outside <= (line_h / 5).max(8)
}

fn ai_weight(b: &Rect, line_h: i32, x: i32, y: i32) -> f32 {
    let inside = (x - b.x0).min(b.x1 - 1 - x).min(y - b.y0).min(b.y1 - 1 - y);
    let feather = (line_h / 5).max(8);
    (inside as f32 / feather as f32).clamp(0.0, 1.0)
}

/// 重疊的範圍併成一個（同一塊背景只修一次；圖 13「緊急時の／対策を／サポート」三框互相重疊）
fn merge_overlapping(mut acc: Vec<Rect>, r: Rect) -> Vec<Rect> {
    let overlaps = |a: &Rect, b: &Rect| a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1;
    let mut merged = r;
    while let Some(k) = acc.iter().position(|a| overlaps(a, &merged)) {
        let a = acc.remove(k);
        merged = Rect { x0: a.x0.min(merged.x0), y0: a.y0.min(merged.y0), x1: a.x1.max(merged.x1), y1: a.y1.max(merged.y1) };
    }
    acc.push(merged);
    acc
}

/// 畫文字圖層；回傳圖層與排不下的組
/// 回傳文字圖層與放不下（沒畫）的組序號（依序號比對：兩段譯文相同時不會互相連累）
pub fn render_text(
    size: (u32, u32),
    groups: &[Group],
    colors: &[[u8; 3]],
    fonts: &Fonts,
) -> Result<(RgbaImage, Vec<usize>)> {
    render_text_over(size, groups, colors, fonts, None)
}

/// 同 `render_text`；`mask` 是裝飾線（255，`Colors::decorations`）：收尾括號不壓在上面（裁示 66）
pub fn render_text_over(
    size: (u32, u32),
    groups: &[Group],
    colors: &[[u8; 3]],
    fonts: &Fonts,
    mask: Option<&GrayImage>,
) -> Result<(RgbaImage, Vec<usize>)> {
    let mut layer = RgbaImage::new(size.0, size.1);
    let mut overflow = Vec::new();
    let mut runs_done = Vec::new();
    // 同列緊接的段合成一行、上下相鄰的段落行字級一致（序號不變，overflow 照舊對應 groups）
    // 先清單正規化再合併同列段：碎段先被標成 run 的話清單正規化會
    // 跳過它們，字級一致/中位墨跡高套不到碎段列（圖10）
    let groups = &paragraph::auto_runs(&paragraph::normalize_lists(
        &paragraph::clip_to_glyph_span(groups),
    ));
    let caps = paragraph::caps(groups, fonts);
    for (i, (g, color)) in groups.iter().zip(colors).enumerate() {
        if g.unchanged {
            continue;
        }
        let font = fonts.for_group(g)?;
        if let Some(run) = g.run {
            if !runs_done.contains(&run) {
                runs_done.push(run);
                overflow.extend(runs::draw(&mut layer, fonts, groups, colors, i, caps[i]));
            }
            continue;
        }
        if let Some(deg) = g.slant {
            if !slant::draw(&mut layer, &font, &g.zh, &g.boxes, deg, *color) {
                overflow.push(i);
            }
            continue;
        }
        if !g.pieces.is_empty() {
            // 表格：每格各畫各的；任一格放不下就整組列為排不下
            for (k, (piece, rect)) in g.pieces.iter().zip(&g.boxes).enumerate() {
                let align = if piece.center {
                    Align::Center
                } else {
                    Align::Left
                };
                let c = g.box_colors.get(k).copied().unwrap_or(*color);
                match typeset::layout(&font, &piece.text, std::slice::from_ref(rect), align) {
                    Some(layout) => typeset::draw(&mut layer, &font, &layout, c),
                    None if !overflow.contains(&i) => overflow.push(i),
                    None => {}
                }
            }
            continue;
        }
        // 大小字混排（例：「各種4袋入り」的「4」大一號）；排不下就退回一般排字
        let mixed = match (g.boxes.as_slice(), g.glyphs.is_empty()) {
            // 已存的舊資料可能有不算混排的字框：畫的時候再判一次
            ([line], false) if mixed::is_mixed(&g.glyphs) => {
                mixed::layout_capped(&font, &g.zh, line, &g.glyphs, g.align, caps[i], g.ink_height)
            }
            _ => None,
        };
        if let Some(ring) = g.outline {
            if !two_tone::draw(&mut layer, &font, g, *color, ring) {
                overflow.push(i);
            }
            continue;
        }
        // P7f：第一輪放不下、改用多行擠一框排法的段（見 density::second_pass）：照原文字數推回的字級分行排
        let dense = g.text_px.and_then(|_| {
            // 段落字級一致是用框高分群，框高在這裡不準（多行擠一框），不套用
            density::layout(&font, &g.zh, &g.boxes, g.align, mixed::glyph_cap(&g.glyphs), g.ja_em.unwrap_or(0.0), density::Fit { text_px: g.text_px, plate: &g.plate })
        });
        match dense.or(mixed).or_else(|| {
            typeset::layout_measured(
                &font,
                &g.zh,
                &g.boxes,
                g.align,
                caps[i].min(mixed::glyph_cap(&g.glyphs)),
                g.ink_height,
                g.ink_center,
            )
        })
        {
            Some(layout) => {
                let layout = mask.map_or_else(|| layout.clone(), |m| lift::above_decorations(&font, &layout, m));
                match g.outline {
                    Some(ring) => outline::draw(&mut layer, &font, &layout, *color, ring.color),
                    None => typeset::draw_colored(&mut layer, (&font, &fonts.for_numbers(g)?), &layout, *color, g.second_color),
                }
            }
            None => overflow.push(i),
        }
    }
    Ok((layer, overflow))
}

/// 把去字時取得的每框字色填進各組（表格畫字用）
/// 每個框的字色；表格內容格共用各內容格字色的中位數（貼著深色表頭、框線的格子單獨取色會判反成白字）
fn table_text_colors(g: &Group, marks: &[mask::BoxMask]) -> Vec<[u8; 3]> {
    let own: Vec<[u8; 3]> = marks.iter().map(|m| m.text_color).collect();
    if g.pieces.is_empty() {
        return own;
    }
    let is_body = |i: usize| g.pieces.get(i).is_some_and(|p| !p.center);
    let body = mask::median_color(
        own.iter()
            .enumerate()
            .filter(|(i, _)| is_body(*i))
            .map(|(_, c)| *c)
            .collect(),
    );
    own.iter()
        .enumerate()
        .map(|(i, c)| if is_body(i) { body } else { *c })
        .collect()
}

/// 表格內容格（非表頭）擦掉的位置直接填背景色：底色是平的，用修補抹開會把旁邊的框線、深色表頭帶進來變灰影。
/// 背景色取整張表各內容格背景的中位數（第一列、最後一列外圈貼著深色表頭與框線，單格取色會偏灰）
/// 一欄欄塗平底色時每欄的寬
const FLAT_COLUMN: i32 = 8;

fn flat_fills(
    original: &RgbaImage,
    groups: &[Group],
    backgrounds: &[Vec<[u8; 3]>],
) -> Vec<(Rect, [u8; 3])> {
    // 大字深色平底（攜帶圖標題）：修補會拿橘字暗暈當來源填成橘糊塊，
    // 遮罩內直接填實測背景色
    let dark_big: Vec<(Rect, [u8; 3])> = groups
        .iter()
        .zip(backgrounds)
        .filter(|(g, _)| g.pieces.is_empty() && !g.unchanged)
        .flat_map(|(g, bgs)| {
            g.boxes.iter().zip(bgs.iter()).filter_map(|(b, bg)| {
                let luma = 0.299 * bg[0] as f32 + 0.587 * bg[1] as f32 + 0.114 * bg[2] as f32;
                let sat = bg.iter().max().unwrap_or(&0) - bg.iter().min().unwrap_or(&0);
                // 裁示 56：框周圍是照片（熊毛、樹林）就不塗：整塊單色就是使用者看到的深色方塊，交給一般修補
                (b.height() >= 80 && luma < 80.0 && sat < 60 && !inpaint::ring_is_textured(original, b))
                    .then_some((b.expand_by(mask::PAD), *bg))
            })
            .flat_map(|(r, _)| flat_segments(original, &r))
            .collect::<Vec<_>>()
        })
        .collect();
    let table: Vec<(Rect, [u8; 3])> = groups
        .iter()
        .zip(backgrounds)
        .flat_map(|(g, bgs)| {
            let body: Vec<(Rect, [u8; 3])> = g
                .pieces
                .iter()
                .zip(&g.boxes)
                .zip(bgs)
                .filter(|((p, _), _)| !p.center)
                .map(|((_, b), c)| (*b, *c))
                .collect();
            let color = mask::median_color(body.iter().map(|(_, c)| *c).collect());
            let headers: Vec<Rect> = g
                .pieces
                .iter()
                .zip(&g.boxes)
                .filter(|(p, _)| p.center)
                .map(|(_, b)| *b)
                .collect();
            body.into_iter()
                .map(move |(b, _)| (b.expand_by(TABLE_PAD), color))
                .chain(headers.into_iter().flat_map(|b| header_rows(original, &b)))
                .collect::<Vec<_>>()
        })
        .collect();
    dark_big.into_iter().chain(table).collect()
}

/// 表頭格逐列填色：取同一列、格子左右外側幾個像素的中位數。表頭第二行常壓在深色表頭與白色內容的交界，
/// 用修補抹開會把深色與白色混成灰（使用者回報：表頭與內容糊在一起）
fn header_rows(original: &RgbaImage, b: &Rect) -> Vec<(Rect, [u8; 3])> {
    let (w, h) = original.dimensions();
    let r = b.expand_by(TABLE_HEADER_PAD);
    (r.y0.max(0)..r.y1.min(h as i32))
        .map(|y| {
            let side =
                (r.x0 - HEADER_SAMPLE - 1..r.x0 - 1).chain(r.x1 + 1..r.x1 + HEADER_SAMPLE + 1);
            let samples = side
                .filter(|x| *x >= 0 && *x < w as i32)
                .map(|x| {
                    let p = original.get_pixel(x as u32, y as u32).0;
                    [p[0], p[1], p[2]]
                })
                .collect();
            (
                Rect {
                    x0: r.x0,
                    y0: y,
                    x1: r.x1,
                    y1: y + 1,
                },
                mask::median_color(samples),
            )
        })
        .collect()
}

/// 表頭逐列填色時，格子左右各取幾個像素
const HEADER_SAMPLE: i32 = 4;

/// 裁示 57：框周圍大致平坦，但字後面的底色左右不同（圖 2「安全な距離を確保」左段壓暗、右段透出樹林）：
/// 整框塗同一個顏色，右段就是深色方塊。改成一欄欄塗，每欄用它上下兩條（左右各半個字高內）的顏色；
/// 上下條是照片紋理的欄不塗，交給一般修補
fn flat_segments(original: &RgbaImage, r: &Rect) -> Vec<(Rect, [u8; 3])> {
    let half = r.height() / 2;
    (r.x0..r.x1)
        .step_by(FLAT_COLUMN as usize)
        .filter_map(|x0| {
            let column = Rect { x0, x1: (x0 + FLAT_COLUMN).min(r.x1), ..*r };
            let around = Rect { x0: (x0 - half).max(r.x0), x1: (column.x1 + half).min(r.x1), ..*r };
            inpaint::strip_tone(original, &around).map(|c| (column, c))
        })
        .collect()
}

/// 塗淺色底陰影時，一欄裡沒擦到的像素離底色這麼近才拿來取色（白色筆刷線、留下的陰影不算）
const SHADOW_TONE_NEAR: f32 = 20.0;
/// 一欄至少要有這麼多可取色的像素，不夠就用整框的底色
const SHADOW_TONE_MIN: usize = 20;

/// P27：淺色平底上帶陰影的字，擦掉的位置一欄欄塗底色；每欄用這欄沒擦到、接近底色的像素的中位數
/// （金色帶左右有深淺，整框同一色會看出一塊長方形）
fn shadow_columns(original: &RgbaImage, mask: &GrayImage, r: &Rect, bg: [u8; 3]) -> Vec<(Rect, [u8; 3])> {
    let bg_px = image::Rgba([bg[0], bg[1], bg[2], 255]);
    (r.x0..r.x1)
        .step_by(FLAT_COLUMN as usize)
        .map(|x0| {
            let column = Rect { x0, x1: (x0 + FLAT_COLUMN).min(r.x1), ..*r };
            let tone: Vec<[u8; 3]> = (column.y0..column.y1)
                .flat_map(|y| (column.x0..column.x1).map(move |x| (x as u32, y as u32)))
                .filter(|&(x, y)| mask.get_pixel(x, y).0[0] == 0)
                .map(|(x, y)| *original.get_pixel(x, y))
                .filter(|p| mask::dist(&bg_px, [p.0[0], p.0[1], p.0[2]]) < SHADOW_TONE_NEAR)
                .map(|p| [p.0[0], p.0[1], p.0[2]])
                .collect();
            let color = if tone.len() >= SHADOW_TONE_MIN { mask::median_color(tone) } else { bg };
            (column, color)
        })
        .collect()
}

/// 修補結果比這欄底色亮、色差在這個範圍內就留著（紙紋），超過的（抹進來的白色筆刷）換成底色
const SHADOW_KEEP: f32 = 8.0;
/// 比這欄底色暗這麼多亮度以上就換成底色：字影只比底色暗 5～7，紙紋的暗點留著會連成字形
const GHOST_DARKER: u32 = 3;

/// 原圖像素離「底色→字色」那條線這麼近以內，才算底牌上的東西（底色、字、陰影、字邊混色）
const ON_PLATE_NEAR: f32 = 30.0;

/// 原圖像素離底色→字色線段的距離（RGB）
fn off_plate_line(p: [u8; 3], bg: [u8; 3], text: [u8; 3]) -> f32 {
    let v = |c: [u8; 3]| [c[0] as f32, c[1] as f32, c[2] as f32];
    let (p, a, b) = (v(p), v(bg), v(text));
    let ab: Vec<f32> = (0..3).map(|i| b[i] - a[i]).collect();
    let len2: f32 = ab.iter().map(|d| d * d).sum();
    let t = if len2 > 0.0 { ((0..3).map(|i| (p[i] - a[i]) * ab[i]).sum::<f32>() / len2).clamp(0.0, 1.0) } else { 0.0 };
    (0..3).map(|i| (p[i] - (a[i] + t * ab[i])).powi(2)).sum::<f32>().sqrt()
}

/// P27：淺色底陰影範圍內擦掉的位置，修補結果偏離這欄底色太多的換成底色。
/// 只換原圖在底牌上的像素：橘水滴的遮罩蓋到水滴外的白底（B084DRZ4JQ 圖 8），換成底色會補出方塊；
/// 陰影比底色暗，不在線上但離底色近，也算在底牌上
fn clamp_to_tone(
    background: &mut RgbaImage,
    original: &RgbaImage,
    mask: &GrayImage,
    bridged: &GrayImage,
    tones: &[(Rect, [u8; 3], [u8; 3])],
) {
    for (r, c, text) in tones {
        let tone = luma(&image::Rgba([c[0], c[1], c[2], 255]));
        for y in r.y0..r.y1 {
            for x in r.x0..r.x1 {
                let (x, y) = (x as u32, y as u32);
                let p = background.get_pixel(x, y);
                let darker = tone.saturating_sub(luma(p));
                let o = original.get_pixel(x, y).0;
                let on_plate = off_plate_line([o[0], o[1], o[2]], *c, *text) < ON_PLATE_NEAR
                    || mask::dist(original.get_pixel(x, y), *c) < mask::MIN_THRESHOLD;
                // 接線補回的筆刷線不蓋掉（不然筆刷線又斷成一段段）
                let bridge = bridged.get_pixel(x, y).0[0] == 255;
                if mask.get_pixel(x, y).0[0] == 255 && !bridge && on_plate && (darker > GHOST_DARKER || mask::dist(p, *c) > SHADOW_KEEP) {
                    background.put_pixel(x, y, image::Rgba([c[0], c[1], c[2], 255]));
                }
            }
        }
    }
}

fn paint_flat(background: &mut RgbaImage, mask: &GrayImage, fills: &[(Rect, [u8; 3])]) {
    let (w, h) = background.dimensions();
    for (r, c) in fills {
        for y in r.y0.max(0)..r.y1.min(h as i32) {
            for x in r.x0.max(0)..r.x1.min(w as i32) {
                if mask.get_pixel(x as u32, y as u32).0[0] == 255 {
                    background.put_pixel(x as u32, y as u32, image::Rgba([c[0], c[1], c[2], 255]));
                }
            }
        }
    }
}

pub fn with_box_colors(groups: &[Group], per_box: &[Vec<[u8; 3]>]) -> Vec<Group> {
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| Group {
            box_colors: per_box
                .get(i)
                .cloned()
                .unwrap_or_else(|| g.box_colors.clone()),
            ..g.clone()
        })
        .collect()
}

pub fn composite(background: &RgbaImage, text: &RgbaImage) -> RgbaImage {
    let mut out = background.clone();
    for (o, t) in out.pixels_mut().zip(text.pixels()) {
        let a = t.0[3] as f32 / 255.0;
        for c in 0..3 {
            o.0[c] = (t.0[c] as f32 * a + o.0[c] as f32 * (1.0 - a)).round() as u8;
        }
    }
    out
}

/// 整套：去字、修補、排字、合成（樣品測試用）
#[cfg(test)]
pub fn retext(original: &RgbaImage, groups: &[Group], fonts: &Fonts) -> Result<Layers> {
    let groups = &with_box_colors(&refine(original, groups), &[]);
    let (mask, background, colors) = erase(original, groups);
    let groups = &with_measured(
        &with_second_colors(
            &with_weights(&with_box_colors(groups, &colors.per_box), &colors.heavy, &colors.light, &colors.number_bold),
            &colors.second,
        ),
        &colors.measured,
    );
    let groups = &ink::measure_runs(original, groups);
    let (mut text, overflow) = render_text_over(original.dimensions(), groups, &colors.main, fonts, Some(&colors.decorations))?;
    carry::carry_units(&mut text, original, &mask, groups, &overflow);
    let overflow = overflow.iter().map(|i| groups[*i].zh.clone()).collect();
    let composite = composite(&background, &text);
    Ok(Layers {
        mask,
        background,
        text,
        composite,
        overflow,
        repair_failed: colors.repair_failed.clone(),
    })
}

#[cfg(test)]
#[path = "retext_tests.rs"]
mod tests;
