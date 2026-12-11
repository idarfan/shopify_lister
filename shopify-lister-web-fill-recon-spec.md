# 規格：Shopify 新增商品頁上架逾時 — 重跑 DOM 偵察並修復 web-fill 檢查

> 來源：使用者回報（2026-12-11，side chat）與程式碼盤點。
> 本規格只做 web-fill 逾時修復，不做翻譯模型分流、不做 Linux 移植、不做 API 化。
> 與 `shopify-lister-model-split-spec.md` 並行時，兩者改的檔案沒有重疊（本規格只碰 `src/shopify/` 與 `docs/shopify-new-product-dom.md`），不要互相合併。
> 實作時與 `SPEC-web-fill.md`、`docs/shopify-new-product-dom.md` 一起看；兩者衝突時以本規格為準，並回報使用者。

## 執行狀態

| 階段 | 內容 | 狀態 | 審查 |
|---|---|---|---|
| P0 | 現況盤點 + DOM 重偵察（只讀不改、不填值） | 未開始 | — |
| P1 | 更新 probe／fill JS + 逾時錯誤帶診斷資訊 | 未開始 | — |
| P2 | 驗證 + 實機（1 件商品，只填不存） | 未開始 | — |

每一階段做完先自驗（`cargo build`、`cargo test`、`cargo clippy --all-targets -- -D warnings`），再照審查協定送審，檔名 `request-shopify-lister-web-fill-recon-P<n>-r<k>.md`。
狀態的值只能是：未開始／進行中／驗證通過／阻塞。

## 背景（2026-12-11 已確認）

- 使用者按「建立」上架時，狀態列報：
  > ❌ 上架失敗：新增商品頁載入逾時（30 秒），請確認網路或 Shopify 後台是否正常
- 程式碼位置：`src/shopify/web_fill.rs:43`，`PAGE_READY_TIMEOUT = 30 秒`，`MSG_PAGE_TIMEOUT`；`wait_new_product_page_ready()`（約 257 行）每 500ms 跑一次 `src/shopify/js/new_product_probe.js`，30 秒內沒回 `ready` 就回這個錯。
- 使用者 2026-12-11 14:41 截圖證明：9222 Chrome 的新分頁已開到 `https://admin.shopify.com/store/mkpgij-b5/products/new`，頁面看起來已載好 — 標題欄（placeholder「短袖 T恤」）、說明欄工具列、多媒體檔案、狀態「啟用」都看得到。商店代號 `mkpgij-b5` 與 `shopify_config.json` 一致，網址正確。
- 可以排除的原因：不是沒登入（沒登入會報 `MSG_NOT_LOGGED_IN`）、不是被導到其他頁（會報 `MSG_UNEXPECTED_PAGE`）、不是 Chrome 沒連上 9222（會在 `worker_web_fill.rs` 的 CDP 預檢就失敗）、不是商品資料問題（填寫是在頁面 ready 之後才開始，現在根本還沒填到）。
- 因此最可能的原因：**Shopify 後台改版，probe 認不得新頁面了**，頁面看起來正常，probe 卻永遠回 `loading`。
- Probe 的 ready 條件（`new_product_probe.js`，現況）要三項同時成立：
  1. 標題：`s-internal-text-field[name="title"]` → shadowRoot → `input[name="title"]` 存在
  2. 描述：`textarea[name="descriptionHtml"]` 的 id → `window.tinymce.get(id)` 且 `initialized == true`
  3. 描述 iframe：`document.getElementById(id + "_ifr")` 的 `contentDocument` 裡有 `body#tinymce`
- 已知前科：`docs/shopify-new-product-dom.md` 是 2026-12-02 偵察的，當時 TinyMCE 是 6.8.6，描述編輯器 ID 已從 `product-description-ro` 變成 `product-description-rn`，程式才改成動態讀 ID（S2b）。2026-12-11 的截圖裡，說明欄工具列（段落／B I U A／清單／連結／圖片／影片／表格／…／鉛筆／眼睛／`</>`）與 12-02 的 TinyMCE 外觀已有差異，`window.tinymce` 是否還存在、描述編輯器是否已換成新編輯器，**尚未確認，P0 必須用程式實測確認，不要用猜的**。
- 使用者嘗試在 DevTools Console 手動跑診斷 JS，但 Chrome 新版 Console 顯示 `Write a comment to generate code...` 且不接受輸入／貼上（需先打 `allow pasting` 解鎖），手動診斷已卡住。**本規格改由程式自動偵察，不要求使用者再手動貼 Console 指令。**
- 程式現況缺陷（P1 一併修）：`wait_new_product_page_ready()` 逾時時只回一句 `MSG_PAGE_TIMEOUT`，把 probe 最後一次的 detail（title／editor／initialized／body 各是否成立、當下 href）丟掉了，下次再發生同樣問題又要靠手動猜。這次必須把診斷資訊帶進錯誤訊息。

