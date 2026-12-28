//! 圖片換字接進翻譯流程（translation-spec P6b，使用者裁示）。
//! 翻譯時：Windows OCR 找字的位置 → Claude 讀圖時對照 OCR 行號，指出每個區塊在圖上的範圍 →
//! 去字、修補、把譯文畫回原位置，合成圖上架時取代原圖（使用者上傳的優先）。
//! 審閱時：改了譯文按「重畫」，只重畫文字圖層。OCR 沒抓到的區塊列為「未換字」提醒使用者。

use super::schema::{ImageBlock, LineSpan};
use crate::db::image_text_store::{self as store, StoredBlock, StoredImage};
use crate::retext::files::{self, BlockStyle};
use crate::retext::ocr::{self, OcrLine};
use crate::retext::typeset::Align;
use crate::retext::mixed::{self, GlyphBox};
use crate::retext::{band, slant, table, Face, Piece, Rect};
use anyhow::Result;
use rusqlite::Connection;
use std::path::Path;

/// 圖照 EXIF 轉正後的寬高（讀不出來回 None）；要跟 OCR 字框同一個方向（P43）
pub fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    crate::image_upright::size(bytes)
}

/// OCR 沒抓到的字：請 Claude 估大約範圍（座標以原圖為準，切段時說明各段位置）
fn region_rule(size: Option<(u32, u32)>) -> String {
    let Some((w, h)) = size else {
        return "- region 一律回空陣列。".to_owned();
    };
    let long = w.max(h);
    let parts = super::image_split::segments(long, super::image_split::MAX_SIDE, super::image_split::OVERLAP);
    let axis = if h >= w { "y" } else { "x" };
    let seg = if parts.len() > 1 {
        let list: Vec<String> = parts.iter().enumerate().map(|(i, (s, l))| format!("第 {} 段＝原圖 {} {}～{}", i + 1, axis, s, s + l)).collect();
        format!("（圖片檔是切段的：{}；座標要換回原圖）", list.join("、"))
    } else {
        String::new()
    };
    format!(
        "- region：lines 為空陣列時（OCR 沒抓到，常見於很大的標題字、圓圈裡的字），用 [x0, y0, x1, y1] 估這段字在原圖上的範圍（原圖 {}×{} 像素{}），
  框住整段字、上下左右各多留約半個字，不要包進旁邊別的字；可參考 OCR 清單裡附近行的座標。lines 有值時 region 回空陣列。",
        w, h, seg
    )
}

