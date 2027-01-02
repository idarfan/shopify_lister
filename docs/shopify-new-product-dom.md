# Shopify 後台「新增商品」頁 DOM 偵察（web-fill S0）

## 2026-12-17 改版（裁示 13，程式兩種都認得，新版優先）

| 欄位 | 2026-12-17 新版 | 舊版（12-11，留著備援） |
|---|---|---|
| 標題 | 一般 `input[name="title"]` | `s-internal-text-field[name="title"]` shadow 裡的 input |
| 描述 | TinyMCE 6.8.6：`textarea[name="descriptionHtml"]` 的 id（動態，如 `product-description-rk`）＝ `tinymce.get(id)`，iframe `<id>_ifr` 的 `body#tinymce` | contenteditable `div[id^="product-description-"]` |
| 重量單位 | 隱藏 `input[name="weightUnit"]`（值 `KILOGRAMS`）＋`button#ShippingCardWeightUnit` | `s-internal-select#ShippingCardWeightUnit` shadow select |
| 庫存 | `input[type=number][name^="inventoryLevels["]`（name 帶地點 gid），開關 `s-internal-switch[label="追蹤數量"]` | `s-internal-number-field[name="inventoryLevels[0]"]`，開關「已追蹤庫存」 |
| SEO | 標題 `S-INTERNAL-HEADING`「搜尋引擎產品資訊」，「編輯」按鈕在 `s-internal-button` shadow 裡；三欄 shadow input name `seoTitle`／`seoDescription`／`handle`（label 的 for 都是 `P0-0`，要照 name 找） | H1～H6 標題、一般 button |
| 廠商／類型 | `s-internal-search-field[label=…]` 在 `S-INTERNAL-SINGLE-PICKER` 裡；既有值 `S-INTERNAL-PICKER-OPTION`、新值 `S-INTERNAL-PICKER-ACTION`「新增「x」」；讀回 `single-picker.value` | 搜尋 popover 的 button／li |
| 標籤 | `S-INTERNAL-MULTI-PICKER` 裡；新標籤點 action 可加；**既有標籤 option 程式點選只打勾不加入**（改存好後 `tagsAdd`） | 同上 |
| 狀態 | `S-INTERNAL-QUICK-ACTIVATOR accessibilitylabel="狀態：啟用"`，選項 value `ACTIVE`／`DRAFT`（只有實機測試改草稿用） | — |
| 媒體 | 沒有 file input；點 `button[aria-label="上傳圖片、影片或 3D 模型"]` 開「選取檔案」視窗 `[aria-label="檔案選擇器互動視窗"]`，檔案 input 在 `.Polaris-Modal-Section`；格子 `ul[aria-label="可選取檔案的網格"]`，勾選框 `s-internal-checkbox` 的 id＝檔案 gid；「完成」按鈕在視窗外框頁尾 | `s-internal-drop-zone` shadow 裡的 input |

- 上傳仍走 `StagedUploadsCreate`→`FileCreateMutation`→`FileStatusPoll`；`fileCreate` 回應照上傳完成先後，帶 `displayName`。
- 側邊面板 `_MockDropZoneWrapper` 裡還有一個 file input，不能用。

## 2026-12-11 重偵察摘要（結論 C：編輯器換了）

- 2026-12-11 使用者按「建立」報 30 秒逾時，但分頁已載好。Console 實測：標題 `title: true`；`textarea[name="descriptionHtml"]` 已消失、`window.tinymce` 是 `undefined`、頁面完全沒有 iframe；新編輯器是 `<div id="product-description-rn" contenteditable role="textbox" class="_Content_d6iqt_19">`（只有一個 contenteditable）。
- 因此舊 probe（等 TinyMCE 初始化 + iframe body）永遠等不到 ready。2026-12-11 v0.7.11 已改：probe 改查 `div[id^="product-description-"][contenteditable="true"]`，fill 改用 `insertHTML`／`innerHTML` + `input` 事件，讀回純文字比對。class 是雜湊值，不得寫死；ID 後綴仍動態，只用前綴定位。
- 以下 2026-12-02 的內容保留作歷史，TinyMCE 相關段落已過時，以本段為準。

