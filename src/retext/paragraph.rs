//! 段落排版（使用者看 B0DGLNL2H1 圖 7：「中間的小字你怎麼反而做的比上面那行字體還大? 還不連貫」）
//! 1. 同一列緊接的段合成一行排（例：粗體「約1~2行內…」接「的字數為佳。」、「字體：如下所示。」接紅字「恕無法指定字體。」），
//!    用 run 的機制：在各段框的聯集內一起排、各段保留自己的顏色，中間不再空一截。
//! 2. 上下相鄰的段落行字級一致：各行自己排得下的字級取最小（框高差一兩個像素，字就忽大忽小）。

use super::mask::Rect;
use super::typeset;
use super::{mixed, runs, Fonts, Group};

/// 同列兩段的間距不超過字高的這個倍數才算緊接
const JOIN_GAP: f32 = 0.6;
/// 兩框垂直重疊至少較矮者高度的這個比例才算同一列
const SAME_ROW: f32 = 0.7;
/// 字高差在這個倍數內才算同一段落的字
const HEIGHT_RATIO: f32 = 1.3;
/// 上下兩行的間距不超過字高的這個倍數才算相鄰行
const LINE_GAP: f32 = 0.5;
/// 段落有兩行以上時，字的筆畫高度不超過最小行距的這個倍數（裁示 55：圖 7 行距密，中文字上下黏在一起）
const DENSE_FILL: f32 = 0.8;

/// 一般排字的單行段（表格、範圍估計、斜字、大小字混排、多行、不畫的都不算）
fn plain(g: &Group) -> bool {
    sized(g) && !mixed::is_mixed(&g.glyphs)
}

/// 參與字級一致的單行段（含大小字混排：規格清單每列數字比標籤大，
/// 排除混排會讓整份清單字級一致完全沒套用，各列大小不一）
fn sized(g: &Group) -> bool {
    // P7h：照原字數推回字級分行排的段（text_px）自己排，不併進同列的行（圖 4「安裝20秒」被併進「緊急廁所」那行、畫到圓外）
    !g.unchanged && g.pieces.is_empty() && !g.region && g.slant.is_none() && g.boxes.len() == 1 && g.text_px.is_none()
}

fn similar(a: &Rect, b: &Rect) -> bool {
    let (lo, hi) = (
        a.height().min(b.height()).max(1) as f32,
        a.height().max(b.height()) as f32,
    );
    hi <= lo * HEIGHT_RATIO
}

/// 同列分段的字高差上限（超大「2%」接「添加」約 2～2.4 倍；各排各的會重疊，
/// 或後段被當一般段被鄰近小字字級上限縮成小字。裁示：右側字級多少左側就多少）
const JOIN_HEIGHT_RATIO: f32 = 2.8;
/// 同列兩段的框最多重疊較矮者字高的這個倍數（框兩側各放寬 0.6 字高）
const JOIN_OVERLAP: f32 = 1.3;

/// b 緊接在 a 右邊、同一列。混色分段的框常互相重疊（橘段末字與白段首字框疊在一起），
/// 重疊在 JOIN_OVERLAP 內仍算緊接，合成一行排才不會字疊字
fn joins(a: &Rect, b: &Rect) -> bool {
    let overlap = a.y1.min(b.y1) - a.y0.max(b.y0);
    let h = a.height().min(b.height());
    let gap = b.x0 - a.x1;
    let ratio = a.height().max(b.height()) as f32 / h.max(1) as f32;
    // 裁示 66：框左右各放寬 0.6 字高（clip_to_glyph_span），相鄰兩段的框本來就會重疊到 1.2 字高；
    // 重疊上限 0.35 會讓「刻名位置：」「腮紅刷金屬部分」各排各的，中間空一大段（B0DGLNL2H1 圖 6）。
    // b 要整個在 a 右邊（左右緣都比 a 右），不是包在 a 裡的框
    ratio <= JOIN_HEIGHT_RATIO
        && overlap as f32 >= SAME_ROW * h as f32
        && gap as f32 >= -JOIN_OVERLAP * h as f32
        && b.x0 > a.x0
        && b.x1 > a.x1
        && gap as f32 <= JOIN_GAP * h as f32
}

