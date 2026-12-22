//! 文字位置（P6b）：用 Windows 內建日文 OCR 找出每行、每個字的外框。文字內容以 Claude 讀圖為準，這裡只取位置。
//! 非 Windows（開發用 Linux 版）沒有 OCR：回傳空清單，Claude 的區塊全部算「未換字」，列給使用者手動處理。

use super::mask::Rect;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct OcrWord {
    pub t: String,
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct OcrLine {
    pub id: u32,
    pub words: Vec<OcrWord>,
}

impl OcrLine {
    pub fn text(&self) -> String {
        self.words.iter().map(|w| w.t.as_str()).collect()
    }

    /// 第 from～to 個字（含）的外框；索引超出範圍回 None
    pub fn span_rect(&self, from: usize, to: usize) -> Option<Rect> {
        let words = self.words.get(from..=to)?;
        Some(Rect {
            x0: words.iter().map(|w| w.x0).min()?,
            y0: words.iter().map(|w| w.y0).min()?,
            x1: words.iter().map(|w| w.x1).max()?,
            y1: words.iter().map(|w| w.y1).max()?,
        })
    }

    /// 這行大約能放幾個全形字（行寬 ÷ 行高），給 Claude 控制譯文長度
    pub fn budget(&self) -> usize {
        self.span_rect(0, self.words.len().saturating_sub(1))
            .map(|r| (r.width() as f32 / r.height().max(1) as f32).round().max(1.0) as usize)
            .unwrap_or(0)
    }
}

/// 解析 ocr.ps1 的輸出；沒有字的行丟掉
#[cfg(test)] // 正式流程用 parse_passes（一次多張）
pub fn parse(json: &str) -> Result<Vec<OcrLine>> {
    let json = json.trim_start_matches('\u{feff}').trim();
    if json.is_empty() {
        return Ok(Vec::new());
    }
    let lines: Vec<OcrLine> = serde_json::from_str(json).context("OCR 輸出格式不符")?;
    Ok(lines.into_iter().filter(|l| !l.words.is_empty()).collect())
}

/// ocr.ps1 一次處理多張圖的輸出：每張一個 pass
#[derive(Debug, Deserialize)]
pub struct Pass {
    /// Windows OCR 判斷的文字傾斜角度（度，順時針；沒有字時為 null）。字框是轉正後的座標（裁示 56）
    #[serde(default)]
    pub angle: Option<f64>,
    pub lines: Vec<OcrLine>,
}

/// 解析多張圖的輸出（順序同輸入）；沒有字的行丟掉
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_passes(json: &str) -> Result<Vec<Pass>> {
    let json = json.trim_start_matches('\u{feff}').trim();
    let passes: Vec<Pass> = serde_json::from_str(json).context("OCR 輸出格式不符")?;
    Ok(passes.into_iter().map(|p| Pass { lines: p.lines.into_iter().filter(|l| !l.words.is_empty()).collect(), ..p }).collect())
}

/// 小於這個角度（度）當作沒傾斜，不轉
const MIN_ANGLE: f64 = 0.05;

/// 裁示 56：Windows OCR 判斷文字傾斜時（TextAngle），回傳的是「把圖轉正後」的字框。
/// 依角度把每個字框的中心繞圖中心轉回原圖座標，大小不變（實例：B0HFJBNHFL 圖 10 斜 3.4°，字框整片偏到字的下方）
#[cfg_attr(not(windows), allow(dead_code))]
pub fn unrotate(lines: Vec<OcrLine>, angle: Option<f64>, width: u32, height: u32) -> Vec<OcrLine> {
    let Some(deg) = angle.filter(|a| a.abs() >= MIN_ANGLE) else { return lines };
    let (sin, cos) = deg.to_radians().sin_cos();
    let (cx, cy) = (width as f64 / 2.0, height as f64 / 2.0);
    let turn = |w: OcrWord| {
        let (mx, my) = ((w.x0 + w.x1) as f64 / 2.0, (w.y0 + w.y1) as f64 / 2.0);
        let (nx, ny) = (cx + (mx - cx) * cos - (my - cy) * sin, cy + (mx - cx) * sin + (my - cy) * cos);
        let (dx, dy) = ((nx - mx).round() as i32, (ny - my).round() as i32);
        OcrWord { x0: w.x0 + dx, x1: w.x1 + dx, y0: w.y0 + dy, y1: w.y1 + dy, ..w }
    };
    lines.into_iter().map(|l| OcrLine { id: l.id, words: l.words.into_iter().map(turn).collect() }).collect()
}

#[cfg_attr(not(windows), allow(dead_code))] // Linux 開發版沒有 OCR，只有測試用到
/// 縮小版的倍率：Windows OCR 認不出很大的字（例：每字約 100 像素高的標題），縮小一半再跑一次補抓
pub const SMALL_SCALE: i32 = 2;
#[cfg_attr(not(windows), allow(dead_code))]
/// 圖的短邊小於這個值就不跑縮小版（縮了字太小，只會多出雜訊）
pub const SMALL_PASS_MIN_SIDE: u32 = 800;

#[cfg_attr(not(windows), allow(dead_code))] // Linux 開發版沒有 OCR，只有測試用到
fn line_rect(l: &OcrLine) -> Rect {
    l.span_rect(0, l.words.len().saturating_sub(1)).unwrap_or(Rect { x0: 0, y0: 0, x1: 0, y1: 0 })
}

#[cfg_attr(not(windows), allow(dead_code))] // Linux 開發版沒有 OCR，只有測試用到
/// 兩個框重疊的面積佔較小那個框的比例
fn overlap_ratio(a: &Rect, b: &Rect) -> f32 {
    let w = (a.x1.min(b.x1) - a.x0.max(b.x0)).max(0) as f32;
    let h = (a.y1.min(b.y1) - a.y0.max(b.y0)).max(0) as f32;
    let small = (a.width() * a.height()).min(b.width() * b.height()).max(1) as f32;
    w * h / small
}

#[cfg_attr(not(windows), allow(dead_code))] // Linux 開發版沒有 OCR，只有測試用到
/// 同一列、左右相鄰的行合成一行（縮小版常把一行標題切成好幾段）
fn join_rows(lines: Vec<OcrLine>) -> Vec<OcrLine> {
    let mut sorted = lines;
    sorted.sort_by_key(|l| (line_rect(l).x0, line_rect(l).y0));
    let mut out: Vec<OcrLine> = Vec::new();
    for line in sorted {
        let r = line_rect(&line);
        let target = out.iter_mut().find(|o| {
            let p = line_rect(o);
            let v = (p.y1.min(r.y1) - p.y0.max(r.y0)) as f32;
            let h = p.height().max(r.height()) as f32;
            let gap = (r.x0 - p.x1) as f32;
            v >= 0.6 * p.height().min(r.height()) as f32 && gap >= -0.5 * h && gap <= 1.5 * h
        });
        match target {
            Some(o) => o.words.extend(line.words),
            None => out.push(line),
        }
    }
    out
}

#[cfg_attr(not(windows), allow(dead_code))] // Linux 開發版沒有 OCR，只有測試用到
/// 原尺寸的行全部保留；縮小版（座標乘回原尺寸、同列相鄰合併）只補原尺寸沒抓到的行；行號依序重編
pub fn merge_passes(full: Vec<OcrLine>, small: Vec<OcrLine>, scale: i32) -> Vec<OcrLine> {
    let scaled: Vec<OcrLine> = small
        .into_iter()
        .map(|l| OcrLine {
            id: l.id,
            words: l
                .words
                .into_iter()
                .map(|w| OcrWord { t: w.t, x0: w.x0 * scale, y0: w.y0 * scale, x1: w.x1 * scale, y1: w.y1 * scale })
                .collect(),
        })
        .collect();
    let full_rects: Vec<Rect> = full.iter().map(line_rect).collect();
    let extra = join_rows(scaled)
        .into_iter()
        .filter(|l| full_rects.iter().all(|f| overlap_ratio(f, &line_rect(l)) < 0.3));
    full.into_iter()
        .chain(extra)
        .enumerate()
        .map(|(i, l)| OcrLine { id: i as u32 + 1, words: l.words })
        .collect()
}

/// 給 Claude 的 OCR 清單（每行：id、OCR 文字、外框、字數預算、每個字的索引與 x 範圍）
pub fn prompt_listing(lines: &[OcrLine]) -> String {
    lines
        .iter()
        .map(|l| {
            let r = l.span_rect(0, l.words.len() - 1).unwrap_or(Rect { x0: 0, y0: 0, x1: 0, y1: 0 });
            let words: Vec<String> = l.words.iter().enumerate().map(|(i, w)| format!("{}:{}@{}-{}", i, w.t, w.x0, w.x1)).collect();
            format!("行{} 「{}」 框({},{})-({},{}) 約{}字 字：{}", l.id, l.text(), r.x0, r.y0, r.x1, r.y1, l.budget(), words.join(" "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

const SCRIPT: &str = include_str!("ocr.ps1");

/// 每次 OCR 各用一個暫存資料夾（行程編號＋流水號）：審閱頁重畫與背景翻譯可能同時跑 OCR，
/// 共用同一個資料夾會互相覆寫或刪掉對方的圖檔（審查 P21 r1 質詢）
#[cfg_attr(not(windows), allow(dead_code))]
fn unique_temp_dir(prefix: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("{prefix}_{}_{n}", std::process::id()))
}

/// 對一張圖跑 OCR。先轉成 PNG 暫存（WebP 等格式 Windows 解碼器不一定支援），結束後刪掉暫存
#[cfg(windows)]
pub fn run(image_path: &Path) -> Result<Vec<OcrLine>> {
    use anyhow::{anyhow, bail};
    use std::os::windows::process::CommandExt;
    let dir = unique_temp_dir("shopify_lister_ocr");
    std::fs::create_dir_all(&dir).context("建立 OCR 暫存資料夾失敗")?;
    let script = dir.join("ocr.ps1");
    // PowerShell 5 讀 UTF-8 腳本要有 BOM，否則註解中文會亂碼
    std::fs::write(&script, [b"\xEF\xBB\xBF".as_slice(), SCRIPT.as_bytes()].concat()).context("寫入 OCR 腳本失敗")?;
    // P43：照 EXIF 轉正後轉存 PNG（不帶 EXIF），字框座標跟換字、Claude 估範圍同一個方向
    let img = crate::image_upright::open(image_path).with_context(|| format!("讀不到圖片 {}", image_path.display()))?;
    let png = dir.join("input.png");
    img.save(&png).context("轉存 OCR 用 PNG 失敗")?;
    let small_png = dir.join("input_small.png");
    let with_small = img.width().min(img.height()) >= SMALL_PASS_MIN_SIDE;
    if with_small {
        let s = SMALL_SCALE as u32;
        img.resize_exact(img.width() / s, img.height() / s, image::imageops::FilterType::Triangle)
            .save(&small_png)
            .context("轉存縮小版 PNG 失敗")?;
    }
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(&script).arg(&png);
    if with_small {
        cmd.arg(&small_png);
    }
    let output = cmd
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .context("無法啟動 PowerShell 執行 OCR")?;
    for f in [&png, &small_png, &script] {
        let _ = std::fs::remove_file(f);
    }
    let _ = std::fs::remove_dir(&dir);
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        if err.contains("NO_JA_OCR") {
            bail!("Windows 沒有安裝日文 OCR（設定 → 時間與語言 → 語言 → 新增日文）");
        }
        return Err(anyhow!("OCR 失敗：{}", err.lines().next().unwrap_or("").trim()));
    }
    let mut passes = parse_passes(&String::from_utf8_lossy(&output.stdout))?.into_iter();
    // 各次的字框先依該次判斷的傾斜角度轉回（縮小版用縮小後的尺寸），再合併（裁示 56）
    let full = passes.next().map(|p| unrotate(p.lines, p.angle, img.width(), img.height())).unwrap_or_default();
    let s = SMALL_SCALE as u32;
    let small = passes.next().map(|p| unrotate(p.lines, p.angle, img.width() / s, img.height() / s)).unwrap_or_default();
    Ok(merge_passes(full, small, SMALL_SCALE))
}

/// 裁示 58：只裁切一塊（區塊只有大約範圍時的那一列）重跑 OCR，字框換回原圖座標。
/// 整張圖辨識時規格表常被讀成直的一欄一欄（B0HFJBNHFL 圖 3），單獨一列就讀得出橫的整行
#[cfg(windows)]
pub fn run_region(image_path: &Path, rect: &Rect) -> Result<Vec<OcrLine>> {
    let img = crate::image_upright::open(image_path).with_context(|| format!("讀不到圖片 {}", image_path.display()))?;
    let pad = rect.height() * REGION_PAD_PERCENT / 100;
    let (w, h) = (img.width() as i32, img.height() as i32);
    let (x0, y0) = ((rect.x0 - pad).max(0), (rect.y0 - pad).max(0));
    let (x1, y1) = ((rect.x1 + pad).min(w), (rect.y1 + pad).min(h));
    if x1 <= x0 || y1 <= y0 {
        return Ok(Vec::new());
    }
    let dir = unique_temp_dir("shopify_lister_region");
    std::fs::create_dir_all(&dir).context("建立 OCR 暫存資料夾失敗")?;
    let crop = dir.join("region.png");
    img.crop_imm(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32).save(&crop).context("轉存裁切圖失敗")?;
    let lines = run(&crop);
    let _ = std::fs::remove_file(&crop);
    let _ = std::fs::remove_dir(&dir);
    Ok(lines?
        .into_iter()
        .map(|l| OcrLine {
            words: l.words.into_iter().map(|wd| OcrWord { x0: wd.x0 + x0, x1: wd.x1 + x0, y0: wd.y0 + y0, y1: wd.y1 + y0, ..wd }).collect(),
            ..l
        })
        .collect())
}

/// 裁切範圍上下左右多留框高的幾 %（大約範圍常切到字）
#[cfg(windows)]
const REGION_PAD_PERCENT: i32 = 30;

#[cfg(not(windows))]
pub fn run_region(_image_path: &Path, _rect: &Rect) -> Result<Vec<OcrLine>> {
    Ok(Vec::new())
}

#[cfg(not(windows))]
pub fn run(_image_path: &Path) -> Result<Vec<OcrLine>> {
    let _ = SCRIPT;
    Ok(Vec::new())
}

#[cfg(test)]
mod temp_dir_tests {
    #[test]
    fn every_ocr_run_gets_its_own_temp_folder() {
        let (a, b) = (super::unique_temp_dir("shopify_lister_ocr"), super::unique_temp_dir("shopify_lister_ocr"));
        assert_ne!(a, b, "同時跑的兩次 OCR 不可共用暫存資料夾");
    }
}
