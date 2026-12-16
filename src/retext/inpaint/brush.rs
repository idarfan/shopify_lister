//! 柔和色帶（金色帶標題）上的筆刷線重畫（P28）。
//! 擦字影的範圍會蓋到字下方沒被字壓住的筆刷；之前一欄一欄延伸、接線，接到的位置跟原筆刷差幾列，
//! 筆刷上緣就是一排鋸齒小方塊（使用者回報 B084DRZ4JQ 圖 5、6）。
//! 這裡改照原圖找筆刷：範圍內跟筆刷同亮度的像素逐欄串成一條，上下緣取前後多欄的中位數；
//! 帶內要擦的像素放回原圖（被白字壓住的換成這一欄的筆刷色），先前接的線撤回交給後面塗底色。
//! 保護的原圖裝飾（遮罩 128）不動。

use super::{luma, median_luma, ThickLimit, BRUSH_BRIGHTER, BRUSH_GLOW_SHARE, BRUSH_MIN_LIFT, PROTECTED};
use crate::retext::mask::{median_color, Rect};
use image::{GrayImage, Rgba, RgbaImage};

/// 上下緣取前後各幾欄的中位數
const SMOOTH_SPAN: usize = 8;
/// 筆刷像素的顏色離「底色→筆刷色」直線最多這麼遠（金色筆刷約 5，原字字邊的灰白約 19～25）
const BRUSH_HUE: f32 = 12.0;
/// 比這個細的段不算筆刷
const MIN_THICK: i32 = 3;
/// 乾淨的底色最多比底色暗這麼多（再暗是字影）
const CLEAR_DARK: f32 = 6.0;
/// 筆刷上下緣的柔邊列數：這裡的暗像素是筆刷本來的漸層，照原圖放
const SOFT_EDGE: i32 = 2;
/// 帶子內部比補色暗這麼多的是原字邊緣變暗的像素
const INNER_DARK: f32 = 12.0;
/// 淡的筆刷（比底色亮不多）暗點門檻改成亮度差的這個比例（B084DRZ4JQ 圖 6 x≈968：筆刷只比底色亮 22，暗 6 的點就看得出來）
const DARK_SHARE: f32 = 0.25;
/// 被蓋住的像素照左右各這麼多欄露出的筆刷取色
const REF_COLS: usize = 6;
/// 取色的參考欄離最近那欄最多這麼遠：跨過空隙取到遠處明暗不同的筆刷，補出來是一條暗直線（B084DRZ4JQ 圖 6 x≈655）
const REF_SPAN: i32 = 12;
/// 已畫過的筆刷上下這麼多列內，另一條不再畫
const TAKEN_GAP: i32 = 3;
/// 串得夠長才算筆刷（太短的是圖示、標點）
const MIN_CHAIN: usize = 20;
/// 下一欄的段跟這一欄上緣、下緣或中心差多少列內算同一條
const LINK_STEP: i32 = 3;
/// 可以跳過幾欄沒段的空隙還算同一條（筆刷被白字整段壓住）
const LINK_GAP: i32 = 120;
/// 隔幾欄才接上時，每多一欄可以多差多少列：筆刷是弧線
const LINK_SLOPE: f32 = 0.15;
/// 一條裡至少這個比例的欄在原圖看得到（不在遮罩內或是保護的裝飾）：
/// 整條都在擦字範圍內的是被擦的字的光暈，不是筆刷
const MIN_VISIBLE: f32 = 0.3;

/// 一欄的筆刷段：(x, 上緣, 下緣, 這欄看得到原圖筆刷)
pub(super) type Seg = (i32, i32, i32, bool);
type Chain = Vec<Seg>;

/// 筆刷亮度範圍：底色到筆刷的 `BRUSH_GLOW_SHARE` 起，比筆刷亮 `BRUSH_BRIGHTER` 為止（更亮是白字）
pub(super) struct Tone {
    pub(super) floor: f32,
    pub(super) top: f32,
    pub(super) ground: [f32; 3],
    pub(super) core: [f32; 3],
}

