//! 日文→繁中翻譯（shopify-lister-translation-spec.md）。
//! P2 共用驗證、P3 Claude CLI 呼叫器、P4 商品文字翻譯、P5 圖片文字翻譯。

mod claude_path;
pub mod cli;
mod cli_classify;
pub mod image_retext;
mod image_runs;
mod image_values;
mod image_missed;
pub mod image_positions;
mod image_split;
pub mod image_text;
mod numbers;
pub mod opener;
pub mod opener_shop;
mod region_ocr;
pub mod vertical_redraw;
pub mod prompt;
pub mod schema;
pub mod seo;
pub mod text;
pub mod validate;