## 使用者裁示（沿用 SPEC-web-fill，不可自行變更）

1. **只填不存**：填完就停，不得按「儲存」或任何會寫入商店的按鈕；由使用者檢查後自己按。P0 偵察全程不得填值、不得儲存。
2. 只操作程式自己開的分頁；不得讀取或操作使用者原有分頁、cookie、帳密。
3. 未登入時不嘗試登入，回報「請先在 9222 的 Chrome 登入 Shopify 後台」。
4. 任一欄位找不到或填寫失敗：不中斷其餘欄位，最後在狀態列列出失敗欄位；不得假裝成功。
5. CSV 匯出功能保留成備用，不刪除。
6. 不引入 Anthropic API 或任何 API key；不新增依賴（`Cargo.toml` 除版號外不動）。

## 現況盤點（P0 要再確認一次，數字以實測為準）

2026-12-11 盤點結果（BASE：v0.7.10）：

| 項目 | 現況 |
|---|---|
| 逾時常數 | `src/shopify/web_fill.rs:43`，`PAGE_READY_TIMEOUT = 30 秒`；`PROBE_INTERVAL = 500ms`；`EVAL_TIMEOUT = 5 秒`；`NEW_TAB_TIMEOUT = 10 秒` |
| Probe JS | `src/shopify/js/new_product_probe.js`：見上方 ready 三條件；`login` 判 `accounts.shopify.com` 或 `admin.shopify.com/login`；`unexpected` 判 origin＋路徑 ≠ 預期網址，寬限 3 秒 |
| Fill JS | `src/shopify/js/new_product_fill.js`：標題用 `s-internal-text-field[name="title"]` 原生 setter；描述用 `tinymce.get(id).setContent()` + `fire("input"/"change")` + `save()`，並比對純文字與 `textarea` 值；售價 `input[name="price"]`、重量 `input[name="weight"]`、庫存 `s-internal-number-field[name="inventoryLevels[0]"]`（見該檔後段） |
| 圖片上傳 | `src/shopify/web_fill/images.rs`：`s-internal-drop-zone` shadow 內 `input[type=file]`，`DOM.setFileInputFiles` |
| DOM 文件 | `docs/shopify-new-product-dom.md`，偵察日期 2026-12-02，S0 實測載入 8～16 秒；S1／S2／S2b 實測結果見該檔 |
| 上次成功 | S3 實機（2026-12-03）曾成功；2026-12-11 首次回報逾時，中間 Shopify 是否改版尚未確認 |

## P0 現況盤點 + DOM 重偵察（只讀，不修改任何檔案、不填值）

沿用 S0 的做法（`docs/shopify-new-product-dom.md` 開頭寫的方法），用 CDP 實際開頁、每秒取樣、只讀 DOM：