- 偵察日期：2026-12-02（Shopify 後台介面會改版；S1 起若找不到欄位，先重跑偵察核對本文件）
- 頁面：`https://admin.shopify.com/store/<商店代號>/products/new`（商店代號讀自 `shopify_config.json`）
- 方式：經 9222 CDP `Target.createTarget` 自開背景分頁 → 導到上述網址 → 每秒以 `Runtime.evaluate` 只讀 DOM（含 shadow root、iframe）並記錄各欄位首次出現秒數，等到標題與描述 iframe 都出現（上限 30 秒）→ `Page.captureScreenshot` → `Target.closeTarget` 關閉自開分頁。**全程未填值、未按任何按鈕。**
- 已登入狀態：頁面 `document.title` 為「我的商店 · 產品 · 新增商品 · Shopify」，`location.href` 停留在 `/products/new`。
- 截圖：`docs/images/s0-new-product.png`（1440×1000 視窗，TinyMCE 已初始化後截取）
- 原始輸出（兩次執行，皆保留）：`/home/<使用者>/fairprice-review/evidence/shopify-lister-web-fill-S0-r2/dom-20261202-181239.json`、`dom-20261202-181301.json`，偵察腳本同目錄 `recon.py`。
- **標示原則**：「已實測」= 上述原始輸出中有對應取值；「未實測」= 推論或預定做法，S1／S2 實作時才驗證（S0 規格禁止填值，所以所有「填值方式」都屬未實測）。

## 頁面結構重點

- 介面由 Polaris web components（`s-*` 自訂元素）組成，**許多 `<input>` 在 shadow root 裡**，`document.querySelector` 直接找不到，必須先找到外層 host，再進到 `host.shadowRoot`。
- shadow root 為 open，可用 JS 存取。
- shadow root 內的 `id` 不唯一（多個欄位的 input 都是 `id="P0-0"`），**不得用 id 定位**，要用外層 host 的 `name`／`label` 屬性。
- 不在 shadow DOM 裡的欄位（價格、重量）有 `name` 屬性，React 產生的 `id`（如 `:r1j:`）每次載入都會變，同樣不得使用。

## 核心欄位（本規格要填的五項）

定位方式與元素欄皆為**已實測**；最右欄「預定填值方式」皆為**未實測**。

| 欄位 | 定位方式（已實測） | 元素（已實測） | 預定填值方式（未實測，S1／S2 驗證） |
|---|---|---|---|
| 標題 | `s-internal-text-field[name="title"]` → `.shadowRoot.querySelector('input[name="title"]')` | `<input type="text" name="title" placeholder="短袖 T恤">` | 受控元件：用原生 setter（`HTMLInputElement.prototype` 的 `value` setter）設值，再派送 `input`、`change` 事件（`bubbles: true, composed: true`，要穿出 shadow root） |
| 描述 | 主文件（不在 shadow root）的 `iframe#product-description-ro_ifr`（title `Rich Text Area`，`src` 為空，`contentDocument` 可存取）→ `body#tinymce`（`contenteditable="true"`，class `mce-content-body`，aria-label `Rich Text Area. Press ALT-0 for help.`） | TinyMCE **6.8.6**（`typeof window.tinymce === 'object'`），`tinymce.get('product-description-ro')` 回傳編輯器實例，`setContent`／`getContent` 皆為 function。原始 `<textarea name="descriptionHtml" id="product-description-ro">` 在 TinyMCE 初始化後為 `display: none`、`aria-hidden="true"`、0×0 | 優先用 `tinymce.get('product-description-ro').setContent(html)`，再呼叫 `fire('change')`；之後讀回 `getContent()` 比對，並確認 `descriptionHtml` 表單值有跟著更新（Shopify 是否靠 TinyMCE 事件同步到 React 表單狀態：未實測）。**只填 `markdown_to_shopify_html` 的結果** |
| 售價 | `input[name="price"]`（不在 shadow DOM；label「價格」，placeholder `0.00`） | `<input type="text">` | 同標題：原生 setter + `input`／`change`，再派送 `blur`。值為 `format!("{:.0}", price_twd)` |
| 重量 | `input[name="weight"]`（`id="ShippingCardWeight"`，不在 shadow DOM；預設值 `0.0`） | `<input type="text">` | 同上。重量單位另見下方 |
| 重量單位 | `s-internal-select#ShippingCardWeightUnit[name="weightUnit"]` → `.shadowRoot.querySelector('select')` | `<select>`，目前值 `KILOGRAMS` | 程式內重量為 `weight_kg`，直接填公斤數，不改單位。填值前先讀這個 select：不是 `KILOGRAMS` 就把重量欄回報為失敗（不擅自改單位） |
| 圖片 | `s-internal-drop-zone[label="拖放多媒體檔案即可上傳"]` → `.shadowRoot.querySelector('input#file-input[type="file"]')` | `<input type="file" multiple accept="image/jpeg,image/gif,image/png,image/heic,image/avif,image/webp,…">` | 不點「上傳新檔案」按鈕（會開 Windows 檔案對話框）。用 `Runtime.evaluate` 取得該 input 的 objectId → `DOM.setFileInputFiles({files, objectId})`，`multiple` 一次傳整批 |

