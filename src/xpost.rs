//! 填入 X 發文（團購文）：加權字數、範本產生、禁止事項檢查、設定檔。
//! 規格：shopify-lister-x-post-spec.md、x-post-button-reply.md。
//! 程式絕不點發佈、絕不送 Ctrl/Cmd+Enter（P3 的 CDP 填入也遵守）。

pub mod check;
pub mod config;
pub mod count;
pub mod extras;
pub mod fill;
pub mod gate;
pub mod images;
pub mod prefill;
pub mod selectors;
pub mod template;
pub mod threads;
pub mod threads_link;
pub mod price_order;
pub mod threads_fill;
pub mod threads_selectors;

#[cfg(test)]
mod check_tests;
#[cfg(test)]
mod config_tests;
#[cfg(test)]
mod count_tests;
#[cfg(test)]
mod extras_tests;
#[cfg(test)]
mod fill_tests;
#[cfg(test)]
mod fill_live_tests;
#[cfg(test)]
mod gate_tests;
#[cfg(test)]
mod prefill_tests;
#[cfg(test)]
mod template_tests;