1. 經 9222 CDP `Target.createTarget` 自開分頁 → 導到 `https://admin.shopify.com/store/<shopify_config.json 的 store_handle>/products/new` → 每 1 秒以 `Runtime.evaluate` 只讀 DOM 並記錄各欄位首次出現秒數，上限 60 秒 → `Page.captureScreenshot` → `Target.closeTarget` 關閉自開分頁。**全程未填值、未按任何按鈕。**可用既有 S0 實驗腳本改寫（`recon.py` 在 `/home/<使用者>/fairprice-review/evidence/shopify-lister-web-fill-S0-r2/`），或用 Rust 測試裡的 `open_tab` 方式，擇一即可，要註明用哪一種。
2. 每秒記錄以下全部（不要只記錄 probe 要的三項，之後修 fill 也要用）：
   - `location.href`、頁面是否被導到登入頁或其他頁
   - 標題：`s-internal-text-field[name="title"]` 是否存在、shadowRoot 內 `input[name="title"]` 是否存在；若不存在，列出頁面上所有 `s-internal-text-field` 的 `name` 與所有 `input[name]`（前 30 個即可）
   - 描述：`textarea[name="descriptionHtml"]` 是否存在、id 是什麼；若不存在，列出頁面上所有 `textarea` 的 `name`／`id`（全部）；`window.tinymce` 是否存在（`typeof window.tinymce`）、`tinymce.get(id)` 是否存在、`initialized` 是什麼；頁面上所有 `iframe` 的 `id`；所有 `contenteditable` 元素的 tag／id／class（前 20 個）；描述區的實際編輯器是什麼（TinyMCE／其他，憑 `window.tinymce`、iframe、contenteditable 三者判斷，不要猜廠牌名稱以外的結論）
   - 售價 `input[name="price"]`、重量 `input[name="weight"]`、重量單位 `s-internal-select#ShippingCardWeightUnit`、庫存 `s-internal-number-field[name="inventoryLevels[0]"]`、媒體 `s-internal-drop-zone`，各是否在幾秒出現
   - 描述編輯器從頁面載入起，`initialized` 從 false 變 true 的秒數（若一直是 false，要寫明 60 秒內都沒變 true）
3. 報告要寫明結論是哪一種（只能選一種，證據不足就寫「無法判定」並列出缺的證據，不要硬選）：
   - A. 只是載入變慢（>30 秒才 ready）：三項最終都會出現，只是晚於 30 秒
   - B. 選擇器改了（標題或描述的 host／name／id 變了）：列出舊選擇器與新選擇器對照
   - C. 編輯器換了（TinyMCE 不見了）：列出新編輯器的定位方式與填值方式的初步判斷（只寫觀察到的 DOM，不要寫未驗證的填值程式碼）
   - D. 其他（寫明觀察到的現象）
4. 更新 `docs/shopify-new-product-dom.md`：在檔案最上方加一段「2026-12-11 重偵察」摘要（日期、結論 A／B／C／D、舊版與新版對照表），舊的 2026-12-02 內容保留不要刪；原始輸出 JSON 與截圖存到 `/home/<使用者>/fairprice-review/evidence/shopify-lister-web-fill-recon-P0-r<n>/`，報告裡寫明路徑。

**驗證**
- 報告列出 P0-2 每一項的首次出現秒數（或 60 秒內未出現），不是只有「有／沒有」。
- `git status` 除了報告檔與 `docs/shopify-new-product-dom.md` 以外沒有其他變更（偵察腳本若放在 repo 外，不進版控）。
- 完成後停下來，等使用者確認再進 P1。**P0 結論若是 C（編輯器換了），P1 的填值方式要先由使用者確認方向再動手，不要直接寫一整套新填值邏輯送審。**

---

## P1 更新 probe／fill JS + 逾時錯誤帶診斷資訊

### P1-1 Probe：`src/shopify/js/new_product_probe.js`

- 依 P0 結論改 ready 條件：
  - A（只是變慢）：ready 條件不改，只改 `PAGE_READY_TIMEOUT`（見 P1-3）。
  - B（選擇器改了）：改成 P0 找到的新選擇器；舊選擇器若還在頁面上其他地方出現，要寫明為何不用舊的。
  - C（編輯器換了）：改成新編輯器的就緒條件（例如 contenteditable 元素存在且可編輯、或新編輯器的初始化旗標）。就緒條件必須是「填值前真的能填」的條件，不只是「元素出現在畫面上」。
- Probe 回傳的 `detail` 要包含每一項的布林值（例如 `{"title":true,"editor":false,"initialized":false,"body":false}`），不要只回 `loading`。`web_fill.rs` 的 `ProbeState` 要跟著改（加 `detail: Option<String>` 或同等欄位，命名可依實作調整）。
- `login`／`unexpected` 的判斷不改。

### P1-2 Fill：`src/shopify/js/new_product_fill.js`（與 `images.rs` 若有需要）