## 填值前的就緒判斷

實測各欄位首次出現秒數（從 `Page.navigate` 起算，每秒取樣）：

| 執行 | 標題／售價／重量／檔案 input | 描述 iframe 與 TinyMCE 實例 | 截取時 `editor.initialized` | 截取時 iframe body |
|---|---|---|---|---|
| 181239 | 13.6 秒 | 15.9 秒 | `true` | `body#tinymce` |
| 181301 | 8.2 秒 | 9.8 秒 | **`false`** | **`null`** |

- 描述編輯器比其他欄位晚 1.6～2.3 秒出現；而且 iframe 與編輯器實例出現時，**可能還沒初始化完成**（181301 那次 `initialized: false`、body 為 `null`）。
- 就緒條件（S1 依此實作）：標題 shadow input 存在，**且** `tinymce.get('product-description-ro')?.initialized === true`，**且** iframe 的 `contentDocument.body#tinymce` 存在。只看 iframe 是否存在不夠。
- r1 偵察誤判的原因：r1 在標題出現後約 6～8 秒就截取，當時 TinyMCE 尚未出現，所以沒有 iframe，textarea 也還是可見。
- 載入時間每次不同（8～14 秒），S1 等待上限 30 秒，逾時回報「新增商品頁載入逾時」。

## S1 實測結果（2026-12-02）

證據：`/home/<使用者>/fairprice-review/evidence/shopify-lister-web-fill-S1-r1/`。填值 JS 為 `src/shopify/js/new_product_fill.js`，實驗腳本 `s1_probe.py` 與 Rust 用同一份檔案。

- 標題、售價、重量：原生 setter + `input`／`change`／`blur`／`focusout` 事件**可行**，讀回值正確。售價失焦後 Shopify 自動格式化成 `1,234.00`。
- 描述：`setContent(html)` + `fire('input')`／`fire('change')` + `save()` **可行**。只填描述，「未儲存的商品／捨棄／儲存」列也會出現（`s1-desc-*`）；什麼都不填則不會出現（`s1-none-*`）。由此判斷 Shopify 表單有收到描述的變更。
- 「儲存」按鈕：位在頁面頂部「未儲存的商品」列，填值後才出現（一般 `<button>`，文字「儲存」）。程式只讀它是否可見，**不點擊**。
- 未登入：在沒有 cookie 的隔離 browser context 實測，導向過程曾出現 `https://admin.shopify.com/login?errorHint=no_cookie_session`（Python 實驗，0.6 秒）和 `https://accounts.shopify.com/lookup?...`（Rust 實機測試）。兩者的「origin＋路徑」都不等於新增商品頁網址，都會判為未登入。
- 填好標題後，Shopify 會自己依標題推薦「類別」（截圖中為「零售 於 商業與各產業」），程式沒有填這個欄位。

## S2 實測結果（2026-12-02）

