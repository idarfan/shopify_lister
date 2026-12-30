//! 圖片換字的檔案層（P6b）：對一張圖做「去字＋修補＋排字」，背景圖層與合成圖存在原圖旁的 `retext/`。
//! 原圖只讀；改譯文時只讀背景圖層重畫文字（不重跑 OCR、不重新修補）。檔名含內容雜湊，畫面上的預覽才會更新。

use super::band::{self, Entry};
use super::typeset::Align;
use super::{composite, erase, refine, render_text_over, with_box_colors, with_measured, with_second_colors, with_weights, Piece, Face, Fonts, Group, Rect, FONT_DIR};
use anyhow::{anyhow, Context, Result};
use image::{ImageFormat, RgbaImage};
use sha2::{Digest, Sha256};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 一個區塊在圖上的位置與樣式（存在 `image_text_blocks.retext_json`）
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct BlockStyle {
    pub boxes: Vec<Rect>,
    pub align: Align,
    pub face: Face,
    pub bold: bool,
    /// 原字顏色（去字時取得；還沒去字前為 None）
    #[serde(default)]
    pub color: Option<[u8; 3]>,
    /// 目前圖上畫的是哪段譯文（跟區塊譯文不同＝圖還沒更新）
    #[serde(default)]
    pub rendered: Option<String>,
    /// 譯文太長，縮到下限仍排不進原位置（沒畫上去）
    #[serde(default)]
    pub overflow: bool,
    /// boxes 是 Claude 給的大約範圍，還沒依筆畫分行（去字後改成每行的框）
    #[serde(default)]
    pub region: bool,
    /// 表格：每個框各畫各的字（使用者裁示：程式重畫中文名稱欄）
    #[serde(default)]
    pub pieces: Vec<Piece>,
    /// 表格：每個框的原字顏色（去字時取得）
    #[serde(default)]
    pub box_colors: Vec<[u8; 3]>,
    /// 不可擦的位置：緊接在範圍前面、OCR 認出的項目符號（例：「●数値は…」的「●」；擦字外擴會擦掉半個）
    #[serde(default)]
    pub keep: Vec<Rect>,
    /// 大小字混排：原圖這一行每個字的 OCR 字框（只有一行、字高差夠大時才有；空＝一般排字）
    #[serde(default)]
    pub glyphs: Vec<super::mixed::GlyphBox>,
    /// 譯文跟原文一樣（例：「1袋90kcal以下」日中同字）：不擦不畫，保留原圖（擦掉重畫會毀掉字後面的筆刷線、字也變小）
    #[serde(default)]
    pub unchanged: bool,
    /// 裁示 44：日文直書（不擦不畫，譯文放圖下白底區）。換字時由 OCR 原始框判斷；None＝舊資料，畫的時候依框推估
    #[serde(default)]
    pub vertical: Option<bool>,
    /// role 為「標題」：白底區用粗體、大一級（每次換字由區塊 role 帶入）
    #[serde(default)]
    pub heading: bool,
    /// 裁示 51：斜字角度（度）；有值時 boxes 是每個字的框
    #[serde(default)]
    pub slant: Option<f32>,
    /// 裁示 51：同一行拆段的標題合成一行排
    #[serde(default)]
    pub run: Option<u32>,
    /// 實測原字墨跡高/中心（量測制字級；去字時量得，重畫沿用）
    #[serde(default)]
    pub ink_height: Option<f32>,
    #[serde(default)]
    pub ink_center: Option<f32>,
    /// 裁示 59：數字後面 OCR 沒認出的單位：一起擦掉，原圖筆畫搬到畫好的數字後面
    #[serde(default)]
    pub carry: Option<Rect>,
    /// 裁示 59：指到的 OCR 字跟原文完全不同（位置不可信）：保留日文，不擦不畫
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub misplaced: bool,
    /// P7f：原日文字寬（每次換字由區塊原文帶入，不存進 DB）
    #[serde(default, skip_serializing)]
    pub ja_em: Option<f32>,
}

/// 這段是不是直書：有判斷結果就用；舊資料（框已被撐寬）看框是不是並排的高欄
pub fn is_vertical(s: &BlockStyle) -> bool {
    s.vertical.unwrap_or_else(|| {
        !s.region && s.pieces.is_empty() && (super::band::tall_boxes(&s.boxes) || super::band::side_by_side_columns(&s.boxes))
    })
}

