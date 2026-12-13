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
    !g.unchanged && g.pieces.is_empty() && !g.region && g.slant.is_none() && g.boxes.len() == 1 && !mixed::is_mixed(&g.glyphs)
}

fn similar(a: &Rect, b: &Rect) -> bool {
    let (lo, hi) = (a.height().min(b.height()).max(1) as f32, a.height().max(b.height()) as f32);
    hi <= lo * HEIGHT_RATIO
}

/// 同列分段的字高差上限（超大「2%」接小一號「添加」約 1.8 倍；各排各的會重疊）
const JOIN_HEIGHT_RATIO: f32 = 2.2;

/// b 緊接在 a 右邊、同一列。混色分段的框常互相重疊（橘段末字與白段首字框疊在一起），
/// 重疊在較矮者字高 0.35 倍內仍算緊接，合成一行排才不會字疊字
fn joins(a: &Rect, b: &Rect) -> bool {
    let overlap = a.y1.min(b.y1) - a.y0.max(b.y0);
    let h = a.height().min(b.height());
    let gap = b.x0 - a.x1;
    let ratio = a.height().max(b.height()) as f32 / h.max(1) as f32;
    ratio <= JOIN_HEIGHT_RATIO && overlap as f32 >= SAME_ROW * h as f32 && gap as f32 >= -0.35 * h as f32 && gap as f32 <= JOIN_GAP * h as f32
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
    let rep = components(groups.len(), |i, j| free(i) && free(j) && joins(&groups[i].boxes[0], &groups[j].boxes[0]));
    let base = groups.iter().filter_map(|g| g.run).max().map_or(0, |m| m + 1);
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let size = rep.iter().filter(|r| **r == rep[i]).count();
            if size >= 2 {
                Group { run: Some(base + rep[i] as u32), ..g.clone() }
            } else {
                g.clone()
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
    if !plain(g) && g.run.is_none() {
        return None;
    }
    let font = fonts.get(g.face, g.bold).ok()?;
    match g.run {
        Some(run) => {
            let idx = runs::members(groups, run);
            // 大小字混排分段（2%＋添加）不參與字級一致：聯集字級會把大字壓小
            let heights: Vec<i32> = idx.iter().filter_map(|k| groups[*k].boxes.first().map(Rect::height)).collect();
            if heights.iter().max().zip(heights.iter().min()).is_some_and(|(a, b)| *a as f32 > *b as f32 * 1.3) {
                return None;
            }
            let text: String = idx.iter().map(|k| groups[*k].zh.as_str()).collect();
            typeset::layout(&font, &text, &[line_rect(groups, i)?], runs::align(groups, &idx)).map(|l| l.px)
        }
        None => typeset::layout(&font, &g.zh, &g.boxes, g.align).map(|l| l.px),
    }
}

/// 清單列：同欄、左緣對齊、字高相近，列距可以到字高 2.5 倍（規格清單每列有圖示，列距大）。
/// 裁示：同一清單字體大小要一致，不要每列各自縮放
fn list_row(a: &Rect, b: &Rect) -> bool {
    let h = a.height().min(b.height()).max(1) as f32;
    let gap = (b.y0 - a.y1) as f32;
    similar(a, b)
        && (a.x0 - b.x0).abs() as f32 <= 0.6 * h
        && a.x1.min(b.x1) > a.x0.max(b.x0)
        && gap >= -0.3 * h
        && gap <= 2.5 * h
}

/// 每段的字級上限：上下相鄰的段落行/清單列取最小；不參與的是無限大
pub fn caps(groups: &[Group], fonts: &Fonts) -> Vec<f32> {
    let px: Vec<Option<f32>> = (0..groups.len()).map(|i| natural_px(groups, i, fonts)).collect();
    let rects: Vec<Option<Rect>> = (0..groups.len()).map(|i| px[i].and(line_rect(groups, i))).collect();
    let rep = components(groups.len(), |i, j| match (&rects[i], &rects[j]) {
        (Some(a), Some(b)) => groups[i].run.is_some_and(|r| groups[j].run == Some(r)) || stacked(a, b) || list_row(a, b),
        _ => false,
    });
    let pitch = |i: usize| min_pitch(&rects, &rep, rep[i]);
    (0..groups.len())
        .map(|i| {
            let fit = (0..groups.len()).filter(|j| rep[*j] == rep[i]).filter_map(|j| px[j]).fold(f32::INFINITY, f32::min);
            pitch(i).map_or(fit, |p| fit.min(p * DENSE_FILL / typeset::INK_RATIO))
        })
        .collect()
}

/// 同一段落（rep 相同）上下相鄰兩行的最小行距（上緣到上緣）；只有一行就回 None
fn min_pitch(rects: &[Option<Rect>], rep: &[usize], root: usize) -> Option<f32> {
    let members: Vec<Rect> = (0..rects.len()).filter(|i| rep[*i] == root).filter_map(|i| rects[i]).collect();
    members
        .iter()
        .flat_map(|a| members.iter().filter(move |b| stacked(a, b)).map(move |b| (b.y0 - a.y0) as f32))
        .filter(|p| *p > 0.0)
        .reduce(f32::min)
}

#[cfg(test)]
#[path = "paragraph_tests.rs"]
mod tests;