- A：不改。
- B：標題／描述／售價／重量／庫存／媒體，凡是 P0 證明選擇器變了的欄位，同步改成新選擇器；填值方式（原生 setter + 事件、TinyMCE `setContent` + `fire` + `save`）若沒變就不動。
- C：描述欄的填值方式要重寫（例如改用 contenteditable 的 `insertHTML`／`execCommand`／新編輯器的 API，依 P0 觀察到的編輯器而定）。**只改描述欄**，標題／售價／重量／庫存／圖片的填值方式若 P0 證明沒變就不動。成功判定要與舊版對等：填完讀回純文字與要填的 HTML 純文字一致（忽略空白），且表單用的底層值與編輯器內容一致；做不到對等判定時，寫明哪一項做不到、改用什麼判定，並在送審檔裡標註為「未完全對等」。
- 圖片上傳（`images.rs` + `new_product_media.js`）：P0 若證明 drop-zone 選擇器變了才改，否則不動。

### P1-3 逾時與錯誤訊息：`src/shopify/web_fill.rs`

- `wait_new_product_page_ready()` 逾時時，錯誤訊息必須包含最後一次 probe 的診斷資訊，格式例如：
  ```
  新增商品頁載入逾時（30 秒），請確認網路或 Shopify 後台是否正常（最後狀態：title=true、editor=false、initialized=false、body=false；網址：https://admin.shopify.com/store/<handle>/products/new）
  ```
  網址只留 origin＋路徑，去掉查詢字串與 fragment（沿用現有 `redact_url`，不得把 token 類參數寫進錯誤訊息）。
- `PAGE_READY_TIMEOUT` 的改動規則：
  - P0 結論是 A 且實測 ready 時間在 30～60 秒之間：改為 60 秒，並在註解寫明實測秒數與日期。
  - P0 結論是 B 或 C：**不改 30 秒**，不要用拉長逾時來掩蓋選擇器問題。
  - P0 結論是 A 但實測 >60 秒才 ready：不要自行改成 90 秒，先停下來回報使用者。
- `MSG_PAGE_TIMEOUT` 常數本身不改文字（狀態列顯示的開頭保持不變），診斷資訊以 `format!` 附加在後面；測試裡若有斷言比對完整錯誤字串，要改成 `contains` 斷言，不要把診斷資訊寫死在測試裡。

### P1 驗證（機器可判定）

- `cargo build`、`cargo test`、`cargo clippy --all-targets -- -D warnings` 全部通過。
- 新增／修改測試：用假頁面（沿用 `web_fill_tests.rs` 的做法）證明逾時錯誤包含最後一次 probe 的 detail（例如 title=true、editor=false 時，錯誤字串裡有這四項）；probe 回 `ready` 的條件與 P0 新選擇器一致（假頁面要按新 DOM 寫，不要沿用舊 TinyMCE 假頁面來測新邏輯）。
- `grep -rn "tinymce\|descriptionHtml" src/shopify/js/ src/shopify/*.rs`：P1 結束後，殘留的 TinyMCE 引用要與 P0 結論一致（若結論是 C，probe／fill 裡不應再有 `window.tinymce`；若結論是 B，`descriptionHtml` 的引用要與新選擇器一致）。

---

## P2 驗證 + 實機（1 件商品，只填不存）

- 版號：`Cargo.toml` `0.7.10` → `0.7.11`；`README.md`「變更記錄」加一條，寫明 Shopify 新增商品頁 DOM 變更（P0 結論 A／B／C）、probe／fill 改了什麼、逾時錯誤現在會帶診斷資訊。
- `docs/shopify-new-product-dom.md` 的「填值前的就緒判斷」與「核心欄位」兩節，要更新成 P1 實作後的版本（選擇器、就緒條件、實測秒數）。
- 實機（Windows 安裝版或 WSL 開發版，擇一即可；要註明用哪一種）：
  1. 挑 1 件已翻好的商品（要有圖片），按「建立」，確認不再報 30 秒逾時。
  2. 附上狀態列截圖與 Chrome 分頁截圖：標題、描述、售價、重量、庫存、圖片都已填好，**未按儲存**（頂部應出現「未儲存的商品」列，程式不得按儲存）。
  3. 若有任一欄失敗，附上狀態列列出的失敗欄位與原因，不要只說「大部分成功」。
  4. 實機後在該分頁按「捨棄」或關閉分頁前，確認圖片清理有記錄（沿用 S2b 的做法，結果寫進送審檔，不要在實機商品上按儲存）。
- 不要求 3 件商品完整流程。本規格只要求證明逾時已修復、1 件商品能填好。