/// 白底區要放的譯文：直書、譯文跟原文不同的段
fn band_entries(items: &[(String, BlockStyle)]) -> Vec<Entry> {
    items
        .iter()
        .filter(|(zh, s)| is_vertical(s) && !s.unchanged && !zh.trim().is_empty())
        .map(|(zh, s)| Entry::new(zh, s.heading, &s.boxes))
        .collect()
}

/// 子資料夾名稱：只刪這裡面的檔案
const DIR_NAME: &str = "retext";

static FONTS: OnceLock<std::result::Result<Fonts, String>> = OnceLock::new();

/// 字型只讀一次（四個檔約 60MB）
pub fn fonts() -> Result<&'static Fonts> {
    FONTS
        .get_or_init(|| Fonts::load(Path::new(FONT_DIR)).map_err(|e| format!("{:#}（請重新安裝程式）", e)))
        .as_ref()
        .map_err(|e| anyhow!("{}", e))
}

fn dir_for(original: &Path) -> PathBuf {
    original.parent().unwrap_or(Path::new(".")).join(DIR_NAME)
}

/// 存 PNG，檔名 `img<序號>_<種類><雜湊 12 碼>.png`；回傳路徑字串
fn save_png(img: &RgbaImage, dir: &Path, idx: i64, kind: &str) -> Result<String> {
    let mut bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).context("圖片編碼失敗")?;
    let hash: String = Sha256::digest(&bytes).iter().take(6).map(|b| format!("{:02x}", b)).collect();
    std::fs::create_dir_all(dir).with_context(|| format!("建立資料夾 {} 失敗", dir.display()))?;
    let path = dir.join(format!("img{:02}_{}{}.png", idx, kind, hash));
    std::fs::write(&path, &bytes).with_context(|| format!("寫入 {} 失敗", path.display()))?;
    Ok(path.to_string_lossy().into_owned())
}

/// 刪掉舊的換字檔；只刪 `retext/` 裡的，其他路徑（原圖、上傳圖）一律不動
pub fn remove_old(path: &str) {
    let p = Path::new(path);
    if p.parent().and_then(Path::file_name).is_some_and(|n| n == DIR_NAME) {
        let _ = std::fs::remove_file(p);
    }
}

pub fn groups(items: &[(String, BlockStyle)]) -> Vec<Group> {
    items
        .iter()
        .map(|(zh, s)| Group {
            boxes: s.boxes.clone(),
            zh: zh.clone(),
            align: s.align,
            face: s.face,
            bold: s.bold,
            region: s.region,
            pieces: s.pieces.clone(),
            box_colors: s.box_colors.clone(),
            keep: s.keep.clone(),
            glyphs: s.glyphs.clone(),
            // 直書不擦不畫，跟譯文同原文一樣處理
            unchanged: s.unchanged || is_vertical(s),
            slant: s.slant,
            run: s.run,
            second_color: None, ink_height: s.ink_height, ink_center: s.ink_center, light: false, number_bold: false, carry: s.carry, ja_em: s.ja_em, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None,
        })
        .collect()
}

fn finish(items: &[(String, BlockStyle)], gs: &[Group], colors: &[[u8; 3]], overflow: &[usize]) -> Vec<BlockStyle> {
    items
        .iter()
        .zip(gs)
        .zip(colors)
        .enumerate()
        .map(|(i, (((zh, s), g), c))| BlockStyle {
            boxes: g.boxes.clone(),
            region: false,
            bold: g.bold,
            box_colors: g.box_colors.clone(),
            color: Some(*c),
            rendered: Some(zh.clone()),
            overflow: overflow.contains(&i),
            ink_height: g.ink_height,
            ink_center: g.ink_center,
            vertical: Some(is_vertical(s)),
            ..s.clone()
        })
        .collect()
}

/// 擦字時遮罩會比字框外擴，貼回時多留這麼多像素
const RESTORE_PAD: i32 = super::mask::PAD + 2;