/// b 是 a 的下一行（水平有重疊、間距很小）
fn stacked(a: &Rect, b: &Rect) -> bool {
    let h = a.height().min(b.height()) as f32;
    let gap = (b.y0 - a.y1) as f32;
    similar(a, b) && a.x1.min(b.x1) > a.x0.max(b.x0) && gap >= -0.3 * h && gap <= LINE_GAP * h
}

fn find(parent: &mut [usize], i: usize) -> usize {
    let mut r = i;
    while parent[r] != r {
        r = parent[r];
    }
    parent[i] = r;
    r
}

/// 依 linked 把序號分組：每個序號所屬組的代表（最小序號）
fn components(n: usize, linked: impl Fn(usize, usize) -> bool) -> Vec<usize> {
    let mut parent: Vec<usize> = (0..n).collect();
    for i in 0..n {
        for j in 0..n {
            if i != j && linked(i, j) {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                parent[a.max(b)] = a.min(b);
            }
        }
    }
    (0..n).map(|i| find(&mut parent, i)).collect()
}

/// 同一列緊接的一般段標成同一個 run；已有 run 的不動。
/// 編號接在既有 run 最大值之後（既有 run 是翻譯時依 Claude 區塊序號定的，跟這裡過濾後的序號對不上，拿序號當編號會撞號）
pub fn auto_runs(groups: &[Group]) -> Vec<Group> {
    let free = |i: usize| plain(&groups[i]) && groups[i].run.is_none();
    let rep = components(groups.len(), |i, j| {
        free(i) && free(j) && joins(&groups[i].boxes[0], &groups[j].boxes[0])
    });
    let base = groups
        .iter()
        .filter_map(|g| g.run)
        .max()
        .map_or(0, |m| m + 1);
    // 裁示 59：單獨的段緊接在已合成一行（翻譯時同一條 OCR 行拆出的 run）的段旁邊，也併進那一行。
    // 實例：B0HFJBNHFL 圖 11 底部「アウトドア／や登山時の携帯に便利」被 OCR 切成兩行，後段已是 run，
    // 「戶外」單獨靠左排，中間空一大段
    // 只有標點的段（「を。」譯成「。」）不併：併進去整行分散對齊，句點跟前面的字隔一段（B0HFJBNHFL 圖 9）
    let joined_run = |i: usize| {
        if !groups[i].zh.chars().any(char::is_alphanumeric) {
            return None;
        }
        groups.iter().find_map(|o| {
            let r = o.run?;
            let (a, b) = (&groups[i].boxes[0], o.boxes.first()?);
            (!o.unchanged && (joins(a, b) || joins(b, a))).then_some(r)
        })
    };
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let size = rep.iter().filter(|r| **r == rep[i]).count();
            if size >= 2 {
                Group {
                    run: Some(base + rep[i] as u32),
                    ..g.clone()
                }
            } else if let Some(run) = free(i).then(|| joined_run(i)).flatten() {
                Group { run: Some(run), ..g.clone() }
            } else {
                g.clone()
            }
        })
        .collect()
}

/// 框夾回原字框範圍（左右各留 0.6 字高、上下 0.35 字高）：
/// 框被鄰行/右欄撐大時，譯文照原字位置與大小排，不壓到色帶/右欄。
/// 裁示：原圖字級多大譯文就多大，超框小一級、絕不壓到其它物品
pub fn clip_to_glyph_span(groups: &[Group]) -> Vec<Group> {
    groups
        .iter()
        .map(|g| {
            if !sized(g) || g.glyphs.is_empty() {
                return g.clone();
            }
            let b = g.boxes[0];
            let h = mixed::median_height(&g.glyphs).unwrap_or(b.height());
            let (gx0, gy0) = (
                g.glyphs.iter().map(|o| o.rect.x0).min().unwrap_or(b.x0),
                g.glyphs.iter().map(|o| o.rect.y0).min().unwrap_or(b.y0),
            );
            let (gx1, gy1) = (
                g.glyphs.iter().map(|o| o.rect.x1).max().unwrap_or(b.x1),
                g.glyphs.iter().map(|o| o.rect.y1).max().unwrap_or(b.y1),
            );
            let rect = Rect {
                x0: b.x0.max(gx0 - h * 3 / 5),
                y0: b.y0.max(gy0 - h * 7 / 20),
                x1: b.x1.min(gx1 + h * 3 / 5),
                y1: b.y1.min(gy1 + h * 7 / 20),
            };
            if rect.width() <= 0 || rect.height() <= 0 {
                return g.clone();
            }
            Group {
                boxes: vec![rect],
                ..g.clone()
            }
        })
        .collect()
}

