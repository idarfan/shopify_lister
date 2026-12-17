//! 翻譯審閱（translation-spec P6）：載入、修改（隨時存回 DB，D4）、送出（approved）。畫面在 `ui/review.rs`。
//! 使用者裁示：譯錯由使用者手動修改；修改後重跑 P2 驗證，有 error 存 failed、沒有存 draft（approved 也回到 draft）。

use crate::db::image_text_store::{self as images_db, StoredBlock, StoredImage};
use crate::db::translation_store::{approve_all, load_sections, save_edit, SectionRow};
use crate::translate::cli::CliConfig;
use crate::translate::image_positions::Positions;
use crate::translate::image_retext::redraw;
use crate::translate::image_text::refresh_image_text;
use crate::translate::validate::{validate_text, Report};
use anyhow::Result;
use rusqlite::Connection;

pub const IMAGE_SECTION: &str = "image_text";

/// 段落顯示名稱，也是送出時商品說明的標題
pub fn section_title(section: &str) -> &'static str {
    match section {
        "features" => "商品特色",
        "specs" => "商品規格",
        "description" => "商品說明",
        _ => "圖片說明",
    }
}

#[derive(Debug, Clone)]
pub struct ImageReview {
    pub image: StoredImage,
    pub blocks: Vec<StoredBlock>,
}

#[derive(Debug, Clone)]
pub struct ReviewData {
    pub product_key: String,
    /// 文字三段（features／specs／description，有翻譯的才有）
    pub sections: Vec<SectionRow>,
    pub image_section: Option<SectionRow>,
    pub images: Vec<ImageReview>,
}

impl ReviewData {
    pub fn all_rows(&self) -> impl Iterator<Item = &SectionRow> {
        self.sections.iter().chain(self.image_section.iter())
    }

    pub fn stored_images(&self) -> Vec<StoredImage> {
        self.images.iter().map(|i| i.image.clone()).collect()
    }
}

/// 讀一件商品的審閱資料；圖片只列編輯器目前的清單
pub fn load(conn: &Connection, product_key: &str, image_urls: &[String]) -> Result<ReviewData> {
    let (image_rows, sections): (Vec<SectionRow>, Vec<SectionRow>) =
        load_sections(conn, product_key)?.into_iter().partition(|s| s.section == IMAGE_SECTION);
    let stored = images_db::list_images(conn, product_key, image_urls)?;
    let blocks = images_db::load_blocks(conn, &stored)?;
    let images = stored
        .into_iter()
        .map(|image| {
            let mine = blocks.iter().filter(|b| b.image_idx == image.idx).cloned().collect();
            ImageReview { image, blocks: mine }
        })
        .collect();
    Ok(ReviewData { product_key: product_key.to_owned(), sections, image_section: image_rows.into_iter().next(), images })
}

/// 譯文的 P2 驗證結果（審閱畫面標紅用）
pub fn check(row: &SectionRow, text: &str) -> Report {
    validate_text(&row.source_text, text)
}

fn error_text(report: &Report) -> Option<String> {
    report.has_errors().then(|| report.errors.iter().map(|f| f.message.as_str()).collect::<Vec<_>>().join("；"))
}

/// 修改一個文字段落並存檔；跟機器譯文相同時視為還原（edited＝NULL）
pub fn edit_text(conn: &Connection, product_key: &str, row: &SectionRow, text: &str) -> Result<Report> {
    let report = check(row, text);
    let edited = (text != row.raw_translation).then_some(text);
    let status = if report.has_errors() { "failed" } else { "draft" };
    save_edit(conn, product_key, &row.section, edited, status, error_text(&report).as_deref())?;
    Ok(report)
}

fn model() -> String {
    CliConfig::wsl_default().model
}

/// 修改圖片區塊譯文（跟機器譯文相同時還原），並重建 image_text
pub fn edit_block(conn: &Connection, data: &ReviewData, block: &StoredBlock, zh: &str) -> Result<()> {
    let edited = (zh != block.zh_raw).then_some(zh);
    images_db::set_block_zh(conn, block.id, edited)?;
    refresh_image_text(conn, &data.product_key, &data.stored_images(), &model(), &[])?;
    Ok(())
}