impl Tone {
    /// 筆刷像素：亮度在範圍內，而且顏色在「底色→筆刷色」這條線附近。
    /// 原字字邊的灰白像素亮度跟筆刷差不多，但不是金色；當成筆刷放回或拿來內插，那段筆刷就偏灰、發糊
    pub(super) fn is_brush(&self, p: &Rgba<u8>) -> bool {
        (self.floor..=self.top).contains(&luma(p)) && self.off_line(p) <= BRUSH_HUE
    }

    /// 乾淨的底色（或筆刷外的柔和光暈）：比筆刷範圍暗、不比底色暗太多（字影）、顏色在「底色→筆刷色」線上（不是字邊的灰白）。
    /// 筆刷段的上下緣外面是這種像素，才算看得到真正的邊
    pub(super) fn is_clear_ground(&self, p: &Rgba<u8>) -> bool {
        let l = luma(p);
        let ground = 0.299 * self.ground[0] + 0.587 * self.ground[1] + 0.114 * self.ground[2];
        l < self.floor && l >= ground - CLEAR_DARK && self.off_line(p) <= BRUSH_HUE
    }

    /// 像素離「底色→筆刷色」直線的距離
    fn off_line(&self, p: &Rgba<u8>) -> f32 {
        let d: [f32; 3] = [0, 1, 2].map(|c| self.core[c] - self.ground[c]);
        let v: [f32; 3] = [0, 1, 2].map(|c| p.0[c] as f32 - self.ground[c]);
        let len2: f32 = d.iter().map(|x| x * x).sum::<f32>().max(1.0);
        let t = d.iter().zip(&v).map(|(a, b)| a * b).sum::<f32>() / len2;
        (0..3).map(|c| (v[c] - t * d[c]).powi(2)).sum::<f32>().sqrt()
    }
}

/// `base`：放回裝飾前的修補結果（撤回接線時用）
pub(super) fn redraw(img: &RgbaImage, mask: &GrayImage, base: &RgbaImage, out: &mut RgbaImage, bridged: &mut GrayImage, limit: &ThickLimit) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    for r in &limit.soft {
        let r = Rect { x0: r.x0.max(0), y0: r.y0.max(0), x1: r.x1.min(w), y1: r.y1.min(h) };
        let Some(tone) = brush_tone(img, mask, &r) else {
            continue;
        };
        let m = |x: i32, y: i32| mask.get_pixel(x as u32, y as u32).0[0];
        let on = |x: i32, y: i32| tone.is_brush(img.get_pixel(x as u32, y as u32));
        let clear = |x: i32, y: i32| y >= 0 && y < h && tone.is_clear_ground(img.get_pixel(x as u32, y as u32));
        let mut chains: Vec<Chain> = Vec::new();
        for x in r.x0..r.x1 {
            for (t, b) in column_runs(x, r.y0, r.y1, &on) {
                // 1～2 列細的是字邊的淡線，連起來會畫出一條細鬼影；太粗的是成片光暈
                if b - t + 1 < MIN_THICK || b - t + 1 >= 2 * limit.local(x, (t + b) / 2) {
                    continue;
                }
                let seen = (t..=b).any(|y| m(x, y) != 255);
                link(&mut chains, (x, t, b, seen));
            }
        }
        let mut brushes: Vec<&Chain> = chains.iter().filter(|c| is_brush(c)).collect();
        // 長的先畫；短的那條在已畫過的筆刷旁就不畫（B084DRZ4JQ 圖 6：主筆刷上方的零星小段隔著幾百欄串成一條，
        // 內插補出一整段偏高 4 列的帶子疊在主筆刷上）
        brushes.sort_by_key(|c| std::cmp::Reverse(c.len()));
        let mut taken = Taken::default();
        if brushes.is_empty() {
            continue;
        }
        withdraw(&r, mask, base, out, bridged);
        // 先讓每條畫自己有段的欄，全部畫完才補段與段之間的空隙：長的那條尾端接到雜點時，
        // 內插補出的斜帶會先佔走另一條真正筆刷的位置（B084DRZ4JQ 圖 5 x≈836～878 的偏低一截）
        let ground = 0.299 * tone.ground[0] + 0.587 * tone.ground[1] + 0.114 * tone.ground[2];
        let painted: Vec<Vec<(i32, (i32, i32))>> = brushes.iter().map(|c| paint(c, img, mask, out, bridged, (&on, &clear, ground), &mut taken)).collect();
        for cols in &painted {
            bridge_gaps(cols, mask, out, bridged, &mut taken);
        }
        let shorts: Vec<&Chain> = chains.iter().filter(|c| !is_brush(c) && visible_enough(c)).collect();
        for c in shorts.iter().filter(|c| brushes.iter().any(|b| joins(c, b))) {
            restore_branch(c, mask, img, out, bridged, &on);
        }
    }
}

