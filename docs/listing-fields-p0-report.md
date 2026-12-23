# 上架欄位修正 P0 盤點報告（唯讀）

- 規格：`/mnt/c/Users/<使用者>/Downloads/shopify-lister-listing-fields-fix.md`
- 日期：2026-12-23
- 範圍：只讀程式碼、本機 DB、Shopify Admin API（只送查詢，沒有任何寫入）
- 原始 API 輸出：`evidence/listing-fields-P0/`（`api_out.txt`、`api_oldhandle.txt`，以及查詢檔 `q_*.graphql`）

> **先講最重要的發現**：上架的「建立」**不是**呼叫 Shopify API 建立商品，而是用 CDP 打開 Shopify 後台的「新增商品」頁，把值填進網頁，再由**使用者自己按儲存**。商品本身是 Shopify 後台頁面建立的。程式只在旁邊用 Admin API 做幾件事：設定圖片 alt、補既有標籤、清理沒用到的圖、重新上架時改狀態。
> 所以 P1～P4 說的「payload」，在這個專案裡實際是指兩樣東西：`FillPayload`（填進網頁的值），以及 CSV 匯出（備用路徑）。P2「寫入 category GID」也要選一種做法：在網頁的類別欄填值，或存好後用 Admin API 補。見文末「待使用者決定」。

---

## 1. 專案根目錄、版本、測試指令