/// 勾選或取消「併入說明」，並重建 image_text
pub fn set_include(conn: &Connection, data: &ReviewData, block_id: i64, include: bool) -> Result<()> {
    images_db::set_block_include(conn, block_id, include)?;
    refresh_image_text(conn, &data.product_key, &data.stored_images(), &model(), &[])?;
    Ok(())
}

/// 設定或取消上傳的翻譯圖，並重建 image_text（換過圖的區塊不併入）
pub fn set_replacement(conn: &Connection, data: &ReviewData, image_id: i64, path: Option<&str>) -> Result<()> {
    images_db::set_replacement(conn, image_id, path)?;
    let images = images_db::list_images(conn, &data.product_key, &data.images.iter().map(|i| i.image.url.clone()).collect::<Vec<_>>())?;
    refresh_image_text(conn, &data.product_key, &images, &model(), &[])?;
    Ok(())
}

/// 區塊「確認」接受目前的譯文或取消確認，並重建 image_text（確認過的 error 不算）
pub fn set_block_accepted(conn: &Connection, data: &ReviewData, block_id: i64, accept: bool) -> Result<()> {
    let block = data.images.iter().flat_map(|i| i.blocks.iter()).find(|b| b.id == block_id).ok_or_else(|| anyhow::anyhow!("區塊不存在"))?;
    images_db::set_block_accepted(conn, block_id, accept.then_some(block.zh.as_str()))?;
    refresh_image_text(conn, &data.product_key, &data.stored_images(), &model(), &[])?;
    Ok(())
}

/// 區塊「取消（用原圖）」或恢復：整張重新去字（那段的原字要留著或擦掉），並重建 image_text；回傳圖序號
/// 回傳（圖序號, 要提醒使用者的事：裁示 60 照片大字 AI 修補失敗）
pub fn set_block_keep_original(conn: &Connection, data: &ReviewData, block_id: i64, keep: bool) -> Result<(i64, Vec<String>)> {
    let image = data
        .images
        .iter()
        .find(|i| i.blocks.iter().any(|b| b.id == block_id))
        .ok_or_else(|| anyhow::anyhow!("區塊不存在"))?;
    images_db::set_block_keep_original(conn, block_id, keep)?;
    let mut warnings = Vec::new();
    if image.image.retext_path.is_some() || image.blocks.iter().any(|b| b.retext.is_some()) {
        let old: Vec<String> = [image.image.retext_path.clone(), image.image.retext_bg_path.clone()].into_iter().flatten().collect();
        warnings = crate::translate::image_retext::build_image(conn, &image.image, &old)?.warnings;
    }
    let images = images_db::list_images(conn, &data.product_key, &data.images.iter().map(|i| i.image.url.clone()).collect::<Vec<_>>())?;
    refresh_image_text(conn, &data.product_key, &images, &model(), &[])?;
    Ok((image.image.idx, warnings))
}

/// 「🖼 重畫這張圖」：從原圖整套重做（有位置來源就先重算字框，裁示 55），並重建 image_text；回傳圖序號與字框是否重算
/// 回傳（圖序號, 字框是否重算, 要提醒使用者的事：裁示 60 照片大字 AI 修補失敗）
pub fn rerender(conn: &Connection, data: &ReviewData, image_id: i64) -> Result<(i64, Positions, Vec<String>)> {
    let image = data.images.iter().find(|i| i.image.id == image_id).ok_or_else(|| anyhow::anyhow!("圖片不存在"))?;
    let (rebuilt, positions) = redraw(conn, &image.image)?;
    let images = images_db::list_images(conn, &data.product_key, &data.images.iter().map(|i| i.image.url.clone()).collect::<Vec<_>>())?;
    refresh_image_text(conn, &data.product_key, &images, &model(), &[])?;
    Ok((image.image.idx, positions, rebuilt.warnings))
}

/// 這張圖上架用的是換字圖（不是使用者上傳的，也沒有整張改用原圖）
pub fn uses_retext(image: &ImageReview) -> bool {
    !image.image.use_original && image.image.replacement_path.is_none() && image.image.retext_path.is_some()
}