**驗證**
- `cargo build`、`cargo test`、`cargo clippy --all-targets -- -D warnings` 全部通過，輸出貼進送審檔。
- 上述實機 1–4 步的截圖齊全；若 P0 結論是 C，實機要額外附上描述欄讀回比對的證據（填完的純文字與要填的 HTML 純文字一致）。
- `git diff --stat` 只有本規格範圍內的檔案；`git status` 沒有 `products.db`、`image_cache/`、`target/`、`dist/`。

---

## 不得改動

- `src/translate/`、`src/amazon/`、`src/retext/`、`src/db/`、`src/review.rs`、`src/worker_translate.rs`（翻譯模型分流是另一個規格的範圍）。
- `src/shopify/web_fill/admin_api.rs`、`cleanup.rs`（S2b 圖片清理邏輯不動，除非 P0 證明 drop-zone 變了且清理要跟著改，那要先回報使用者）。
- 不改 61 欄 UI、不新增按鍵、不改「只填不存」裁示、不按「儲存」。
- 不引入 Anthropic API、OpenAI API、Gemini API 或任何 API key；不新增依賴（`Cargo.toml` 除版號外不動）。
- 不改 `shopify_config.json` 的讀取方式（`store_handle` 仍從該檔讀，商店代號 `mkpgij-b5` 不要寫死進程式碼）。

## 回報格式（每個階段完成時）

```
階段：Px
狀態：驗證通過 / 阻塞
驗證證據：<指令與輸出摘要>
變更檔案：<清單>
未驗證項目：<清單>
```

## 附錄：2026-12-11 使用者提供的證據（P0 要先讀）

- 錯誤截圖：狀態列 `❌ 上架失敗：新增商品頁載入逾時（30 秒），請確認網路或 Shopify 後台是否正常`，商品為日文規格商品（已賦值 32 欄）。
- 分頁截圖：`https://admin.shopify.com/store/mkpgij-b5/products/new`，頁面已載好，標題 placeholder「短袖 T恤」，說明欄工具列可見。
- DevTools 截圖：Console 顯示 `Write a comment to generate code...`，使用者一開始無法輸入／貼上，後來打 `allow pasting` 解鎖成功。
- **2026-12-11 14:49 使用者已跑完診斷 JS，結果如下（P0 部分結論已確認為 C，見下）：**
  ```json
  {
    "title": true,
    "textarea": null,
    "allTextarea": ["#"],
    "hasTinymce": "undefined",
    "initialized": null,
    "iframe": null,
    "body": null,
    "iframes": []
  }
  ```
  解讀：標題欄還在（`title: true`）；`textarea[name="descriptionHtml"]` 已不存在（`textarea: null`，頁面上只剩一個無 name、無 id 的 textarea）；`window.tinymce` 是 `undefined`；頁面上完全沒有 iframe。**TinyMCE 已被 Shopify 移除，描述編輯器已換成別的東西。P0 剩下的工作是找出新編輯器的 DOM（contenteditable／role／aria-label 等），不要再花時間確認 TinyMCE 是否還在。**
- **2026-12-11 14:50 使用者已跑完第二段診斷 JS，新編輯器已找到：**
  ```json
  {
    "contenteditable": [{"tag": "DIV", "id": "product-description-rn", "cls": "_Content_d6iqt_19", "aria": null, "role": "textbox"}],
    "textbox": [{"tag": "DIV", "id": "product-description-rn", "aria": null}]
  }
  ```
  解讀：新描述編輯器是 `<div id="product-description-rn" contenteditable role="textbox">`，id 後綴仍是動態的 `-rn`（與舊 textarea 的 id 規律相同，但元素已從 textarea 變成 div，且不再有 iframe／TinyMCE）。class `_Content_d6iqt_19` 是 Shopify 產生的雜湊 class，**不得寫死 class 來定位**，要用 `div[id^="product-description-"][contenteditable]` 或 `div[role="textbox"]` 附近的結構定位，P1 要實測哪一種穩定。P1 填值方式尚未驗證：候選做法是設 `innerHTML` 後派送 `input` 事件並確認 Shopify 表單狀態有更新（頂部出現「未儲存的商品」列、讀回純文字一致），不要假設 `setContent`／`execCommand` 可用，必須在實機實驗裡二選一並留證據。