/// 範圍內保護的筆刷像素與沒擦的底色算出筆刷亮度範圍；沒有保護像素或筆刷不比底色亮就不處理
fn brush_tone(img: &RgbaImage, mask: &GrayImage, r: &Rect) -> Option<Tone> {
    let px = |want: u8| {
        (r.y0..r.y1)
            .flat_map(|y| (r.x0..r.x1).map(move |x| (x, y)))
            .filter(move |&(x, y)| mask.get_pixel(x as u32, y as u32).0[0] == want)
            .map(|(x, y)| *img.get_pixel(x as u32, y as u32))
    };
    px(PROTECTED).next()?;
    let (ground, core) = (median_luma(px(0).map(|p| luma(&p))), median_luma(px(PROTECTED).map(|p| luma(&p))));
    let rgb = |v: Vec<Rgba<u8>>| median_color(v.iter().map(|p| [p.0[0], p.0[1], p.0[2]]).collect()).map(f32::from);
    (core > ground + BRUSH_MIN_LIFT).then(|| Tone {
        floor: ground + (core - ground) * BRUSH_GLOW_SHARE,
        top: core + BRUSH_BRIGHTER,
        ground: rgb(px(0).collect()),
        core: rgb(px(PROTECTED).collect()),
    })
}

pub(super) fn is_brush(c: &[Seg]) -> bool {
    c.len() >= MIN_CHAIN && visible_enough(c)
}

fn visible_enough(c: &[Seg]) -> bool {
    c.iter().filter(|p| p.3).count() as f32 >= MIN_VISIBLE * c.len() as f32
}

/// 短的一條頭或尾緊接著筆刷、上緣或下緣對得上：是併進那條筆刷的另一筆（B084DRZ4JQ 圖 6「侍」下方的勾，
/// 往右在 x≈798 跟上面的筆刷併成一條粗帶，併起來那段算給上面那條，勾只剩 11 欄被當成雜點擦掉，筆刷斷成幾截）
pub(super) fn joins(short: &[Seg], brush: &[Seg]) -> bool {
    let meets = |&(x, t, b, _): &Seg, dir: i32| {
        brush.iter().any(|&(bx, bt, bb, _)| {
            let d = (bx - x) * dir;
            (1..=LINK_STEP).contains(&d) && bt <= t + LINK_STEP && bb >= b - LINK_STEP && ((bt - t).abs() <= LINK_STEP || (bb - b).abs() <= LINK_STEP)
        })
    };
    short.first().is_some_and(|p| meets(p, -1)) || short.last().is_some_and(|p| meets(p, 1))
}

/// 併進筆刷的那一筆：段內要擦的筆刷像素照原圖放回
fn restore_branch(c: &[Seg], mask: &GrayImage, img: &RgbaImage, out: &mut RgbaImage, bridged: &mut GrayImage, on: &impl Fn(i32, i32) -> bool) {
    for &(x, t, b, _) in c {
        for y in (t..=b).filter(|&y| on(x, y) && mask.get_pixel(x as u32, y as u32).0[0] == 255) {
            out.put_pixel(x as u32, y as u32, *img.get_pixel(x as u32, y as u32));
            bridged.put_pixel(x as u32, y as u32, image::Luma([255]));
        }
    }
}

/// 範圍內先前接的線撤回：之後塗底色會依欄底色補平
fn withdraw(r: &Rect, mask: &GrayImage, base: &RgbaImage, out: &mut RgbaImage, bridged: &mut GrayImage) {
    for y in r.y0..r.y1 {
        for x in r.x0..r.x1 {
            if mask.get_pixel(x as u32, y as u32).0[0] == 255 && bridged.get_pixel(x as u32, y as u32).0[0] == 255 {
                out.put_pixel(x as u32, y as u32, *base.get_pixel(x as u32, y as u32));
                bridged.put_pixel(x as u32, y as u32, image::Luma([0]));
            }
        }
    }
}