| 項目 | 值 |
|---|---|
| 專案根目錄 | `/home/<使用者>/shopify_lister`（WSL2；分支 `tauri-ui`） |
| 版本 | `0.15.28`（`Cargo.toml`、`src-tauri/Cargo.toml`） |
| 已安裝版 | `C:\Users\<使用者>\AppData\Local\ShopifyLister\`，**正式資料在這裡的 `products.db`**；repo 裡的 `products.db` 是開發用的，只有 1 筆舊測試資料 |
| 測試指令 | `cargo build`、`cargo test`、`cargo clippy -- -D warnings`（CLAUDE.md 送審要求）；打包用 `installer/build.sh` |
| 工具鏈 | cargo 1.100.0 |

## 2. 上架流程呼叫鏈（按下「建立」到 Shopify）

1. `ui/app.js:850` `createShopify()`：每次都用 `newProductId()`（`app.js:847`，用時間戳當 id）組商品，再 `invoke("create_shopify")`（`app.js:856`）
2. `src-tauri/src/main.rs:301` `create_shopify`：送出 `WorkerCmd::CreateShopify`
3. `src/bridge.rs:169`：交給 `worker_web_fill::create_by_web_fill`
4. `src/worker_web_fill.rs:19` `create_by_web_fill`：先做 CDP 預檢，再呼叫 `fill_new_product_page`
5. `src/shopify/web_fill.rs:415` `fill_new_product_page`：準備圖片快取，開分頁到 `/products/new`
6. `src/shopify/web_fill.rs:450` `fill_page`
   - `web_fill.rs:462` `build_fill_payload`（定義在 `web_fill.rs:259`）→ `field_61_value`（`web_fill.rs:171`）→ `models.rs:531` `build_shopify_61_fields_with_seo`
   - `web_fill.rs:468`：第一輪 `FILL_JS` 填標題、描述、售價、重量、庫存
   - `web_fill.rs:492` → `web_fill/images.rs:199` `upload_images`：先改檔名，再上傳、照順序勾選；alt 由 `images.rs:474` `set_alts` 經 Admin API `fileUpdate` 設定
   - `web_fill.rs:510`：第二輪 `FILL_JS` 填 SEO 三欄、handle、廠商、類型、標籤（廠商在 `js/new_product_fill.js:480`）
   - `web_fill.rs:519`：既有標籤由 `tag_patch::spawn` 等使用者存好後，用 Admin API `tagsAdd` 補上
   - `web_fill.rs:531`：`start_cleanup`，背景用 `fileDelete` 刪掉沒用到的上傳圖
7. **使用者在 Chrome 按「儲存」**：這一步才由 Shopify 後台建立商品
8. 回到主程式：`src-tauri/src/main.rs:461` `created_payload` 先 `upsert_product`，再 `remember_listed_handle`（`src/shopify.rs:157`）把 handle 存進 `listed_products.shopify_handle`

其他會建立或更新商品的入口（P4 要全部接上檢查）：
- 匯出 CSV（備用）：`ui/app.js:858` → `bridge.rs:173` → `shopify.rs:166` `export_shopify_csv_and_open_import`（CSV 內容由 `models.rs` 的 `build_shopify_official_csv_with_seo` 產生）
- 重新上架（CSV 覆寫）：`ui/app.js:897` → `bridge.rs:181` → `shopify.rs:82` `check_relist_target` → `export_csv`
- 重新上架（草稿改回上架中）：`ui/app.js:865` → `main.rs:317/326` → `shopify.rs:121` `relist_lookup`、`shopify.rs:133` `relist_activate`（只改 status）
- 沒有批次上架入口。

## 3. Shopify API 種類與版本

- **GraphQL Admin API `2026-10`**（`src/shopify/web_fill/admin_api.rs:13`，endpoint 在 `admin_api.rs:128`）。沒有使用 REST。
- 驗證方式：client credentials，`SHOPIFY_CLIENT_ID`／`SHOPIFY_CLIENT_SECRET` 從環境變數讀（`admin_api.rs:29`），每次換一次 token（`admin_api.rs:98`）。
- 目前用到的操作：`fileUpdate`、`fileDelete`、`files`、`tagsAdd`、`productDelete`（只在測試清理用）、`product`、`productByIdentifier`、啟用商品、`currentAppInstallation`。**沒有 `productCreate`／`productSet`／`productUpdate` 改內容的呼叫**。

## 4. 各欄位的值從哪裡來

欄位值統一由 `models.rs:531` `build_shopify_61_fields_with_seo` 產生（使用者覆寫值優先，`models.rs:634`）。網頁填寫和 CSV 都讀這一份。

| 欄位 | 來源（檔案:行號） | 網頁填寫有沒有送 | CSV 有沒有送 |
|---|---|---|---|
| vendor | #4：`brand_from_description`（`models.rs:505`），**只認日文標籤 `- **ブランド**：`**；抓不到就留空（`models.rs:568`） | 有值才填（`web_fill.rs:283`、`new_product_fill.js:480`）；空的就**不碰該欄** | 有（`models.rs:719`） |
| category | #5：寫死 `"一般商品"`（`models.rs:569`），這不是有效的分類值 | **不填**（`FillPayload` 沒有這個欄位，`web_fill.rs:114`） | 有，會送出「一般商品」（`models.rs:720`） |
| product type | #6：預設空白（`models.rs:571`） | 有值才填（`web_fill.rs:284`、`new_product_fill.js:485`） | 有 |
| handle | #1：`generate_handle_with`（`models.rs:270`），優先順序是**英文關鍵字＋ASIN** → `jp-ASIN` → 關鍵字 → 品牌＋型號 → 標題 → 雜湊。ASIN 來自 `asin_from_url(amazon_url)`（`models.rs:23`、`models.rs:544`）；接 ASIN 的地方在 `models.rs:251` `keywords_with_asin`。已上架商品改用存下的 handle（`listed_handle_store.rs:63`，`shopify.rs:32`、`main.rs:225`） | 有（`web_fill.rs:282`、`new_product_fill.js:267`） | 有 |
| barcode | #29：預設空白（`models.rs:594`） | **不填** | 有（空白） |
| SKU | #28：預設空白（`models.rs:593`） | **不填** | 有（空白） |
| tags | #7：翻譯產出 `product_seo.tags_json`（`models.rs:553`、`models.rs:572`） | 有（`web_fill.rs:285`；既有標籤由 `tag_patch.rs` 補） | 有 |
| 圖片檔名 | `images.rs:161` `stage_renamed`：`<handle>-NN.<副檔名>`，handle 含 ASIN 時檔名也會含 ASIN；本機原檔不改名 | 有 | CSV 只送 Amazon 圖片網址，由 Shopify 自己下載 |
| 圖片 alt | `models.rs:470` `image_alt_text`（標題＋圖片「標題」譯文）；第 1 張可被 #41 覆寫（`web_fill.rs:478`） | 有（Admin API `fileUpdate`，`images.rs:474`） | 有 |
| metafields | #59 `source_url` 等於 **Amazon 網址**（`models.rs:624`）；#60 material_spec 空白；#61 shipping_note 預設「日本海運集運直送」 | **不填** | **有，會把 Amazon 網址寫進 `custom.source_url`**（`models.rs:861`） |
| 描述（附帶） | `models.rs:422` `description_html_with_summary`（描述加開場白、摘要） | 有 | 有 |

## 5. 「<現在的店名>」與「我的商店」從哪來

**程式和設定檔都沒有寫這兩個值**，是 Shopify 自動帶入的（而且有一筆是使用者手動填的）。

- 搜尋：`git grep -n -e '我的商店' -e 'My Store' -- ':!*.md'` → 0 筆。設定檔 `shopify_config.json` 只有 `store_handle`。
- 自動帶入的根據：`SPEC-web-fill.md:30` 有實測紀錄：「實測只設搜尋欄文字存不進去，**API 讀回仍是『我的商店』**」。廠商欄留空時，Shopify 存檔會自動填上商店名稱。「我的商店」是舊店名，「<現在的店名>」是現在的店名。
- 為什麼有品牌卻沒填進去：本機 DB 存的描述是**翻譯後**的，標籤已經變成 `- **品牌**：`，但 `brand_from_description`（`models.rs:505`）只認 `- **ブランド**：`。結果 #4 是空的，網頁填寫跳過廠商欄，Shopify 就帶入店名。露營燈、防熊噴霧就是這個情況。
- 偵測器和化妝刷是使用者自己覆寫 #4 的：已安裝版 DB 的 `field_overrides_json` 分別是 `{"4":"Bastion"}` 和 `{"4":"我的商店"}`。

## 6. 判斷重複、更新商品、比對圖片、反查來源用到哪些值

| 用到的值 | 用在哪裡 | 檔案:行號 | P3／P3.5 要注意的事 |
|---|---|---|---|
| **handle** | 重新上架時用 handle 找商店裡的商品 | `shopify.rs:53` `relist_handle`、`shopify.rs:82/121/133`、`admin_api.rs:240` `productByIdentifier(handle)` | **要改成用 ID**。實測舊 handle 已查不到（見下方） |
| **handle** | 補標籤前，確認存的是這次填的商品（handle＋建立時間） | `tag_patch.rs:64` `judge_identity`、`admin_api.rs:233` | 只在單次填寫內使用，比對的是這次填的值，不受 ASIN 移除影響 |
| **handle** | Threads／X 貼文附的商品連結 | `src-tauri/src/post_cmds.rs:419` `threads_product_link` → `listed_handle_store.rs:27` | 本機存的是舊 handle（含 ASIN），連結會走舊網址。Shopify 有自動轉址，還能開，但會露出 ASIN。P3.5 同步後就會修正 |
| **handle** | 本機用 Amazon 網址找 handle | `listed_handle_store.rs:27` `handle_for_product_key`（比對的是 `normalize_amazon_url`，也就是 Amazon 網址） | 反查來源靠 Amazon 網址，**不是**解析 handle 裡的編號 |
| handle 內的編號 | **沒有任何地方解析 handle 裡的編號**。編號只在產生 handle 時接上去 | `models.rs:251`、`models.rs:282` | 移除編號不會破壞比對 |
| **圖片檔名** | 上傳後比對媒體區的順序和檔名 | `images.rs:87` `check_media`（比對 `src` 是否含 `/files/<stem>`）、`images.rs:354` | 只在單次上傳內使用，比對的是這次改好的新檔名；拿掉 ASIN 不影響 |
| **圖片檔名** | 依檔名排列 `fileCreate` 回傳的檔案 ID | `file_ids.rs:47` `order_by_names`、`images.rs:295` | 同上，只在單次上傳內使用 |
| **圖片 URL** | 同 `check_media`（媒體區的 CDN 網址） | `images.rs:102` | 同上 |
| Shopify 商品 ID | 重新上架確認前後是同一件（`same_draft_still`）、清理時讀商品媒體 | `shopify.rs:110`、`cleanup.rs:298` | ID 只在當下比對，**本機沒有存商品 ID**（`listed_products` 沒有這個欄位，schema 見第 7 項） |
| 圖片（檔案）ID | 設定 alt、清理沒用到的上傳圖、判斷檔案是否使用中 | `images.rs:474`、`cleanup.rs:291`、`cleanup.rs:306`、`admin_api.rs:157/194` | 已經用 ID |

**結論**
- 線上**既有**商品的圖片，程式**不靠**檔名或 URL 比對（比對只發生在單次上傳的過程中；之後的清理和使用判斷都用檔案 ID）→ **可安全改名**，由使用者決定要不要在後台改。
- handle 有被用來指定對象（重新上架），**P3 前要先改用商品 ID**。

**實測：舊 handle 查不到**（`evidence/listing-fields-P0/api_oldhandle.txt`）

```
productByIdentifier(handle: "mitsubishi-led-lantern-flashlight-ipx4-b07wpddkgt") → null
productByIdentifier(handle: "mitsubishi-led-lantern-flashlight-ipx4") → gid://shopify/Product/15667598721272
```

本機存的 4 個 handle 都是舊的（含 ASIN），所以這 4 件現在按「重新上架」或「重新上架（CSV）」都會被擋，顯示「商店裡找不到網址代碼」。擋下是安全的，不會建出重複商品，但功能目前不能用，要等 P3.5 同步。

**「重送已上架商品」的實際行為**
- **再按一次「建立」**：每次都用新的 id（`app.js:852`），開新的「新增商品」頁。沒有任何防重複的檢查。使用者按儲存後，Shopify **會建立第二件新商品**，圖片也會**再上傳一份**（新檔案，和舊的不共用）。本機也會多一筆 `listed_products`。handle 和線上舊商品一樣時，Shopify 怎麼處理【未驗證，沒有實際送出】；據了解 Shopify 會自動加後綴，例如 `-1`。
  - 目前填的 handle 是重新產生的（含 ASIN），和線上新 handle 不同，所以不會撞名，會直接變成重複商品。
- **重新上架（狀態）**：只把同一件草稿改回上架中，不新增商品，不動圖片。
- **重新上架（CSV）**：讓使用者匯入 CSV、勾選「覆寫相同 handle」來更新。更新時圖片會照 CSV 的 Amazon 網址重新下載【未驗證：保留還是替換，要看 Shopify 匯入的行為】。目前因為 handle 查不到，在匯出前就被擋。
- 沒有任何「用 API 更新既有商品內容」的路徑。

## 7. 「品牌」「製造商」存在哪裡，有值的比例

- **沒有獨立欄位**。抓取時由 `src/amazon/parse.rs:54`（`ブランド`／`ブランド名`）和 `parse.rs:59`（`メーカー`／`メーカー名`）讀出，寫成描述 Markdown 裡的一行：`- **ブランド**：…`、`- **メーカー**：…`。
- 存放位置：`scrape_cache.description_text`（日文原文），以及 `listed_products.description_text`（存檔時的描述，**翻譯後標籤會變成 `- **品牌**：`／`- **製造商**：`**）。
- 已安裝版 DB 的實際比例（讀副本，唯讀）：
  - `listed_products`：品牌 **7/7**，製造商 **7/7**。其中 6 筆是翻譯後的中文標籤，2 筆是日文標籤（クリンスイ 兩筆）。
  - `scrape_cache`：品牌 **6/6**，製造商 **6/6**。
- 品牌和製造商不同的只有化妝刷：品牌 `Ginyanma`、製造商 `晃祐堂`，和規格舉的例子相符。
- 型號（`型番`／`型號`）也在描述裡。偵測器的 `型號：Bastion` 就是規格說的「型號被當成廠商」。

## 8. token 權限能否讀 taxonomy、寫入商品類別

實測（`evidence/listing-fields-P0/api_out.txt`）：

- 權限：`read_files`、`write_files`、`read_products`、`write_products`
- 讀 taxonomy：**可以**。`taxonomy { categories(search: "pepper spray") }` 有回傳，例如 `gid://shopify/TaxonomyCategory/ma-2-2-4`，路徑 `Mature > Weapons & Weapon Accessories > Weapons > Mace & Pepper Spray`，`isLeaf: true`。
  - 注意：API 回的是**英文**路徑。規格 P2 第 6 點說「類別名稱由 Shopify 翻譯」，那是後台畫面顯示的名稱。要顯示中文，可能要另外查翻譯【未驗證】。