證據：`/home/<使用者>/fairprice-review/evidence/shopify-lister-web-fill-S2-r1/`（實驗腳本 `s2_probe.py`、原始輸出 `s2-unc-20261202-202858.json`）。

- 上傳方式：`Runtime.evaluate`（`returnByValue: false`）取得 `s-internal-drop-zone` shadow root 內 `input[type=file]` 的 objectId → `DOM.setFileInputFiles({files, objectId})`，一次傳整批，**可行**。沒有點任何按鈕。
- 路徑：Chrome 在 Windows 端讀檔。WSL 端的 `\\wsl.localhost\Ubuntu\…`（`wslpath -w` 產生）**可行**；正式版 Windows exe 用 `std::path::absolute` 的 `C:\…` 路徑（Windows 版未實機執行，見送審檔）。
- 順序：媒體區依 `files` 陣列順序排列（第 1 張大圖，其餘依序在右側）。上傳中先顯示 `data:image/png` 預覽，約 5～9 秒後換成 `https://cdn.shopify.com/s/files/…/files/<檔名>_800x800.<副檔名>?v=…`。程式以「CDN 網址張數＝預期張數、無預覽圖、第 i 張網址含 `/files/<第 i 個檔名>`」判定完成。
- **寫入商店**：選好檔案當下 Shopify 即送出 `UploadStagedMedia` → 上傳到 `shopify-staged-uploads.storage.googleapis.com` → `FileCreateMutation`，圖片立刻進商店「內容 → 檔案」庫，**不等按儲存，捨棄也不會刪除**（使用者裁示 7，清理在 S2b）。
- 檔名中的底線保留（`01_ca69158d5e786501_800x800.png`）。

## S2b 實測結果（2026-12-02～03）

證據：`/home/<使用者>/fairprice-review/evidence/shopify-lister-web-fill-S2b-research/`（問 Sidekick、抓 fileCreate 回應、API 查詢與刪除）、`…/shopify-lister-web-fill-S2b-r1/`（e2e）。

- **描述編輯器 ID 是動態的**：S0 實測為 `product-description-ro`，2026-12-02 晚間變成 `product-description-rn`（React 產生的 ID，頁面元件不同時會變）。寫死 ID 會讓就緒判斷永遠等不到編輯器而逾時。改為讀 `textarea[name="descriptionHtml"]` 的 `id`，再 `tinymce.get(id)`、`document.getElementById(id + '_ifr')`。
- **檔案 ID**：上傳時新增商品頁 POST `https://admin.shopify.com/api/operations/…`，`operationName` 為 `FileCreateMutation`，回應 `data.fileCreate.files[].id` 為 `gid://shopify/MediaImage/<數字>`。程式在自開分頁啟用 Network，讀這些 POST 的回應取 ID。
- **檔名**：同名檔案已存在（含剛刪除的）時，Shopify 會在檔名後加 UUID（`s2-test-1_c9340fc5-….png`）；CDN 網址仍以原檔名開頭，`check_media` 的 `/files/<檔名>` 比對不受影響。
- **使用狀態**（Admin GraphQL `2026-10`，`read_files` 即可）：`files(query: "id:<數字> AND used_in:none")` 有回傳＝沒被任何地方使用；`id:<數字>` 查不到＝已刪除。商品儲存後，商品圖片的 MediaImage ID 與上傳時相同（Sidekick 回答，S2b 驗收實測：儲存後兩張為使用中）。
- **刪除**：`fileDelete(fileIds:)` 回傳 `deletedFileIds`，刪除後 `id:` 查詢即查不到。
- **儲存後網址**：`/products/<商品數字 ID>`（實測 `/products/15568899768568`）。新增商品頁的「狀態」預設為「啟用」：儲存測試商品前要先改「草稿」，避免對外公開。
- **捨棄**（r2 實測，舊行為）：在新增商品頁按頂部「捨棄」，Shopify 直接導回商品列表 `/products`。
- **捨棄**（2027-01-01 重測，現行為）：按「捨棄」沒有確認視窗，網址仍是 `/products/new`，標題立刻清空（只剩佔位字「新增產品名稱」）；「未儲存的商品｜捨棄｜儲存」列移出畫面（捨棄鈕還在 DOM，位置 y=-34），商品系列、標籤區短暫出現載入骨架。程式據此判斷捨棄：`src/shopify/js/new_product_discard.js`＋`web_fill/discard_watch.rs`（看標題欄與儲存列位置，不看媒體區）。
- **商品多媒體**（r2，`read_products`）：`product(id:) { media { nodes { id } } }` 的 ID 與檔案庫檔案 ID 相同（現有 2 個商品 12 張圖逐一以 `files(query:"id:…")` 查到同一 ID）；商品不存在時 `product` 為 `null`。