pub(super) fn column_runs(x: i32, y0: i32, y1: i32, on: &impl Fn(i32, i32) -> bool) -> Vec<(i32, i32)> {
    let mut runs: Vec<(i32, i32)> = Vec::new();
    for y in y0..y1 {
        if !on(x, y) {
            continue;
        }
        match runs.last_mut() {
            Some(last) if last.1 + 1 == y => last.1 = y,
            _ => runs.push((y, y)),
        }
    }
    runs
}

/// 接到前面（容許 `LINK_GAP` 欄空隙）最近的那條；鋸齒只在一側，上緣或下緣接得上就算。沒有就開新的一條
pub(super) fn link(chains: &mut Vec<Chain>, p: Seg) {
    let (x, t, b, _) = p;
    let best = chains
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.last().map(|l| (i, *l)))
        .filter(|(_, l)| l.0 < x && x - l.0 <= LINK_GAP + 1)
        .map(|(i, l)| {
            let d = (l.1 - t).abs().min((l.2 - b).abs()).min(((l.1 + l.2) / 2 - (t + b) / 2).abs());
            (i, d, x - l.0)
        })
        .filter(|&(_, d, gap)| d as f32 <= LINK_STEP as f32 + LINK_SLOPE * (gap - 1) as f32)
        .min_by_key(|&(_, d, gap)| (gap, d));
    match best {
        Some((i, _, _)) => chains[i].push(p),
        None => chains.push(vec![p]),
    }
}

fn median(mut v: Vec<i32>) -> i32 {
    v.sort_unstable();
    v[v.len() / 2]
}

/// 每欄上下緣改成前後 `SMOOTH_SPAN` 欄的中位數
pub(super) fn steady(c: &[Seg]) -> Vec<(i32, i32)> {
    (0..c.len())
        .map(|i| {
            let near = &c[i.saturating_sub(SMOOTH_SPAN)..(i + SMOOTH_SPAN + 1).min(c.len())];
            (median(near.iter().map(|p| p.1).collect()), median(near.iter().map(|p| p.2).collect()))
        })
        .collect()
}

/// 判斷原圖像素：(是筆刷色, 乾淨的底色, 底色亮度)
type Probes<'a, A, B> = (&'a A, &'a B, f32);

/// 每欄已畫過的筆刷範圍
#[derive(Default)]
pub(super) struct Taken(std::collections::HashMap<i32, Vec<(i32, i32)>>);

impl Taken {
    /// 這欄 (t, b) 離已畫過的筆刷 `TAKEN_GAP` 列內就不能再畫；可以畫就記下來
    pub(super) fn claim(&mut self, x: i32, (t, b): (i32, i32)) -> bool {
        let col = self.0.entry(x).or_default();
        if col.iter().any(|&(t2, b2)| t <= b2 + TAKEN_GAP && b >= t2 - TAKEN_GAP) {
            return false;
        }
        col.push((t, b));
        true
    }
}

/// 平順上下緣內要擦的像素重畫；回傳畫了的欄與上下緣（之後補欄與欄之間的空隙用）
fn paint<A: Fn(i32, i32) -> bool, B: Fn(i32, i32) -> bool>(
    c: &[Seg],
    img: &RgbaImage,
    mask: &GrayImage,
    out: &mut RgbaImage,
    bridged: &mut GrayImage,
    probes: Probes<A, B>,
    taken: &mut Taken,
) -> Vec<(i32, (i32, i32))> {
    let (on, clear, ground) = probes;
    // 段跟平滑後的上下緣完全不重疊的是鏈跨空隙接到的雜點，不畫也不佔位置（B084DRZ4JQ 圖 6 x=1271：
    // 主筆刷上方 10 列的雜點佔走這一欄，筆刷中間破一個洞、上方多一條線）
    let cols: Vec<(i32, (i32, i32))> = c
        .iter()
        .zip(fitted_edges(c, clear))
        .filter(|&(&(_, t, b, _), (_, (ft, fb)))| t <= fb && b >= ft)
        .map(|(_, e)| e)
        .filter(|&(x, e)| taken.claim(x, e))
        .collect();
    let edges: std::collections::BTreeMap<i32, (i32, i32)> = cols.iter().copied().collect();
    for &(x, e) in &cols {
        let fill = fill_rows(img, x, e, &edges, on).or_else(|| column_tone(img, x, e, on).map(|p| vec![p; (e.1 - e.0 + 1) as usize]));
        if let Some(fill) = fill {
            paint_column(x, e, (img, mask), (out, bridged), (on, &fill, ground));
        }
    }
    cols
}

