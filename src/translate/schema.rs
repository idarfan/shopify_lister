//! Claude 回傳的 JSON 格式檢查（translation-spec P2「輸出不符合 JSON schema」→ error）。
//! 多出的欄位、缺欄位、型別不對、圖片區塊 role 不在清單內，一律視為不合格。

use super::validate::{Finding, Rule};
use crate::retext::typeset::Align;
use crate::retext::Face;
use serde::{Deserialize, Serialize};

/// P4 文字翻譯＋SEO-2：一次呼叫產三段譯文與五個 SEO 欄位
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TextOutput {
    pub features: String,
    pub specs: String,
    pub description: String,
    pub title_zh: String,
    pub seo_title: String,
    pub seo_description: String,
    pub handle_keywords: String,
    pub tags: Vec<String>,
}

/// P5 圖片文字翻譯：一張原圖一次呼叫。P6 使用者裁示：先判斷圖片類型與理由
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ImageOutput {
    pub image_kind: String,
    pub reason: String,
    pub blocks: Vec<ImageBlock>,
}

/// 以圖為主（不取文字）
pub const KIND_PHOTO: &str = "以圖為主";
/// 圖文說明（只取說明文字）
pub const KIND_TEXT: &str = "圖文說明";
pub const IMAGE_KINDS: [&str; 2] = [KIND_PHOTO, KIND_TEXT];

// P18（裁示 55）：數值補回後的區塊存進 image_text_blocks.source_json，重畫時用現行程式重算字框
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ImageBlock {
    pub role: String,
    pub ja: String,
    pub zh: String,
    /// P6b：在圖上的位置（OCR 行號與字的範圍）；空＝OCR 沒抓到，不換字
    #[serde(default)]
    pub lines: Vec<LineSpan>,
    #[serde(default)]
    pub align: Option<Align>,
    #[serde(default)]
    pub face: Option<Face>,
    #[serde(default)]
    pub bold: Option<bool>,
    /// OCR 沒抓到時，Claude 估的大約範圍 [x0, y0, x1, y1]（原圖像素）；空＝沒有
    #[serde(default)]
    pub region: Vec<i32>,
    /// 表格：由上到下的表頭行與名稱欄（數字不列）；空＝不是表格
    #[serde(default)]
    pub cells: Vec<CellText>,
    /// 裁示 58：只有大約範圍時，已裁切該列重跑過 OCR（不論有沒有找到），不再重跑
    #[serde(default, skip_serializing_if = "is_false")]
    pub region_ocr: bool,
}

fn is_false(v: &bool) -> bool {
    !v
}

/// 表格的一格（表頭一行或一列的名稱欄）
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CellText {
    pub ja: String,
    pub zh: String,
}

/// OCR 第 `line` 行的第 `from`～`to` 個字（含）
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LineSpan {
    pub line: u32,
    pub from: usize,
    pub to: usize,
}

/// 圖片區塊允許的 role（規格 P1 image_text_blocks.role）
pub const IMAGE_ROLES: [&str; 5] = ["標題", "特色", "規格", "注意事項", "其他"];

fn schema_error(what: &str, detail: impl std::fmt::Display) -> Finding {
    Finding::new(Rule::Schema, format!("{}格式不符：{}", what, detail))
}

pub fn parse_text_output(json: &str) -> Result<TextOutput, Finding> {
    serde_json::from_str(json).map_err(|e| schema_error("文字翻譯結果", e))
}

/// 以圖為主的圖一律不留區塊（即使 Claude 回了也不要）
pub fn parse_image_output(json: &str) -> Result<ImageOutput, Finding> {
    let output: ImageOutput = serde_json::from_str(json).map_err(|e| schema_error("圖片翻譯結果", e))?;
    if !IMAGE_KINDS.contains(&output.image_kind.as_str()) {
        return Err(schema_error("圖片翻譯結果", format!("image_kind「{}」不在 {:?} 之內", output.image_kind, IMAGE_KINDS)));
    }
    if let Some(bad) = output.blocks.iter().find(|b| !IMAGE_ROLES.contains(&b.role.as_str())) {
        return Err(schema_error("圖片翻譯結果", format!("role「{}」不在 {:?} 之內", bad.role, IMAGE_ROLES)));
    }
    let blocks = if output.image_kind == KIND_PHOTO { Vec::new() } else { output.blocks };
    Ok(ImageOutput { blocks, ..output })
}

/// 存進 `product_images.text_judgement` 的文字，例：「以圖為主：包裝盒照片，文字只是包裝印刷」
pub fn judgement_text(output: &ImageOutput) -> String {
    format!("{}：{}", output.image_kind, output.reason.trim())
}