/// 整張改用原圖或改回（裁示 43），並重建 image_text（改用原圖時譯文照原圖規則併入說明）；回傳圖序號
pub fn set_use_original(conn: &Connection, data: &ReviewData, image_id: i64, on: bool) -> Result<i64> {
    let image = data.images.iter().find(|i| i.image.id == image_id).ok_or_else(|| anyhow::anyhow!("圖片不存在"))?;
    images_db::set_use_original(conn, image_id, on)?;
    let images = images_db::list_images(conn, &data.product_key, &data.images.iter().map(|i| i.image.url.clone()).collect::<Vec<_>>())?;
    refresh_image_text(conn, &data.product_key, &images, &model(), &[])?;
    Ok(image.image.idx)
}

/// 問題所在位置（審閱畫面「跳到」用）
#[derive(Debug, Clone, PartialEq)]
pub enum IssueAt {
    /// 文字段落（`ReviewData::sections` 的索引）
    Text(usize),
    /// 圖片（product_images.id）
    Image(i64),
}

/// 不能送出的一條原因：在哪、什麼內容、哪裡不符、怎麼修（P6 實測後使用者裁示）
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub at: IssueAt,
    /// 圖片問題所在的區塊（image_text_blocks.id；「跳到」用）
    pub block: Option<i64>,
    pub place: String,
    pub detail: String,
    pub fix: &'static str,
}

const FIX_TEXT: &str = "直接修改右邊的譯文，改正後自動解除。";
const FIX_BLOCK: &str = "修改這個區塊的譯文補上；或按「✔ 確認」接受；或取消勾選「併入說明」；或上傳翻譯好的圖片。";

fn clip(s: &str, n: usize) -> String {
    let one_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = one_line.chars().take(n).collect();
    if one_line.chars().count() > n {
        out.push('…');
    }
    out
}

/// 列出所有擋住送出的問題，依畫面順序（文字三段在前，圖片依序號）
pub fn issues(data: &ReviewData) -> Vec<Issue> {
    let mut out = Vec::new();
    for (i, row) in data.sections.iter().enumerate() {
        let place = format!("文字「{}」", section_title(&row.section));
        if row.status == "pending" {
            out.push(Issue { at: IssueAt::Text(i), block: None, place: place.clone(), detail: "尚未翻譯（翻譯時離線）".into(), fix: "連線後在「新增 / 編輯上架」按「🌐 翻譯文字」。" });
        }
        let report = check(row, row.effective());
        for f in report.errors {
            out.push(Issue { at: IssueAt::Text(i), block: None, place: place.clone(), detail: f.message, fix: FIX_TEXT });
        }
        if row.status == "failed" && row.effective().trim().is_empty() {
            let detail = row.error.clone().unwrap_or_else(|| "翻譯失敗，沒有譯文".into());
            out.push(Issue { at: IssueAt::Text(i), block: None, place, detail, fix: "自己在右邊輸入譯文，或連線後按「🌐 翻譯文字」。" });
        }
    }
    out.extend(data.images.iter().flat_map(image_issues));
    out
}

/// 一張圖擋住送出的問題：併入說明或畫在圖上的譯文有 error；圖上的字還沒重畫；譯文太長沒畫上去
pub fn image_issues(image: &ImageReview) -> Vec<Issue> {
    let retexted = uses_retext(image);
    let issue = |b: &StoredBlock, detail: String, fix: &'static str| Issue {
        at: IssueAt::Image(image.image.id),
        block: Some(b.id),
        place: format!("圖 {}［{}］", image.image.idx, b.role),
        detail,
        fix,
    };
    let mut out = Vec::new();
    for b in image.blocks.iter().filter(|b| !b.keep_original) {
        let on_image = retexted && b.retext.is_some();
        if (b.included || on_image) && !b.accepted {
            let fix = if on_image { FIX_RETEXT } else { FIX_BLOCK };
            for f in validate_text(&b.ja, &b.zh).errors {
                out.push(issue(b, format!("原文「{}」→ 譯文「{}」：{}", clip(&b.ja, 40), clip(&b.zh, 40), f.message), fix));
            }
        }
        if !on_image {
            continue;
        }
        if b.retext_stale() {
            out.push(issue(b, format!("譯文改成「{}」，但圖上還是舊的字", clip(&b.zh, 40)), FIX_STALE));
        } else if b.retext.as_ref().is_some_and(|s| s.overflow) {
            out.push(issue(b, format!("譯文「{}」太長，縮到六成仍放不進原位置，圖上沒有畫", clip(&b.zh, 40)), FIX_OVERFLOW));
        }
    }
    out
}