/// 每段排字用的外框：run 用聯集，其他用自己的框
fn line_rect(groups: &[Group], i: usize) -> Option<Rect> {
    match groups[i].run {
        Some(run) => runs::union(groups, &runs::members(groups, run)),
        None => groups[i].boxes.first().copied(),
    }
}

/// 這段自己排得下的字級（run 以整行算）；排不下或不參與回 None
fn natural_px(groups: &[Group], i: usize, fonts: &Fonts) -> Option<f32> {
    let g = &groups[i];
    if !sized(g) && g.run.is_none() {
        return None;
    }
    let font = fonts.for_group(g).ok()?;
    match g.run {
        Some(run) => {
            let idx = runs::members(groups, run);
            // 大小字混排分段（2%＋添加）不參與字級一致：聯集字級會把大字壓小
            let heights: Vec<i32> = idx
                .iter()
                .filter_map(|k| groups[*k].boxes.first().map(Rect::height))
                .collect();
            if heights
                .iter()
                .max()
                .zip(heights.iter().min())
                .is_some_and(|(a, b)| *a as f32 > *b as f32 * 1.3)
            {
                return None;
            }
            let text: String = idx.iter().map(|k| groups[*k].zh.as_str()).collect();
            typeset::layout(
                &font,
                &text,
                &[line_rect(groups, i)?],
                runs::align(groups, &idx),
            )
            .map(|l| l.px)
        }
        None if mixed::is_mixed(&g.glyphs) => {
            mixed::layout_capped(&font, &g.zh, &g.boxes[0], &g.glyphs, g.align, f32::INFINITY, g.ink_height).map(|l| l.px)
        }
        None => {
            typeset::layout_measured(
                &font,
                &g.zh,
                &g.boxes,
                g.align,
                mixed::glyph_cap(&g.glyphs),
                g.ink_height,
                g.ink_center,
            )
            .map(|l| l.px)
        }
    }
}

/// 清單列：同欄、字高相近，列距可以到字高 2.5 倍（規格清單每列有圖示，列距大）。
/// 左緣容許一列偏左壓到圖示（校正框吃進圖示）：水平重疊夠多仍算同清單，
/// 之後 normalize_lists 把偏左的左緣拉回同欄。裁示：同一清單字體大小要一致
fn list_row(a: &Rect, b: &Rect) -> bool {
    let h = a.height().min(b.height()).max(1) as f32;
    let gap = (b.y0 - a.y1) as f32;
    let overlap = a.x1.min(b.x1) - a.x0.max(b.x0);
    similar(a, b)
        && (a.x0 - b.x0).abs() as f32 <= 2.0 * h
        && overlap * 3 >= a.width().min(b.width())
        && gap >= -0.3 * h
        && gap <= 2.5 * h
}

fn median(mut values: Vec<i32>) -> Option<i32> {
    values.sort_unstable();
    values.get(values.len() / 2).copied()
}