fn bridge_gaps(cols: &[(i32, (i32, i32))], mask: &GrayImage, out: &mut RgbaImage, bridged: &mut GrayImage, taken: &mut Taken) {
    // 中間整段被字壓住的欄：上下緣、顏色都由兩端同一相對高度內插（逐欄照原圖放，字邊淡色會變成直條紋）
    for pair in cols.windows(2) {
        let ((xa, a), (xb, b)) = (pair[0], pair[1]);
        let sample = |out: &RgbaImage, x: i32, e: (i32, i32), u: f32| out.get_pixel(x as u32, (e.0 as f32 + u * (e.1 - e.0) as f32).round() as u32).0;
        for x in xa + 1..xb {
            let t = (x - xa) as f32 / (xb - xa) as f32;
            let lerp = |p: f32, q: f32| p + (q - p) * t;
            let (top, bot) = (lerp(a.0 as f32, b.0 as f32).round() as i32, lerp(a.1 as f32, b.1 as f32).round() as i32);
            if !taken.claim(x, (top, bot)) {
                continue;
            }
            for y in top..=bot {
                if mask.get_pixel(x as u32, y as u32).0[0] != 255 {
                    continue;
                }
                let u = if bot > top { (y - top) as f32 / (bot - top) as f32 } else { 0.5 };
                let (pa, pb) = (sample(out, xa, a, u), sample(out, xb, b, u));
                let v = [0, 1, 2, 3].map(|k| lerp(pa[k] as f32, pb[k] as f32).round() as u8);
                out.put_pixel(x as u32, y as u32, Rgba(v));
                bridged.put_pixel(x as u32, y as u32, image::Luma([255]));
            }
        }
    }
}

/// 一欄看得到的 (上緣, 下緣)：被蓋住的那一側是 None
type Seen = (Option<i32>, Option<i32>);

/// 每欄的上下緣：這欄原圖筆刷段（`Seg`）的上緣、下緣；段外面那一列要是乾淨的底色（`clear`）才算看得到真正的邊，
/// 貼著白字、字邊、字影的那一側被蓋住，不算。上緣、下緣各自取前後 `SMOOTH_SPAN` 欄「看得到的」中位數；前後都看不到才用 `steady`。
/// - 以前比一般粗細細的欄一律當成只認到一截、改由遠處兩端內插：筆刷尾端本來就變細，位置偏了幾列、底部被截掉（B084DRZ4JQ 圖 5 x≈1250、x≈286）。
/// - 只排除貼著白字的一側時，白字邊緣的淡色像素被當成看得到的邊，白字整段壓住的地方筆刷被捏細（圖 6 x≈710）。
/// - 逐像素跳過看得到底色的地方，字影範圍裡時有時無，上緣就不平（圖 6 中段）。
pub(super) fn fitted_edges(c: &[Seg], clear: &impl Fn(i32, i32) -> bool) -> Vec<(i32, (i32, i32))> {
    let first = steady(c);
    let seen: Vec<Seen> = c.iter().map(|&(x, t, b, _)| (clear(x, t - 1).then_some(t), clear(x, b + 1).then_some(b))).collect();
    let pick = |i: usize, side: fn(&Seen) -> Option<i32>, fallback: i32| {
        // 照欄距離取前後 `SMOOTH_SPAN` 欄，不照鏈裡的順序：鏈跨過空隙時，隔著一大段的雜點也會被算進來
        // （B084DRZ4JQ 圖 5 x≈800：x=719 的雜點把上緣拉低 6 列）
        let x = c[i].0;
        let near: Vec<i32> = c.iter().zip(&seen).filter(|(p, _)| (p.0 - x).abs() <= SMOOTH_SPAN as i32).filter_map(|(_, s)| side(s)).collect();
        if !near.is_empty() {
            return median(near);
        }
        // 前後都被白字蓋住（圖 6 x≈707）：用兩側最近看得到的邊依距離內插；只有一側就用那一側
        let left = (0..i).rev().find_map(|j| side(&seen[j]).map(|v| (c[j].0, v)));
        let right = (i + 1..seen.len()).find_map(|j| side(&seen[j]).map(|v| (c[j].0, v)));
        match (left, right) {
            (Some((xa, a)), Some((xb, b))) => a + ((b - a) as f32 * (c[i].0 - xa) as f32 / (xb - xa) as f32).round() as i32,
            (Some((_, v)), None) | (None, Some((_, v))) => v,
            (None, None) => fallback,
        }
    };
    (0..c.len())
        .map(|i| {
            let (t, b) = (pick(i, |s| s.0, first[i].0), pick(i, |s| s.1, first[i].1));
            (c[i].0, (t, b.max(t)))
        })
        .collect()
}