const FIX_RETEXT: &str = "修改這個區塊的譯文，再按「🖼 重畫這張圖」；或按「✔ 確認」接受這段譯文；或對這段按「✖ 取消（用原圖）」；或上傳翻譯好的圖片。";
const FIX_STALE: &str = "按這張圖的「🖼 重畫這張圖」。";
const FIX_OVERFLOW: &str = "縮短譯文後按「🖼 重畫這張圖」；或對這段按「✖ 取消（用原圖）」；或上傳翻譯好的圖片。";

/// P6b 使用者裁示：OCR 沒抓到、沒換到圖上的文字，列出提醒由使用者手動處理（不擋送出）
pub fn reminders(data: &ReviewData) -> Vec<Issue> {
    data.images
        .iter()
        .filter(|image| uses_retext(image))
        .flat_map(|image| {
            image.blocks.iter().filter(|b| b.retext.is_none() && !b.keep_original).map(move |b| Issue {
                at: IssueAt::Image(image.image.id),
                block: Some(b.id),
                place: format!("圖 {}［{}］", image.image.idx, b.role),
                detail: format!("「{}」沒找到位置，圖上仍是日文", clip(&b.ja, 40)),
                fix: "不處理也能送出；不想再看到就對這段按「✖ 取消（用原圖）」；要換字就自己修圖後按「📤 上傳翻譯圖…」。",
            })
        })
        .collect()
}

/// 能不能送出：沒有段落、尚未翻譯（pending）、有 error（failed）都不能送出；Err 是原因
pub fn can_submit(rows: &[&SectionRow]) -> Result<(), String> {
    if rows.is_empty() {
        return Err("還沒有譯文".to_owned());
    }
    let names = |status: &str| -> Vec<&str> {
        rows.iter().filter(|r| r.status == status).map(|r| section_title(&r.section)).collect()
    };
    let failed = names("failed");
    if !failed.is_empty() {
        return Err(format!("有 error 未修正：{}", failed.join("、")));
    }
    let pending = names("pending");
    if !pending.is_empty() {
        return Err(format!("尚未翻譯：{}（連線後按「重翻」）", pending.join("、")));
    }
    Ok(())
}

/// 核准的譯文組成商品說明 Markdown（文字三段在前，圖片說明在後）；每段經 `desc_format::structure` 排版
pub fn compose_description(rows: &[&SectionRow]) -> String {
    rows.iter()
        .filter(|r| !r.effective().trim().is_empty())
        .map(|r| format!("## {}\n{}", section_title(&r.section), crate::desc_format::structure(r.effective())))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// 送出：檢查後全部改為 approved，回傳要帶入編輯器的商品說明
pub fn submit(conn: &Connection, product_key: &str) -> Result<String, String> {
    let rows = load_sections(conn, product_key).map_err(|e| format!("{:#}", e))?;
    let refs: Vec<&SectionRow> = rows.iter().collect();
    can_submit(&refs)?;
    approve_all(conn, product_key).map_err(|e| format!("{:#}", e))?;
    Ok(compose_description(&refs))
}

/// 載入時自動帶入（使用者 2026-12-17 裁示）：每段都已送出（approved）才回傳說明，內容與按「送出」相同；
/// 有一段沒送出或送出後又改過就回 None，維持要到翻譯審閱按送出
pub fn approved_description(conn: &Connection, product_key: &str) -> Result<Option<String>, String> {
    let rows = load_sections(conn, product_key).map_err(|e| format!("{:#}", e))?;
    if rows.is_empty() || rows.iter().any(|r| r.status != "approved") {
        return Ok(None);
    }
    let refs: Vec<&SectionRow> = rows.iter().collect();
    Ok(Some(compose_description(&refs)))
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod tests;