/// 清單正規化（三列以上才動）：偏左壓到圖示的左緣拉回同欄中位數；
/// 各列框高與字框高（英數/漢字分開）取同清單中位數，字級才會真正一致，
/// 不受各列 OCR 框高誤差影響。垂直中心不動，基線照原列
pub fn normalize_lists(groups: &[Group]) -> Vec<Group> {
    let rep = components(groups.len(), |i, j| {
        sized(&groups[i])
            && sized(&groups[j])
            && groups[i].run.is_none()
            && groups[j].run.is_none()
            && list_row(&groups[i].boxes[0], &groups[j].boxes[0])
    });
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let members: Vec<usize> = (0..groups.len()).filter(|j| rep[*j] == rep[i]).collect();
            if members.len() < 3 || !sized(g) || g.run.is_some() {
                return g.clone();
            }
            let boxes: Vec<Rect> = members.iter().map(|j| groups[*j].boxes[0]).collect();
            let x0_med = median(boxes.iter().map(|b| b.x0).collect()).unwrap_or(g.boxes[0].x0);
            let h_med =
                median(boxes.iter().map(Rect::height).collect()).unwrap_or(g.boxes[0].height());
            let b = g.boxes[0];
            let center = (b.y0 + b.y1) / 2;
            let x0 = if (b.x0 as f32) < x0_med as f32 - 0.25 * b.height() as f32 {
                x0_med
            } else {
                b.x0
            };
            let rect = Rect {
                x0,
                y0: center - h_med / 2,
                x1: b.x1.max(x0 + 1),
                y1: center - h_med / 2 + h_med,
            };
            // 字框高分英數/漢字兩類取中位數（數字本來就比標籤大，照原比例；各列一致）
            // 數字/單位字母/漢字分開：數字本來大、單位跟標籤一樣大，不可混算中位數
            let class = |t: &str| -> Option<u8> {
                if t.chars().any(|c| c.is_ascii_digit()) {
                    Some(2)
                } else if t.is_ascii()
                    && t.chars().any(|c| c.is_ascii_alphabetic())
                {
                    Some(1)
                } else if t.chars().any(|c| c.is_alphanumeric()) {
                    Some(0)
                } else {
                    None
                }
            };
            let glyphs = g
                .glyphs
                .iter()
                .map(|gl| {
                    let Some(want) = class(&gl.t) else {
                        return gl.clone();
                    };
                    let heights: Vec<i32> = members
                        .iter()
                        .flat_map(|j| groups[*j].glyphs.iter())
                        .filter(|o| class(&o.t) == Some(want))
                        .map(|o| o.rect.height())
                        .collect();
                    let Some(h) = median(heights) else {
                        return gl.clone();
                    };
                    let c = (gl.rect.y0 + gl.rect.y1) / 2;
                    mixed::GlyphBox {
                        t: gl.t.clone(),
                        rect: Rect {
                            y0: c - h / 2,
                            y1: c - h / 2 + h,
                            ..gl.rect
                        },
                    }
                })
                .collect();
            // 實測墨跡高取同清單中位數：單列碎段量到的小墨跡不可把
            // 整列字級拉小（圖10）；中心照同清單「墨跡中心－框中心」
            // 偏移的中位數，單列量測偏移不整列漂移
            let mut inks: Vec<f32> = members
                .iter()
                .filter_map(|j| groups[*j].ink_height)
                .filter(|h| *h > 0.0)
                .collect();
            inks.sort_by(f32::total_cmp);
            let ink_height = inks.get(inks.len() / 2).copied().or(g.ink_height);
            let mut offsets: Vec<f32> = members
                .iter()
                .filter_map(|j| {
                    let o = &groups[*j];
                    o.ink_center
                        .map(|c| c - (o.boxes[0].y0 + o.boxes[0].y1) as f32 / 2.0)
                })
                .collect();
            offsets.sort_by(f32::total_cmp);
            let ink_center = offsets
                .get(offsets.len() / 2)
                .map(|off| (rect.y0 + rect.y1) as f32 / 2.0 + off)
                .or(g.ink_center);
            Group {
                boxes: vec![rect],
                glyphs,
                ink_height,
                ink_center,
                ..g.clone()
            }
        })
        .collect()
}

/// 清單列自己排得下的字級差在這個倍數內才算同一份清單（字級一致是修框高差一兩像素的忽大忽小）
const LIST_PX_RATIO: f32 = 1.15;

/// 裁示 66：標題跟下面的說明列框高相近時（B0DGLNL2H1 圖 6 紅字標題 28／說明列 23，字級 28.4／23.2），
/// 不可被當成同一份清單，把標題縮成說明字大小。字級差得多但左緣對齊的
/// 仍是同一份清單（長的一列照寬度縮小，整份一起縮；左緣已由 normalize_lists 拉齊）
fn close_px(a: Option<f32>, b: Option<f32>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.max(b) <= a.min(b) * LIST_PX_RATIO,
        _ => false,
    }
}