/// 原圖是筆刷色就放回原圖；其他（被白字壓住、字影、帶子內部的暗點）換成 `fill` 這一列的補色
fn paint_column<A: Fn(i32, i32) -> bool>(
    x: i32,
    (t, b): (i32, i32),
    (img, mask): (&RgbaImage, &GrayImage),
    (out, bridged): (&mut RgbaImage, &mut GrayImage),
    (on, fill, ground): (&A, &[Rgba<u8>], f32),
) {
    for y in t..=b {
        let orig = *img.get_pixel(x as u32, y as u32);
        match mask.get_pixel(x as u32, y as u32).0[0] {
            255 => {}
            // 保護的筆刷像素先前被擦字影時蓋成底色，筆刷中間會破洞（B084DRZ4JQ 圖 6 x≈1270～1276）：照原圖放回
            PROTECTED if on(x, y) => {
                out.put_pixel(x as u32, y as u32, orig);
                bridged.put_pixel(x as u32, y as u32, image::Luma([255]));
                continue;
            }
            _ => continue,
        }
        let tone = fill[(y - t) as usize];
        // 帶子內部（上下各留 `SOFT_EDGE` 列柔邊）原字邊緣變暗的像素，放回會是一個個暗點
        let inner = y >= t + SOFT_EDGE && y <= b - SOFT_EDGE;
        let gap = INNER_DARK.min(DARK_SHARE * (luma(&tone) - ground));
        let dark_spot = inner && luma(&orig) < luma(&tone) - gap;
        // 比補色亮太多的是原字字邊的亮線，放回會是一道亮斜紋（B084DRZ4JQ 圖 6 x≈975～986）；柔邊也算
        let bright_spot = luma(&orig) > luma(&tone) + gap;
        let p = if on(x, y) && !dark_spot && !bright_spot { orig } else { tone };
        out.put_pixel(x as u32, y as u32, p);
        bridged.put_pixel(x as u32, y as u32, image::Luma([255]));
    }
}