- 寫入類別：有 `write_products`，權限上可以用 `productUpdate`／`productSet` 帶 `category` GID【未驗證：沒有實際寫入】。
- 補充：讀回的 5 個商品都已經有類別 GID（使用者手動設定），P2 實作時可以拿來當測試對照。

## 9. 第二節 5 個商品，哪些有 Lister 的上架紀錄

本機紀錄用已安裝版 DB 的 `listed_products` 比對；線上值用 Admin API 讀回（唯讀）。

| 商品 | Shopify ID | 本機紀錄（listed_products.id） | 本機存的 handle | 線上 handle（現在） | 線上圖片檔名 |
|---|---|---|---|---|---|
| 三菱露營燈 | 15667598721272 | **有**（1797851206） | `…-ipx4-b07wpddkgt`（舊） | `mitsubishi-led-lantern-flashlight-ipx4` | 含編號，例如 `…-b07wpddkgt-01_….jpg` |
| 防熊噴霧 | 15649178517752 | **有**（1797518518） | `…-outdoor-b0hfjbnhfl`（舊） | `vireon-bear-spray-300ml-outdoor` | 含編號，例如 `…-b0hfjbnhfl-01.jpg` |
| 化妝刷 | 15614887395576 | **有**（1796985083） | `…-koyudo-b0dglnl2h1`（舊） | `kumano-makeup-brush-set-koyudo` | 不含編號（`01_….jpg`，改名功能上線前的格式） |
| 一氧化碳偵測器 | 15599518908664 | **有**（1796741797） | `…-camping-b0g2hhnf2d`（舊） | `sensereo-bastion-carbon-monoxide-detector-camping` | 不含編號（`01_….jpg`） |
| 鈦杯 | 15549003497720 | **沒有**（本機 7 筆裡沒有鈦杯） | － | `titanium-mug-tsubame-sanjo-pykes-peak` | `Gemini_Generated_Image_….png` |