/// 放不下（沒畫）的段的框
fn overflow_boxes(gs: &[Group], overflow: &[usize]) -> Vec<Rect> {
    // 裁示 59：要搬的單位也一起貼回
    gs.iter()
        .enumerate()
        .filter(|(i, g)| !g.unchanged && overflow.contains(i))
        .flat_map(|(_, g)| g.boxes.iter().chain(g.carry.as_ref()).map(|b| b.expand_by(RESTORE_PAD)))
        .collect()
}

/// 背景在這些框內被擦掉的像素換回原圖
pub fn restore(background: &RgbaImage, original: &RgbaImage, mask: &image::GrayImage, boxes: &[Rect]) -> RgbaImage {
    let mut out = background.clone();
    let (w, h) = out.dimensions();
    for b in boxes {
        for y in b.y0.max(0)..b.y1.min(h as i32) {
            for x in b.x0.max(0)..b.x1.min(w as i32) {
                if mask.get_pixel(x as u32, y as u32).0[0] > 0 {
                    out.put_pixel(x as u32, y as u32, *original.get_pixel(x as u32, y as u32));
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Built {
    pub background: String,
    pub composite: String,
    /// 跟 `items` 同順序，已填 color／rendered／overflow
    pub styles: Vec<BlockStyle>,
    /// 換字完成但要提醒使用者的事（裁示 60：照片大字 AI 修補失敗，已改用一般修補）
    pub warnings: Vec<String>,
}

/// 一輪去字、修補、排字的結果（放不下的段已貼回原圖）
struct Pass {
    background: RgbaImage,
    text: RgbaImage,
    overflow: Vec<usize>,
    gs: Vec<Group>,
    colors: Vec<[u8; 3]>,
    warnings: Vec<String>,
}

fn pass(img: &RgbaImage, refined: &[Group], fonts: &Fonts) -> Result<Pass> {
    let (mask, background, colors) = erase(img, refined);
    let gs = with_measured(&with_second_colors(&with_weights(&with_box_colors(refined, &colors.per_box), &colors.heavy, &colors.light, &colors.number_bold), &colors.second), &colors.measured);
    let gs = super::ink::measure_runs(img, &gs);
    let warnings: Vec<String> = colors.repair_failed.into_iter().collect();
    let decorations = colors.decorations;
    let colors = colors.main;
    let (mut text, overflow) = render_text_over(img.dimensions(), &gs, &colors, fonts, Some(&decorations))?;
    super::carry::carry_units(&mut text, img, &mask, &gs, &overflow);
    // 裁示 51：放不下的段不擦，擦掉的筆畫貼回原圖（保留日文）
    let background = restore(&background, img, &mask, &overflow_boxes(&gs, &overflow));
    Ok(Pass { background, text, overflow, gs, colors, warnings })
}

/// 第一次換字：去字、修補、排字、合成（約數秒；有段放不下又能改排法時多做一輪）
/// 校正字框；Claude 標成整塊區域、原文多行的段先照 P7f 推回原字級、縮到字筆畫的範圍（P7h）
pub(crate) fn prepared(img: &RgbaImage, before: &[Group]) -> Vec<Group> {
    refine(img, before)
        .iter()
        .zip(before)
        .map(|(g, b)| if b.region && super::density::multi_row_block(g) { super::density::second_pass(img, g) } else { g.clone() })
        .collect()
}

pub fn build(original: &Path, idx: i64, items: &[(String, BlockStyle)]) -> Result<Built> {
    let fonts = fonts()?;
    // P43：照 EXIF 轉正，跟 OCR 字框同一個方向；換字圖存成 PNG 不帶 EXIF
    let img = crate::image_upright::open(original).with_context(|| format!("讀不到原圖 {}", original.display()))?.to_rgba8();
    let before = groups(items);
    // P7h：Claude 標成整塊區域的段（手寫字、圓形徽章）常是多行字擠在一個框，第一輪就照 P7f 分行排、只擦字筆畫，
    // 框裡的斜線、箭頭、色塊才不會被整塊擦掉（圖 5「差這麼多」、圖 4「安裝20秒」）
    let refined = prepared(&img, &before);
    let first = pass(&img, &refined, fonts)?;
    // P7f：第一輪放不下的段若是單一框、多行字擠在裡面，改成只擦字筆畫、照原文字數推回字級分行排，整張再做一次。
    // 其他段的擦字範圍、字級、位置不變；但修補（含照片 AI 修補）是看整張遮罩做的，改了一段的遮罩，
    // 別段附近修補出的背景可能有少數像素不同（實測圖 5「長期保存…」約 737×146 範圍內 43 像素；同輸入連跑兩次第一輪是 0）
    let retry: Vec<Group> = refined
        .iter()
        .enumerate()
        .map(|(i, g)| if first.overflow.contains(&i) && g.text_px.is_none() { super::density::second_pass(&img, g) } else { g.clone() })
        .collect();
    let Pass { background, text, overflow, gs, colors, warnings } =
        if retry.iter().any(|g| g.text_px.is_some()) { pass(&img, &retry, fonts)? } else { first };
    let dir = dir_for(original);
    let bg_path = save_png(&background, &dir, idx, "bg_")?;
    let out = band::append(&composite(&background, &text), &band_entries(items), fonts)?;
    let out_path = save_png(&out, &dir, idx, "")?;
    Ok(Built { background: bg_path, composite: out_path, styles: finish(items, &gs, &colors, &overflow), warnings })
}

#[cfg(test)]
mod restore_tests {
    use super::*;
    use crate::retext::{erase, Group};

    fn g(zh: &str, b: Rect) -> Group {
        Group {
            boxes: vec![b],
            zh: zh.into(),
            align: Align::Center,
            face: super::super::Face::Sans,
            bold: true,
            region: false,
            pieces: vec![],
            box_colors: vec![],
            keep: vec![],
            glyphs: vec![],
            unchanged: false,
            slant: None,
            run: None,
            second_color: None, ink_height: None, ink_center: None, light: false, number_bold: false, carry: None, ja_em: None, text_px: None, plate: Vec::new(),
            outline: None,
            lower: None,
        }
    }

    /// 裁示 51：放不下的段擦掉的筆畫貼回原圖，畫得下的段照常擦掉
    #[test]
    fn overflowing_group_keeps_original_strokes() {
        let mut img = RgbaImage::from_pixel(300, 100, image::Rgba([250, 230, 230, 255]));
        for (x0, x1) in [(20, 60), (180, 220)] {
            for y in 30..70 {
                for x in x0..x1 {
                    img.put_pixel(x, y, image::Rgba([20, 70, 80, 255]));
                }
            }
        }
        let gs = vec![g("放不下", Rect { x0: 15, y0: 25, x1: 65, y1: 75 }), g("畫得下", Rect { x0: 175, y0: 25, x1: 225, y1: 75 })];
        let (mask, bg, _) = erase(&img, &gs);
        assert_ne!(bg.get_pixel(40, 50).0, img.get_pixel(40, 50).0, "先被擦掉");
        let out = restore(&bg, &img, &mask, &overflow_boxes(&gs, &[0]));
        assert_eq!(out.get_pixel(40, 50).0, img.get_pixel(40, 50).0, "放不下的貼回原字");
        assert_eq!(out.get_pixel(200, 50).0, bg.get_pixel(200, 50).0, "畫得下的維持擦掉");
    }

    /// 審查質詢：兩段譯文相同、只有一段放不下時，畫得下那段不可被貼回原字（以前依譯文比對會連累）
    #[test]
    fn same_text_in_two_groups_only_restores_the_one_that_overflowed() {
        let gs = vec![g("同一句", Rect { x0: 15, y0: 25, x1: 65, y1: 75 }), g("同一句", Rect { x0: 175, y0: 25, x1: 225, y1: 75 })];
        let boxes = overflow_boxes(&gs, &[0]);
        assert_eq!(boxes, vec![Rect { x0: 15, y0: 25, x1: 65, y1: 75 }.expand_by(RESTORE_PAD)]);
        let items: Vec<(String, BlockStyle)> = gs.iter().map(|g| (g.zh.clone(), serde_json::from_value::<BlockStyle>(serde_json::json!({"boxes": [], "align": "center", "face": "sans", "bold": true})).unwrap())).collect();
        let styles = finish(&items, &gs, &[[0, 0, 0], [0, 0, 0]], &[0]);
        assert_eq!(styles.iter().map(|s| s.overflow).collect::<Vec<_>>(), vec![true, false]);
    }
}