/// 被蓋住的像素用的補色，一列一個：左右各取最近 `REF_COLS` 欄露出一半以上的欄，同一相對高度的原圖筆刷色取中位數，再依距離內插。
/// - 一欄塗一個顏色會失去筆刷上下的明暗，欄跟欄取到的顏色不同就是一條條直紋，字兩側取色不同就是一個亮度台階（B084DRZ4JQ 圖 6「」」下方 x≈1202～1235）。
/// - 只照一欄鄰欄補會把鄰欄自己的暗點複製過來（圖 6 x≈1186、1244），所以取多欄的中位數。
fn fill_rows(img: &RgbaImage, x: i32, (t, b): (i32, i32), edges: &std::collections::BTreeMap<i32, (i32, i32)>, on: &impl Fn(i32, i32) -> bool) -> Option<Vec<Rgba<u8>>> {
    let exposed = |&(&nx, &(rt, rb)): &(&i32, &(i32, i32))| 2 * (rt..=rb).filter(|&y| on(nx, y)).count() as i32 > rb - rt;
    let near = |&(&nx, _): &(&i32, &(i32, i32))| (nx - x).abs() <= LINK_GAP;
    let pick = |it: &mut dyn Iterator<Item = (&i32, &(i32, i32))>| -> Vec<(i32, (i32, i32))> {
        let refs: Vec<(i32, (i32, i32))> = it.filter(near).filter(exposed).take(REF_COLS).map(|(&k, &v)| (k, v)).collect();
        let first = refs.first().map_or(x, |r| r.0);
        refs.into_iter().filter(|r| (r.0 - first).abs() <= REF_SPAN).collect()
    };
    // 這欄自己露出一半以上：以這欄和左右近鄰為準
    if edges.get_key_value(&x).is_some_and(|kv| exposed(&kv)) {
        let mut both: Vec<(i32, (i32, i32))> = edges.range(x - REF_SPAN..=x + REF_SPAN).filter(exposed).map(|(&k, &v)| (k, v)).collect();
        both.sort_by_key(|r| (r.0 - x).abs());
        both.truncate(REF_COLS);
        return profile_rows(img, (t, b), &both, on);
    }
    let left = pick(&mut edges.range(..x).rev());
    let right = pick(&mut edges.range(x + 1..));
    let profile = |refs: &[(i32, (i32, i32))]| Some((refs.first()?.0, profile_rows(img, (t, b), refs, on)?));
    match (profile(&left), profile(&right)) {
        (Some((xa, pa)), Some((xb, pb))) if xb > xa => {
            let w = (x - xa) as f32 / (xb - xa) as f32;
            Some(pa.iter().zip(&pb).map(|(p, q)| Rgba([0, 1, 2, 3].map(|k| (p.0[k] as f32 + (q.0[k] as f32 - p.0[k] as f32) * w).round() as u8))).collect())
        }
        (Some((_, p)), _) | (None, Some((_, p))) => Some(p),
        (None, None) => None,
    }
}

/// 參考欄同一相對高度的原圖筆刷色，一列取一個中位數
fn profile_rows(img: &RgbaImage, (t, b): (i32, i32), refs: &[(i32, (i32, i32))], on: &impl Fn(i32, i32) -> bool) -> Option<Vec<Rgba<u8>>> {
    refs.first()?;
    let rows = (t..=b)
        .map(|y| {
            let u = if b > t { (y - t) as f32 / (b - t) as f32 } else { 0.5 };
            let mut px: Vec<Rgba<u8>> = refs
                .iter()
                .map(|&(nx, (rt, rb))| (nx, rt + (u * (rb - rt) as f32).round() as i32))
                .filter(|&(nx, ny)| on(nx, ny))
                .map(|(nx, ny)| *img.get_pixel(nx as u32, ny as u32))
                .collect();
            if px.is_empty() {
                px = refs.iter().flat_map(|&(nx, (rt, rb))| (rt..=rb).filter(move |&ny| on(nx, ny)).map(move |ny| (nx, ny))).map(|(nx, ny)| *img.get_pixel(nx as u32, ny as u32)).collect();
            }
            px.sort_by(|p, q| luma(p).total_cmp(&luma(q)));
            px[px.len() / 2]
        })
        .collect();
    Some(rows)
}

/// 這一欄上下緣內原圖筆刷色的中位數（依亮度排）；這欄筆刷露出不到一半就往左右找最近露出一半以上的欄。
/// 只露出字邊幾個像素的欄取到的顏色偏暗，被白字壓住的那段補成暗一塊（B084DRZ4JQ 圖 6 x≈714）
fn column_tone(img: &RgbaImage, x: i32, (t, b): (i32, i32), on: &impl Fn(i32, i32) -> bool) -> Option<Rgba<u8>> {
    let w = img.width() as i32;
    let tone_at = |nx: i32, need: i32| {
        let mut px: Vec<Rgba<u8>> = (t..=b).filter(|&y| on(nx, y)).map(|y| *img.get_pixel(nx as u32, y as u32)).collect();
        if (px.len() as i32) < need.max(1) {
            return None;
        }
        px.sort_by(|p, q| luma(p).total_cmp(&luma(q)));
        px.get(px.len() / 2).copied()
    };
    let cols = || (0..=LINK_GAP).flat_map(|d| [x - d, x + d]).filter(|&nx| nx >= 0 && nx < w);
    cols().find_map(|nx| tone_at(nx, (b - t + 1) / 2)).or_else(|| cols().find_map(|nx| tone_at(nx, 1)))
}