/// 附在 prompt 後面的換字規則與 OCR 清單
pub fn prompt_section(lines: &[OcrLine], size: Option<(u32, u32)>) -> String {
    if lines.is_empty() {
        return format!(
            "\n\n圖片換字：這張圖沒有 OCR 位置資料，每個區塊的 lines 一律回空陣列，align、face、bold 依原字填。\n{}",
            region_rule(size)
        );
    }
    format!(
        "\n\n圖片換字（程式會把譯文畫回圖上原位置）：
下面是 Windows OCR 找到的文字行。OCR 文字常有錯，只用來對位置；ja 以你看到的圖為準。
每個區塊用 lines 依閱讀順序列出它在圖上的位置：{{line: 行號, from: 第幾個字開始, to: 到第幾個字（含）}}，字的編號見各行「字：」後面的「編號:字@x範圍」。
程式會擦掉這些範圍內的原字，在同位置畫上 zh。
- 表格（例：營養成分表）：整個表一個區塊，只含表格本身（表頭到最後一列）；表格上方的商品名（例：「かぼちゃのスープ」）、
  表格下方的註記（例：「●数値は分析による推定値です。」）不屬於表格，各自另成一般區塊（lines 指 OCR 範圍）。
  表格區塊的ja／zh 照舊是整表文字，lines 給空陣列，region 給整個表（含表頭）的範圍；
  另外用 cells 由上到下列出表頭每一行與每一列的名稱欄 {{ja, zh}}（例：{{ja:「栄養成分表示」, zh:「營養成分標示」}}、{{ja:「エネルギー」, zh:「熱量」}}），
  數字與單位（67kcal、2.3g）不要列，程式保留原圖的數字、只重畫名稱欄。其他區塊 cells 回空陣列。
- 標題同一行裡顏色不同的字（例：黑字接橘字）拆成不同區塊，各自指定範圍，各自翻譯；各段譯文依序接起來要是通順的一句（例：「母の日」「ギフト」「ラッピング」→「母親節」「禮品」「包裝」）。規格清單行例外：整行一個區塊，即使標籤與數字顏色不同也不要拆（拆了數字會重複畫）。
- 同一個徽章、圓框、標籤裡分成幾行的字要連起來讀，各行譯文接起來是通順的一句（例：「オリジナルカード」「＆」「シール付き」→「原創卡片」「＆」「附貼紙」）。
- 規格行「名稱:數值」（例：「毛丈:35mm」）整行一個區塊、範圍包含數值，zh 寫「譯名:數值」（例：「毛長:35mm」），不可只翻名稱。
- 不在任何區塊範圍內的符號（例：行與行之間單獨的「&」「＋」）會原樣留在圖上，zh 不要重複寫。
- 範圍只含要翻譯的字；勾選框、＼／等裝飾不要包進去。範圍內的 ●▼ 等符號會被擦掉，要保留就寫進 zh。
- zh 的長度盡量接近原文：每行「約N字」是那一行放得下的全形字數，半形英數算半字。太長會被縮小，縮到六成仍放不下就不畫。
  字數超過原文就精簡用字（例：「各種4袋入り」譯「各種4袋入」，不要譯成「各種各 4 袋入」）；數字與單位照原文，前後不加空白。
- 一個區塊跨多行時，zh 會依序填進列出的各行。
- align：置中的標題用 center；靠左的段落用 left；同一行被拆成多段時用 justify，讓字貼齊原範圍。
- face：原字是明朝體（有襯線）用 serif，其他用 sans；bold：原字是粗體填 true。
- OCR 沒抓到的說明文字照樣輸出區塊，lines 給空陣列。
{}

OCR 文字行：
{}",
        region_rule(size),
        ocr::prompt_listing(lines)
    )
}

/// 把 Claude 指的 OCR 範圍換成圖上的框；沒有範圍回 Ok(None)；行號或字的編號對不上回 Err
pub fn resolve(block: &ImageBlock, lines: &[OcrLine]) -> Result<Option<BlockStyle>, String> {
    if !block.cells.is_empty() {
        return Ok(table_style(block, lines));
    }
    if block.lines.is_empty() {
        return Ok(region_rect(&block.region).map(|r| style(block, vec![r], true)));
    }
    let found = block
        .lines
        .iter()
        .map(|s: &LineSpan| {
            let line = lines.iter().find(|l| l.id == s.line).ok_or_else(|| format!("OCR 沒有第 {} 行", s.line))?;
            if s.from > s.to {
                return Err(format!("第 {} 行的範圍 {}～{} 顛倒", s.line, s.from, s.to));
            }
            line.span_rect(s.from, s.to).ok_or_else(|| format!("第 {} 行沒有第 {}～{} 個字", s.line, s.from, s.to))?;
            Ok(line)
        })
        .collect::<Result<Vec<&OcrLine>, String>>()?;
    // 裁示 59：指到的 OCR 字跟原文一個字都不同（B0HFJBNHFL 圖 9「万本」指到麥穗、盾牌被讀成的「第〇」）：
    // 位置不可信，不擦不畫、保留日文（裁切重跑 OCR 找到正確位置後才換字，見 region_ocr）
    if unrelated(block, lines) {
        let boxes = block.lines.iter().zip(&found).filter_map(|(s, l)| l.span_rect(s.from, s.to)).collect();
        return Ok(Some(BlockStyle { misplaced: true, unchanged: true, vertical: Some(false), ..style(block, boxes, false) }));
    }
    let spans = widen_to_ja(&block.lines, &found, &block.ja);
    let boxes = spans
        .iter()
        .zip(&found)
        .map(|(s, line)| line.span_rect(s.from, s.to).unwrap_or(Rect { x0: 0, y0: 0, x1: 0, y1: 0 }))
        .collect::<Vec<Rect>>();
    // OCR 漏認行頭／行尾的字：框延伸過去，不然漏掉的字不會擦
    let boxes = super::image_missed::cover(boxes, &spans, &found, &block.ja);
    let mut keep = bullets_before(&spans, &found);
    keep.extend(untranslated_neighbours(&spans, &found, &block.ja));
    let unit = unit_after_number(&spans, &found, &block.ja).filter(|_| !compact(&block.zh).ends_with(|c: char| c.is_ascii_alphabetic()));
    // 裁示 59：只有一行時單位跟著擦、搬到畫好的數字後面（整列靠左連著排）；多行照舊保留原位
    let carry = unit.filter(|_| found.len() == 1);
    keep.extend(unit.filter(|_| carry.is_none()));
    // 裁示 51：斜字改用每個字的框（逐字擦、沿角度畫），不用整行外框
    if let Some((deg, letters)) = slanted(&spans, &found) {
        return Ok(Some(BlockStyle { keep, slant: Some(deg), vertical: Some(false), ..style(block, letters, false) }));
    }
    let glyphs = glyph_boxes(&spans, &found);
    let vertical = Some(band::tall_boxes(&boxes));
    let base = style(block, boxes, false);
    Ok(Some(BlockStyle { keep, glyphs, vertical, carry, ..base }))
}