- 鈦杯在本機沒有紀錄，圖片也是 Gemini 生成的，**判斷是手動建立**，P3.5 照規則略過。
- 鈦杯線上的 SKU 是 `P0231LD301`，barcode 是 null。規格寫的「條碼輸出成 `mpn`」，可能其實是 SKU 或 Google 的 MPN 欄位【未驗證，要看前台 ld+json】；那個 SKU 不是 Lister 填的（Lister 從不填 SKU）。
- 本機 `x_posts` 表也用 ASIN 當 `product_id`，`images_json` 裡也有 ASIN。這些只在本機，不會送到 Shopify。
- 其他會露出編號的地方：本機 `listed_products.shopify_handle` 4 筆。`product_seo`、`translations`、`product_opener`、描述、標題、標籤都**沒有**找到 `B0` 開頭 10 碼的字串（全表掃描；Amazon 網址欄位不算）。

---

## 驗證

- 9 項都有答案；找不到的項目附了搜尋指令（第 5 項）。
- `git status --porcelain`：只多了 `docs/listing-fields-p0-report.md`，加上 `evidence/` 底下的新資料夾（`evidence/` 原本就沒進版控）。沒有改任何程式。

## 待使用者決定（進 P1 前）

1. **類別怎麼寫進商品**：上架是填網頁、使用者自己存，所以有兩種做法：
   - (a) 在網頁的「類別」欄搜尋並選取：做法和廠商一樣，但要先探勘 DOM。
   - (b) 存好後用 Admin API `productUpdate` 補 `category` GID：做法和補標籤一樣，用建立時間＋handle 確認是同一件。
   建議 (b)：用 GID 寫入，選錯的風險最低；網頁欄位也可以同時預填。
2. **P4「送出前檢查」放在哪裡**：程式不會替使用者按儲存，能擋的是「開始填寫」之前（`create_by_web_fill`），以及 CSV 匯出之前。使用者在網頁上自己改的值擋不住。這樣可以嗎？
3. **CSV 路徑的處理**：CSV 會送「一般商品」類別和 `custom.source_url`（Amazon 網址）。P3 是要停止輸出 source_url，還是整個 CSV 路徑都套用同樣的規則？
4. **類別名稱的語言**：API 回的是英文路徑。審閱畫面用英文可以嗎？還是要另外查中文翻譯？
5. **再按一次「建立」會建出重複商品**，而且目前沒有任何防護。這是 P3 最後一條驗證「同一件商品重複送出，不會建立第二個商品」要處理的。要做成「已有紀錄就擋下，改走更新」，還是只提醒？