/// 左緣對齊（差不到較矮者字高的 1/4）
fn same_left(a: &Rect, b: &Rect) -> bool {
    ((a.x0 - b.x0).abs() as f32) <= 0.25 * a.height().min(b.height()) as f32
}

/// 每段的字級上限：上下相鄰的段落行/清單列取最小；不參與的是無限大
pub fn caps(groups: &[Group], fonts: &Fonts) -> Vec<f32> {
    let px: Vec<Option<f32>> = (0..groups.len())
        .map(|i| natural_px(groups, i, fonts))
        .collect();
    let rects: Vec<Option<Rect>> = (0..groups.len())
        .map(|i| px[i].and(line_rect(groups, i)))
        .collect();
    // 依框高分群再分組：相鄰列字高漸小（大標→說明→註腳）時，
    // 只看相鄰相似會一路鏈到最小字，把大字縮成小字（圖7「添加」）。
    // 裁示：右側字級多少左側就多少，字級一致只在同高度群內取最小
    let mut order: Vec<usize> = (0..groups.len()).filter(|i| rects[*i].is_some()).collect();
    order.sort_by_key(|i| rects[*i].map_or(0, |r| r.height()));
    let mut cluster = vec![usize::MAX; groups.len()];
    let (mut cid, mut base_h) = (0usize, None::<i32>);
    for i in order {
        let h = rects[i].map_or(0, |r| r.height());
        match base_h {
            Some(b) if h as f32 <= b as f32 * 1.35 => {}
            _ => {
                cid += 1;
                base_h = Some(h);
            }
        }
        cluster[i] = cid;
    }
    let rep = components(groups.len(), |i, j| match (&rects[i], &rects[j]) {
        (Some(a), Some(b)) => {
            cluster[i] == cluster[j]
                && (groups[i].run.is_some_and(|r| groups[j].run == Some(r))
                    || stacked(a, b)
                    || (list_row(a, b) && (close_px(px[i], px[j]) || same_left(a, b))))
        }
        _ => false,
    });
    let pitch = |i: usize| min_pitch(&rects, &rep, rep[i]);
    (0..groups.len())
        .map(|i| {
            // 同清單取偏小字級整組一致，但單一異常列（碎框量到小字級）
            // 不可把整份清單拉成小字：列數夠多時取下五分位，跳過最
            // 小的異常值；異常列自己排字時照寬度縮，不連累其他列
            let mut fits: Vec<f32> = (0..groups.len())
                .filter(|j| rep[*j] == rep[i])
                .filter_map(|j| px[j])
                .collect();
            fits.sort_by(f32::total_cmp);
            let fit = fits
                .get(fits.len() / 5)
                .copied()
                .unwrap_or(f32::INFINITY);
            pitch(i).map_or(fit, |p| fit.min(p * DENSE_FILL / typeset::INK_RATIO))
        })
        .collect()
}

/// 同一段落（rep 相同）上下相鄰兩行的最小行距（上緣到上緣）；只有一行就回 None
fn min_pitch(rects: &[Option<Rect>], rep: &[usize], root: usize) -> Option<f32> {
    let members: Vec<Rect> = (0..rects.len())
        .filter(|i| rep[*i] == root)
        .filter_map(|i| rects[i])
        .collect();
    // 行距同理：重複碎段跟原列只差幾像素的假行距不可把字級壓小，
    // 列數夠多時取下五分位
    let mut pitches: Vec<f32> = members
        .iter()
        .flat_map(|a| {
            members
                .iter()
                .filter(move |b| stacked(a, b))
                .map(move |b| (b.y0 - a.y0) as f32)
        })
        .filter(|p| *p > 0.0)
        .collect();
    pitches.sort_by(f32::total_cmp);
    pitches.get(pitches.len() / 5).copied()
}

#[cfg(test)]
#[path = "paragraph_tests.rs"]
mod tests;
