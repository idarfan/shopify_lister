# CLAUDE.md — shopify_lister（Rust 桌面工具：Amazon 商品 → Shopify 上架）

## Session Start

- 本專案以 `--name shopify-writer` 啟動，審查端為 `inquisitor`（與 FairPrice、kafis-declare、dungeon_rpg 共用；2026-12-02 使用者要求）。
- 技術棧：Rust 單一 crate，eframe（egui UI）、chromiumoxide（CDP 抓 Amazon）、reqwest（Shopify API）、rusqlite（`products.db`）。

## 審查協定

本專案依撰寫端審查協定執行，差異如下：
- 生效條件：本 session 以 `--name shopify-writer` 啟動，且 ListAgents 看得到 inquisitor。
- request／verdict 檔一律放 `/home/<使用者>/fairprice-review/`，檔名前綴 `request-shopify-lister-<規格名或任務簡稱>-<單位>-r<n>.md`（審查官依前綴判斷專案）。
- SQL 執行計畫欄位不適用（SQLite 本機檔），填「不適用（SQLite）」；改到 schema 時附 `.schema` 前後差異。
- 送審前自行跑過 `cargo build`、`cargo test`、`cargo clippy -- -D warnings`，輸出貼進 request。
- 審查官要求的修改，**須經使用者同意才可動手**；修改後重跑驗證，輪次 +1 再送審。
- 審查紀錄備份：`/home/<使用者>/fairprice-review/bin/backup-reviews.sh`。

@/home/<使用者>/fairprice-review/WRITER-PROTOCOL.md

## 工作規則

- 一律繁體中文。
- Amazon 只能解析 DOM，不得呼叫 Amazon 內部 API；CDP 只操作自開分頁。
- 對真實 Shopify 商店建立／修改／刪除商品前，先問使用者。
- Shopify token 等機密從環境變數或設定檔讀取，不寫進程式碼；`products.db`、`image_cache/`、`target/` 不進版控。