/// 指到的 OCR 字（英數、漢字、假名）跟原文沒有任何一個相同
pub(crate) fn unrelated(block: &ImageBlock, lines: &[OcrLine]) -> bool {
    let ja: Vec<char> = block.ja.chars().filter(|c| c.is_alphanumeric()).collect();
    let got: Vec<char> = block
        .lines
        .iter()
        .filter_map(|s| lines.iter().find(|l| l.id == s.line).and_then(|l| l.words.get(s.from..=s.to)))
        .flat_map(|ws| ws.iter().flat_map(|w| w.t.chars()))
        .filter(|c| c.is_alphanumeric())
        .collect();
    !ja.is_empty() && !got.is_empty() && !got.iter().any(|c| ja.contains(c))
}

fn compact(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Claude 指的字範圍常少算頭或尾一個字（例：「温めても常温でも」只指到「で」，最後的「も」沒擦掉）。
/// 範圍拼起來的 OCR 文字加上前一個／後一個字後仍是原文的一部分，就把範圍延伸過去（第一段往前、最後一段往後，各最多 2 個字）
fn widen_to_ja(spans: &[LineSpan], lines: &[&OcrLine], ja: &str) -> Vec<LineSpan> {
    let ja = compact(ja);
    let text = |spans: &[LineSpan]| -> String {
        spans.iter().zip(lines).map(|(s, l)| l.words[s.from..=s.to].iter().map(|w| w.t.as_str()).collect::<String>()).collect()
    };
    let mut out = spans.to_vec();
    for _ in 0..2 {
        let last = out.len() - 1;
        if out[last].to + 1 < lines[last].words.len() {
            let mut next = out.clone();
            next[last].to += 1;
            if ja.contains(&compact(&text(&next))) {
                out = next;
            }
        }
        if out[0].from > 0 {
            let mut prev = out.clone();
            prev[0].from -= 1;
            if ja.contains(&compact(&text(&prev))) {
                out = prev;
            }
        }
    }
    out
}

fn style(block: &ImageBlock, boxes: Vec<Rect>, region: bool) -> BlockStyle {
    BlockStyle {
        boxes,
        align: block.align.unwrap_or(Align::Left),
        face: block.face.unwrap_or(Face::Sans),
        bold: block.bold.unwrap_or(false),
        color: None,
        rendered: None,
        overflow: false,
        region,
        pieces: Vec::new(),
        box_colors: Vec::new(),
        keep: Vec::new(),
        glyphs: Vec::new(),
        unchanged: false,
        vertical: None,
        heading: false,
        slant: None,
        run: None,
        ink_height: None,
        ink_center: None,
        carry: None, ja_em: None,
        misplaced: false,
    }
}

/// 只有一行、字中心連線是斜的：角度與每個字的框
fn slanted(spans: &[LineSpan], lines: &[&OcrLine]) -> Option<(f32, Vec<Rect>)> {
    let ([s], [line]) = (spans, lines) else {
        return None;
    };
    let letters: Vec<Rect> = (s.from..=s.to).filter_map(|i| line.span_rect(i, i)).collect();
    slant::detect(&letters).map(|deg| (deg, letters))
}

/// 只有一行時，原圖每個字的字框；字高差不夠大（不是大小字混排）回空
fn glyph_boxes(spans: &[LineSpan], lines: &[&OcrLine]) -> Vec<GlyphBox> {
    let ([s], [line]) = (spans, lines) else {
        return Vec::new();
    };
    let boxes: Vec<GlyphBox> = mixed::join_ascii(
        &(s.from..=s.to)
            .filter_map(|i| Some(GlyphBox { t: line.words.get(i)?.t.clone(), rect: line.span_rect(i, i)? }))
            .collect::<Vec<_>>(),
    );
    if mixed::is_mixed(&boxes) {
        boxes
    } else {
        Vec::new()
    }
}

/// 項目符號（OCR 常把「●」讀成「・」）
const BULLETS: &str = "・●•◆◇■□※▼▲★☆○◎";
/// 單位符號：緊鄰範圍、沒翻到的單一個也要保護
const UNIT_MARKS: &str = "%％℃°㎜㎝㎏㎎㎖㎡";

/// 每段範圍前一個字是項目符號的，記下它的位置（擦字時避開）
/// 裁示 56：同一行緊接在範圍前後、但不屬於這段原文的字（例：「2026改良モデル」Claude 只取「改良モデル」，
/// 「2026」不在任何區塊）不可擦：擦字外擴、框貼筆畫都會吃進去，「2026」就不見了。
/// 只保護含英數或兩個字以上的字：單一假名／漢字可能是 OCR 認錯的原文（「デ」認成「テ」），不保護。
/// 字跟範圍之間的空隙（一個字高以內）也保護：OCR 漏認的字在那裡（實例：圖 10「300ml」只認出「l」，「m」被擦掉）
fn untranslated_neighbours(spans: &[LineSpan], lines: &[&OcrLine], ja: &str) -> Vec<Rect> {
    let ja = compact(ja);
    spans
        .iter()
        .zip(lines)
        .flat_map(|(s, l)| [(s, l, s.from.checked_sub(1)), (s, l, Some(s.to + 1))])
        .flat_map(|(s, l, i)| {
            let i = i?;
            let t = compact(&l.words.get(i)?.t);
            // 裁示 57：單一個單位符號（2%配合 的「%」）也是原圖的字，擦了不會重畫
            let real = t.chars().any(|c| c.is_ascii_alphanumeric() || UNIT_MARKS.contains(c))
                || t.chars().count() >= 2;
            let bullet = t.chars().count() == 1 && t.chars().all(|c| BULLETS.contains(c));
            if !real || bullet || ja.contains(&t) {
                return None;
            }
            let (word, span) = (l.span_rect(i, i)?, l.span_rect(s.from, s.to)?);
            let near = |gap: i32| gap > 0 && gap <= word.height().max(span.height());
            // 字與空隙分成兩塊、邊貼邊：擦字前判斷「壓到其他段」只看字本身，字丟了空隙跟著丟（審查 P19 r2 問題 1）
            let gap = if i > s.to && near(word.x0 - span.x1) {
                Some(Rect { x0: span.x1 + GAP_PAD, x1: word.x0, ..word })
            } else if i < s.from && near(span.x0 - word.x1) {
                Some(Rect { x0: word.x1, x1: span.x0 - GAP_PAD, ..word })
            } else {
                None
            };
            Some(std::iter::once(word).chain(gap.filter(|g| g.x1 > g.x0)))
        })
        .flatten()
        .collect()
}

/// 保護空隙時跟範圍留的距離：等於擦字時字框外擴的寬度（`mask::PAD`），
/// 範圍自己的筆畫光暈照常擦得到，保護只從擦字範圍外開始（審查 P19 r1 質詢 2）
const GAP_PAD: i32 = crate::retext::mask::PAD;

/// 裁示 56：原文以數字結尾、OCR 那一行數字後面沒字（單位 OCR 沒認出來，Claude 也沒寫進原文）：
/// 數字右邊留著的是原圖的單位（實例：圖 3、10「内容量：300ml」只剩「300」與殘餘的「l」），不可擦
fn unit_after_number(spans: &[LineSpan], lines: &[&OcrLine], ja: &str) -> Option<Rect> {
    let (s, l) = (spans.last()?, lines.get(spans.len() - 1)?);
    let last = l.words.get(s.to)?;
    let ends_with_digit = last.t.trim_end().chars().last().is_some_and(|c| c.is_ascii_digit());
    if s.to + 1 != l.words.len() || !ends_with_digit || !compact(ja).ends_with(&compact(&last.t)) {
        return None;
    }
    let word = l.span_rect(s.to, s.to)?;
    let line = l.span_rect(s.from, s.to)?;
    let unit = line.height() * UNIT_WIDTH / 2;
    Some(Rect { x0: word.x1 + GAP_PAD, x1: word.x1 + GAP_PAD + unit, ..line })
}

/// 單位保護區寬度：字高的 UNIT_WIDTH/2 倍（「ml」「mm」約一個字寬多一點）
const UNIT_WIDTH: i32 = 3;

fn bullets_before(spans: &[LineSpan], lines: &[&OcrLine]) -> Vec<Rect> {
    spans
        .iter()
        .zip(lines)
        .filter_map(|(s, l)| {
            let w = l.words.get(s.from.checked_sub(1)?)?;
            let bullet = w.t.chars().count() == 1 && w.t.chars().all(|c| BULLETS.contains(c));
            bullet.then(|| l.span_rect(s.from - 1, s.from - 1)).flatten()
        })
        .collect()
}

/// 表格：依 OCR 數字欄定出每一格，名稱欄整格重畫（使用者裁示 2026-12-07）；表格找不到或格數對不上回 None（列為未換字）
fn table_style(block: &ImageBlock, lines: &[OcrLine]) -> Option<BlockStyle> {
    let region = region_rect(&block.region)?;
    let cells = table::locate(lines, &region, block.cells.len())?;
    let pieces = block.cells.iter().zip(&cells).map(|(c, cell)| Piece { text: c.zh.clone(), center: cell.header }).collect();
    let boxes = cells.iter().map(|c| c.rect).collect();
    // 表格字小，細體筆畫偏淡；原表是中等字重，一律用粗體才接近
    Some(BlockStyle { pieces, bold: true, ..style(block, boxes, false) })
}

/// Claude 估的範圍；不是 4 個數、顛倒或太小（< 8 像素）回 None
pub(crate) fn region_rect(r: &[i32]) -> Option<Rect> {
    let [x0, y0, x1, y1] = <[i32; 4]>::try_from(r).ok()?;
    let rect = Rect { x0: x0.max(0), y0: y0.max(0), x1, y1 };
    (rect.width() >= 8 && rect.height() >= 8).then_some(rect)
}

/// 在 OCR 執行緒外跑（PowerShell 約 1～3 秒）；失敗回 warning，這張圖照常翻譯、只是不換字
pub async fn run_ocr(image: &StoredImage) -> (Vec<OcrLine>, Option<String>) {
    let path = image.local_path.clone();
    match tokio::task::spawn_blocking(move || ocr::run(Path::new(&path))).await {
        Ok(Ok(lines)) => (lines, None),
        Ok(Err(e)) => (Vec::new(), Some(format!("圖 {}：{:#}，這張不換字", image.idx, e))),
        Err(e) => (Vec::new(), Some(format!("圖 {}：OCR 中斷（{}），這張不換字", image.idx, e))),
    }
}

/// 要換字的區塊；譯文跟原文一樣、位置不可信（裁示 59）的標成 unchanged（不擦不畫）
fn items(blocks: &[StoredBlock]) -> Vec<(i64, String, BlockStyle)> {
    blocks
        .iter()
        .filter(|b| !b.keep_original)
        .filter_map(|b| b.retext.clone().map(|s| (b.id, b.zh.clone(), BlockStyle { unchanged: s.misplaced || compact(&b.ja) == compact(&b.zh), heading: b.role == "標題", ja_em: Some(crate::retext::density::ja_em(&b.ja)), ..s })))
        .collect()
}

/// P30：存回的樣式。字框、字重、字高、各框顏色照換字前（換字會放寬字框、量字高，
/// 存回去下次重畫又拿它當起點，沒有原始字框的舊翻譯每重畫一次就寬一點），
/// 只更新換字的結果：字色、畫上的譯文、排不下、直書
pub(crate) fn saved_style(input: &BlockStyle, built: &BlockStyle) -> BlockStyle {
    BlockStyle { color: built.color, rendered: built.rendered.clone(), overflow: built.overflow, vertical: built.vertical, ..input.clone() }
}

fn save_styles(conn: &Connection, list: &[(i64, String, BlockStyle)], built: &[BlockStyle]) -> Result<()> {
    for ((id, _, input), out) in list.iter().zip(built) {
        store::set_block_retext(conn, *id, &saved_style(input, out))?;
    }
    Ok(())
}

/// 一張圖的區塊與其在 DB 的最新紀錄
fn reload(conn: &Connection, image: &StoredImage) -> Result<(StoredImage, Vec<StoredBlock>)> {
    let fresh = store::get_image(conn, image.id)?;
    let blocks = store::load_blocks(conn, std::slice::from_ref(&fresh))?;
    Ok((fresh, blocks))
}

/// 換字結果：合成圖路徑；這張沒有要換的區塊回 None
pub type Retexted = Option<String>;

/// 一張圖換字的結果與要提醒使用者的事（裁示 60：照片大字 AI 修補失敗，已改用一般修補）
#[derive(Debug, Default, PartialEq)]
pub struct Rebuilt {
    pub composite: Retexted,
    pub warnings: Vec<String>,
}

/// 第一次換字（去字＋修補＋排字，約數秒）：存背景圖層與合成圖，更新區塊樣式；刪掉這張圖舊的換字檔
pub fn build_image(conn: &Connection, image: &StoredImage, old_files: &[String]) -> Result<Rebuilt> {
    let (fresh, blocks) = reload(conn, image)?;
    let list = items(&blocks);
    if list.is_empty() {
        store::set_retext(conn, fresh.id, None, None)?;
        old_files.iter().for_each(|f| files::remove_old(f));
        return Ok(Rebuilt::default());
    }
    let pairs: Vec<(String, BlockStyle)> = list.iter().map(|(_, zh, s)| (zh.clone(), s.clone())).collect();
    let built = files::build(Path::new(&fresh.local_path), fresh.idx, &pairs)?;
    store::set_retext(conn, fresh.id, Some(&built.composite), Some(&built.background))?;
    save_styles(conn, &list, &built.styles)?;
    old_files.iter().filter(|f| **f != built.composite && **f != built.background).for_each(|f| files::remove_old(f));
    Ok(Rebuilt { composite: Some(built.composite), warnings: built.warnings })
}

/// 「🖼 重畫這張圖」（裁示 55）：一律從原圖整套重做（擦字、畫字），不再沿用背景圖層；
/// 有位置來源就先用現行程式重算字框，舊翻譯沒存位置來源就沿用舊框
pub fn redraw(conn: &Connection, image: &StoredImage) -> Result<(Rebuilt, super::image_positions::Positions)> {
    // 裁示 58：只有大約範圍的區塊先裁切那一列重跑 OCR（跑過的不再跑）
    let filled = super::region_ocr::fill(conn, image.id, Path::new(&image.local_path))?;
    redraw_after_fill(conn, image, filled)
}

/// 重畫：裁切重跑 OCR 之後的部分（失敗的段只計數，照舊用大約範圍畫；審查 P21 r1）
pub(crate) fn redraw_after_fill(
    conn: &Connection,
    image: &StoredImage,
    filled: super::region_ocr::Filled,
) -> Result<(Rebuilt, super::image_positions::Positions)> {
    use super::image_positions::Positions;
    let positions = match super::image_positions::recompute(conn, image.id)? {
        Positions::Recomputed { mismatched, .. } => Positions::Recomputed { mismatched, ocr_failed: filled.failed.len() },
        other => other,
    };
    let fresh = store::get_image(conn, image.id)?;
    let old: Vec<String> = [fresh.retext_path.clone(), fresh.retext_bg_path.clone()].into_iter().flatten().collect();
    Ok((build_image(conn, &fresh, &old)?, positions))
}

#[cfg(test)]
#[path = "image_retext_tests.rs"]
mod tests;
