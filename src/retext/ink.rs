//! 微斜文字的字高（裁示 58）：整行往右上斜 2～5°（未達斜字門檻 6°）時，
//! 整框的墨跡列範圍＝字高＋傾斜爬升，寬的段被量大、窄的段被量小（B0HFJBNHFL 圖 8「遇到熊時，只要這瓶冷靜應對」三段一段比一段小）。
//! 做法：沿 x 每隔約一個字寬取一小窗量局部字高；各窗中心連成的線明顯傾斜時，字高改用局部字高的中位數。

use super::mask::{self, Rect};
use super::{paragraph, runs, Group};
use image::{GrayImage, RgbaImage};

/// run 重量字高時，聯集上下各多看行高的幾 %（斜字被框切掉的字頂）
const RUN_GROW_PERCENT: i32 = 20;
/// 窗高不到局部字高的這個倍數算標點，不拿來算傾斜
const GLYPH_SHARE: f32 = 0.6;
/// 小窗至少要有幾個窗才判斷得出傾斜
const MIN_WINDOWS: usize = 3;
/// 傾斜爬升（整段寬 × 斜率）至少是局部字高的這個倍數才算斜（字形高低不齊的雜訊約 0.1）
const MIN_RISE: f32 = 0.25;

/// `points`：框內、墨跡列範圍內的筆畫像素；`window`：小窗寬（約一個字寬，用框高）。
/// 判斷為微斜時回傳局部字高中位數，否則 None
pub(super) fn tilt_corrected(points: &[(i32, i32)], window: i32) -> Option<f32> {
    let window = window.max(8);
    let (x_min, x_max) = (points.iter().map(|p| p.0).min()?, points.iter().map(|p| p.0).max()?);
    let need = (window / 2).max(4) as usize;
    let windows: Vec<(f32, i32, i32)> = (x_min..=x_max)
        .step_by(window as usize)
        .filter_map(|x0| {
            let ys: Vec<i32> = points.iter().filter(|p| p.0 >= x0 && p.0 < x0 + window).map(|p| p.1).collect();
            (ys.len() >= need).then(|| ((x0 as f32) + window as f32 / 2.0, *ys.iter().min().unwrap_or(&0), *ys.iter().max().unwrap_or(&0)))
        })
        .collect();
    if windows.len() < MIN_WINDOWS {
        return None;
    }
    let mut heights: Vec<f32> = windows.iter().map(|w| (w.2 - w.1 + 1) as f32).collect();
    heights.sort_by(f32::total_cmp);
    let local = heights[heights.len() / 2];
    // 標點（「、」）的窗很矮、位置偏下，會把斜率拉平：只用夠高的窗算傾斜
    let windows: Vec<(f32, i32, i32)> = windows.into_iter().filter(|w| (w.2 - w.1 + 1) as f32 >= GLYPH_SHARE * local).collect();
    if windows.len() < MIN_WINDOWS {
        return None;
    }
    let n = windows.len() as f32;
    let mean_x = windows.iter().map(|w| w.0).sum::<f32>() / n;
    let mean_c = windows.iter().map(|w| (w.1 + w.2) as f32 / 2.0).sum::<f32>() / n;
    let sxx: f32 = windows.iter().map(|w| (w.0 - mean_x).powi(2)).sum();
    let sxy: f32 = windows.iter().map(|w| (w.0 - mean_x) * ((w.1 + w.2) as f32 / 2.0 - mean_c)).sum();
    if sxx <= 0.0 {
        return None;
    }
    let span = windows.last()?.0 - windows.first()?.0;
    let rise = (sxy / sxx).abs() * span;
    (rise >= MIN_RISE * local).then_some(local)
}

/// 同一行被拆成幾段（run）時，各段的框各自切掉一部分斜字（窗頂都卡在框頂），量到的字高偏小又不一致。
/// 各段字高相近（不是大小字混排）時，改在整行聯集（上下各多看 0.2 行高）重量一次，各段共用這個字高
pub(crate) fn measure_runs(original: &RgbaImage, groups: &[Group]) -> Vec<Group> {
    let labelled = paragraph::auto_runs(&paragraph::normalize_lists(&paragraph::clip_to_glyph_span(groups)));
    let mut out = groups.to_vec();
    let mut ids: Vec<u32> = labelled.iter().filter_map(|g| g.run).collect();
    ids.sort_unstable();
    ids.dedup();
    let (w, h) = original.dimensions();
    for run in ids {
        let idx = runs::members(&labelled, run);
        let inks: Vec<f32> = idx.iter().filter_map(|i| groups[*i].ink_height).collect();
        if idx.len() < 2 || inks.len() != idx.len() {
            continue;
        }
        let (lo, hi) = inks.iter().fold((f32::MAX, 0f32), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        let Some(u) = runs::union(&labelled, &idx) else { continue };
        if hi > lo * runs::MIXED_SEGMENT_RATIO {
            continue;
        }
        let grow = u.height() * RUN_GROW_PERCENT / 100;
        let area = Rect { y0: (u.y0 - grow).max(0), y1: (u.y1 + grow).min(h as i32), ..u };
        let mut scratch = GrayImage::new(w, h);
        let measured = mask::mark_text_sized(original, &area, mask::PAD, u.height(), &mut scratch);
        if let Some(ink) = measured.ink_height {
            for i in idx {
                out[i].ink_height = Some(ink);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一排方塊字，每字寬 30、高 30、間隔 4；每往右一字上移 `step` 像素
    fn line(step: i32) -> Vec<(i32, i32)> {
        (0..9)
            .flat_map(|k| {
                let (x0, y0) = (k * 34, 40 - k * step);
                (y0..y0 + 30).flat_map(move |y| (x0..x0 + 30).map(move |x| (x, y)))
            })
            .collect()
    }

    #[test]
    fn slightly_tilted_line_is_measured_by_local_height() {
        // 每字上移 2 像素（約 3.4°）：整段列範圍 46，局部字高約 30
        let h = tilt_corrected(&line(2), 46).expect("判斷為微斜");
        assert!((30.0..=34.0).contains(&h), "{h}");
    }

    #[test]
    fn level_line_keeps_the_band_height() {
        assert_eq!(tilt_corrected(&line(0), 30), None);
    }
}