## 未登入判斷

- 本次為已登入狀態，未實際觀察登入頁（規格禁止嘗試登入，也不刻意登出）。
- （未實測）S1 依網址判斷：導向後 `location.hostname` 為 `accounts.shopify.com`，或 `location.pathname` 不是 `/store/<商店代號>/products/new` → 視為未登入，回報「請先在 9222 的 Chrome 登入 Shopify 後台」。S1 驗收時再以無痕或登出狀態實測一次。

## 其他欄位（本規格不填，記錄供之後的階段參考）

| 欄位 | 定位 |
|---|---|
| 類型 | `s-internal-search-field[label="類型"]` → shadow `input[type="search"]`（搜尋或新增，需要選取下拉選項） |
| 廠商 | `s-internal-search-field[label="廠商"]`（同上） |
| 商品系列 | `s-internal-search-field[label="商品系列"]`（同上） |
| 標籤 | `s-internal-search-field[label="標籤"]`（同上） |
| 類別 | `s-internal-search-field[label="類別"]`（同上） |
| 已追蹤庫存 | `s-internal-switch[label="已追蹤庫存"]` → shadow checkbox |
| 庫存數量 | `s-internal-number-field[name="inventoryLevels[0]"]`（label「新莊 可用數量」）→ shadow `input[type="number"]` |
| 實體商品 | `s-internal-switch[label="實體商品"]` |
| 長／寬／高 | `#ShippingCardDimensionLength`／`Width`／`Height`（不在 shadow DOM） |
| 尺寸單位 | `s-internal-select#ShippingCardDimensionUnit` → shadow select，目前 `CENTIMETERS` |
| 狀態、佈景主題範本 | 右側欄 select（未逐一記錄） |

## 不得碰的元素

- 「儲存」按鈕：空白表單時偵察沒看到（截圖裡也沒有），推測要等表單有變更才會出現，S1 填值後再確認位置。**任何階段都不得點擊**（使用者裁示 1）。
- Sidekick 輸入框（`input[name="sidekickMessage"]`）與 AI 產生描述的 textarea（aria-label「請描述您想產生的內容」）：與本功能無關，不碰。

## 給 S2 的備註

- （S2 已處理）`DOM.setFileInputFiles` 的路徑是 Chrome（Windows 端）讀檔：Windows 版改用 `std::path::absolute`（不加 `\\?\` 前綴），WSL 端用 `wslpath -w`。見上方「S2 實測結果」。

## SEO 區塊（SEO-0 探勘，2026-12-13）
- 區塊名稱「搜尋引擎產品資訊」（region/heading），右上角鉛筆「編輯」按鈕展開（aria-expanded），就地展開；其他區塊也有「編輯」，定位須限定 region 內。
- 三欄標籤：SEO 標題＝「頁面標題」（計數 /70）、SEO 描述＝「Meta 描述」（/160）、Handle＝「網址控制代碼」（欄內前綴 products/）。
- 廠商/類型/標籤：popover + searchbox（placeholder「搜尋或新增…」），新值出現「新增「值」」按鈕（SEO-3 用）。
- SEO-3（2026-12-13 實作，未實機驗）：廠商/類型/標籤以 `s-internal-search-field[label=…]` 定位，點觸發開 popover，搜尋框以 placeholder「搜尋或新增廠商/產品類型/標籤」定位，輸入後選既有選項（精確比對）或點「新增「值」」，Escape 關閉後讀回欄位文字驗證。popover 是否為 portal、選完是否自動關閉、標籤 chip 是否在 host shadow 內，待實機驗證。
