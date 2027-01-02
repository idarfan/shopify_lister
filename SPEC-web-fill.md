# 規格：Shopify 新增商品改為「直接開網頁填寫」（web-fill）

2026-12-02 使用者要求。實作 session：`shopify-lister-45`（2026-12-02 使用者裁示，取代原訂的 `shopify-writer`），審查：`inquisitor`。
送審檔名：`request-shopify-lister-web-fill-<階段>-r<n>.md`。

## 背景

目前「建立／重新上架」按鈕（`WorkerCmd::CreateShopify`／`RelistShopify` → `shopify::export_shopify_csv_and_open_import`）
會產生 61 欄 Shopify 官方 CSV，再開商品列表頁讓使用者手動按「匯入」。
改成：經 9222 CDP（程式已連線的 `Browser`）開啟 Shopify 後台「新增商品」頁，由程式直接把欄位填進網頁。

## 使用者裁示（不可自行變更）

1. **只填不存**：填完就停，不得按「儲存」或任何會寫入商店的按鈕；由使用者檢查後自己按。
2. **圖片**：先存到應用程式的 `image_cache/` 目錄，再透過網頁的檔案上傳欄位上傳（不用「從網址新增」）。
   既有的下載函式（`image_cache/` + `{:02}_{hash}.{ext}` 命名）優先沿用。
3. **欄位**：61 欄全部保留（UI 與 `build_shopify_61_fields` 不刪），但**本規格只自動填核心欄位**：
   標題、描述（`markdown_to_shopify_html` 的結果）、售價、重量、圖片。
   其餘欄位由使用者評估是否自行填寫；要自動填哪些，之後由使用者另行裁示、另開階段。
4. 由 shopify-writer 實作、送 inquisitor 審查。
5. （2026-12-02，S1 審查質詢 5a）網頁填寫**套用 61 欄 UI 的覆寫值**：標題 #2、描述 #3、售價 #19、重量 #35 有覆寫時用覆寫值，與 CSV 匯出一致。S3 實作。
6. （2026-12-02，S1 審查質詢 5b）S3 接 UI 時對外提供 `shopify::fill_new_product_page`（目前在私有模組 `shopify::web_fill`）。
7. （2026-12-02，S2 實驗發現）在新增商品頁上傳圖片時，Shopify 當下就送出 `FileCreateMutation`，把圖寫進商店「內容 → 檔案」庫，不等按儲存。使用者裁示：**填了沒儲存，要刪掉檔案庫裡這次上傳的圖**。刪除方式用 **Admin API**（Dev Dashboard 自訂 App、client credentials grant、`read_files`／`write_files`、`fileDelete`），Client ID／secret 只從環境變數讀。只刪程式這次上傳且最後未被商品使用的檔案（依上傳時回傳的檔案 ID，不靠檔名）。另開階段 S2b 實作與送審。
8. （2026-12-02，S2 待決事項）同一商品的 Amazon 圖片只有部分下載成功時：**照樣上傳成功的圖**，「圖片」欄標為失敗並列出第幾張下載失敗（S2 現行做法，不改）。
9. （2026-12-03，S2b r2 質詢 2）清理時機：儲存（`/products/<id>`）與回到商品列表（捨棄）當下清理；**分頁關閉或導到其他頁面時不當下刪除**，留在待清理清單，下次啟動程式時補清。新增商品頁上不依媒體區狀態刪除（r2 必改 1）。2027-01-02（使用者同意）：Shopify 改成按捨棄後留在新增商品頁、表單清空，所以「先看過標題有字＋儲存列在畫面上，之後網址沒變、連續兩次輪詢都是標題空＋儲存列不在畫面上」也算捨棄，當下清理；一樣不看媒體區。Admin API 權限加 `read_products`（r1 質詢 1）。
10. （2026-12-03，S3）「重新上架」維持匯出 CSV（覆寫同 Handle 商品）；只有「建立」新商品改走網頁填寫，旁邊保留「匯出 CSV（備用）」。
11. （2026-12-03，S3）提供 Windows 11 安裝程式，併入 S3 送審：NSIS（WSL 端 `installer/build.sh` 交叉編譯＋`makensis`）；只裝給自己（`%LOCALAPPDATA%\ShopifyLister`，不需管理員），捷徑開始位置設為安裝資料夾；第一次安裝從 `%USERPROFILE%\shopify_lister` 複製 `products.db`、`image_cache`（舊資料夾不動）；不附 Chrome 捷徑；解除安裝保留使用者資料。S3 實機驗收用安裝後的 Windows 版。
12. （2026-12-03，S3 實測回饋）擴充裁示 3 的自動填欄位：
    - **庫存數量**：61 欄 #31（預設 5，可覆寫）直接填進「新莊 可用數量」；「已追蹤庫存」未開啟時列為失敗。
    - **廠商**：61 欄 #04 預設改為抓到的品牌（說明「商品規格」的「ブランド」），抓不到留空；CSV 匯出照帶。**不填進網頁**（0.3.4 使用者裁示：顧客看不到的欄位不自動填；實測只設搜尋欄文字存不進去，API 讀回仍是「我的商店」）。
    - 61 欄 #06「類型」、#07「標籤」預設改為空白。
    - 介面「全部抓取圖片清單」每張圖右側顯示預覽縮圖，可移除抓錯的圖、一鍵還原；移除只影響這次上傳／匯出的清單。
    - 版號改版時一併升級（0.3.0）。
    - （0.3.1 實測修正）廠商欄頁面就緒時常未畫出 → 改在圖片上傳後再填，最多等 15 秒；圖片上傳逾時改看進度（60 秒沒有新完成的圖才算逾時，總上限 10 分鐘），不再以固定 90 秒誤報；按下填寫立刻在狀態列顯示「填寫中」；狀態列字體 22px、可換行。
    - （0.3.3）圖片上傳完成改以 Shopify `fileCreate` 回應計數判斷（媒體區只畫前 7 張縮圖，數畫面會停在 7）；狀態列仿 uv：綠 done／黃 warning／紅 error／轉圈 running，上傳時顯示 `━━━╺━━ k/N` 進度條，不顯示表情符號。
    - （0.3.7）啟動補清的狀態列只顯示摘要（分頁 ID 前 8 碼、不列檔案 ID），完整內容在 `upload_cleanup.log`。
    - （0.3.8，送審前 e2e 發現）Shopify 檔案搜尋索引會延遲：上傳後幾秒內 `used_in:none` 查不到，未儲存的檔案被誤判「使用中」並移出清單而漏刪。改為：只靠搜尋判定使用中（不是這次儲存商品的媒體）且上傳未滿 10 分鐘的檔案，留在待清理清單下次再確認。漏掉的 3 個測試檔案經使用者同意已用 API 刪除。
    - （0.3.8）圖片 fileCreate 收齊後，再等畫面可見的預覽圖換成正式圖（最多 30 秒，逾時只註記不算失敗）。
    - Shopify Sidekick 回答（證據 `sidekick-20261203-174923.json`）：Dawn／Horizon 預設給顧客看的只有標題、描述、售價、比較價格（高於售價時）、圖片；廠商依佈景主題範本而定，可能顯示也可能不顯示；類型、標籤、系列、類別、條碼、重量、原產國、HS 代碼不顯示；SKU、庫存狀態、中繼欄位要在佈景主題編輯器加區塊才顯示；SEO 標題與描述只用在搜尋結果。
13. （2026-12-17，Shopify 新增商品頁改版，使用者回報「一直停在 products/new」）
    - **兩種版面都認得**：新版（描述 TinyMCE、標題一般 input、重量單位隱藏 input、庫存 `inventoryLevels[gid…]`、SEO 標題 `s-internal-heading`、廠商／類型／標籤 `s-internal-picker-*`、媒體區改「選取檔案」視窗）優先，舊版寫法留著備援。欄位對照見 `docs/shopify-new-product-dom.md`「2026-12-17 改版」。
    - **既有標籤**：新版標籤欄裡店裡已有的標籤，程式選取只會打勾、不會加進欄位（JS 點選、按 Enter 都一樣；Sidekick 回答沒有官方支援的寫法，證據 `sidekick-tags-answer.txt`）。使用者裁示：頁面上不填；**使用者按儲存後，程式用 Admin API `tagsAdd` 補上並讀回確認**，最多等 30 分鐘；沒儲存（捨棄、關分頁、導到別頁、逾時）就不補，結果顯示在狀態列。這是程式唯一會修改已儲存商品的地方（使用者同意，需 `write_products`，App 已有）。寫入前先用 Admin API 讀該商品的 `handle`／`createdAt`：handle 要等於這次填的、建立時間要晚於開分頁（容許 2 分鐘時鐘誤差），對不上就不寫，狀態列提示手動加（L1 r1 問題 1，使用者同意）。P41（使用者 12-21 同意）：建立時間符合但 handle 還不是這次填的時，不馬上放棄，每 10 秒重讀、最多等 3 分鐘，對上才寫；仍不符照舊提示手動加。建立時間不符的不等、不寫。原因：2026-12-21 CL-9301C 實例，Shopify 先用中文標題產生的 handle 建立商品（19:07:29），70 秒後（19:08:39）才自己改成這次填的；程式在 19:08:03 核對時對不上，標籤沒補。帶 9 張圖的草稿重測沒有重現（handle 第一次讀就對），延遲原因未查明。實測：有未儲存的變更時，Shopify 後台搜尋列點商品不會離開新增商品頁。
    - **圖片**：新版沒有 file input，程式點「上傳圖片、影片或 3D 模型」開「選取檔案」視窗（不會開 Windows 檔案對話框），在視窗的檔案欄位上傳；上傳後自動勾選的順序是上傳完成先後，商品圖順序＝勾選順序，所以程式先全部取消再照商品順序勾選，按視窗的「完成」（不是商品儲存）。
    - **檔案 ID 照檔名排序**：`fileCreate` 回應也是照上傳完成先後回來（實測 1、3、2），原本照收到順序對 alt 文字可能對錯張；改用回應裡的 `displayName` 對回上傳檔名排序（新舊版面都適用）。
    - 實機驗證經使用者同意：3 張測試圖上傳後由程式自動刪除；建一個草稿測試商品驗證既有標籤補上後刪除；防熊噴霧瓶完整跑一次不按儲存。
14. （2026-12-21，P39，使用者看到 CL-9301C 商品頁第 7 張 288×500 包裝圖被 Horizon 撐滿寬度、又糊又長）
    - **上傳前補白邊成正方形**：非正方形的圖，在改名暫存（`stage_renamed`）時補白邊成正方形，邊長＝原圖長邊，原圖置中；**不放大**。已經是正方形的圖照搬原檔、不重新壓縮。
    - 只用在上傳 Shopify 的暫存檔（`web_fill/square_pad.rs`）。原圖、X／Threads 附圖、CSV（用 Amazon 圖片網址，不經本機檔）都不變。
    - 格式照副檔名：JPEG 重新壓縮（品質 92），PNG／WebP 照原格式；透明的地方疊在白底上。
    - **先照 EXIF Orientation 轉正再補**（P42，處理 P39 r1 質詢 1）：補完的檔案重新編碼、不帶 EXIF，不先轉正的話，靠標記轉向的照片會躺著上傳。讀不到方向當作正的。正方形照搬原檔，EXIF 跟著保留。2026-12-21 正式資料 89 張（`image_store/<商品代碼>/` 底下直接放的圖，不含 `retext/`、`replaced/` 等子資料夾）：75 張沒有方向標記、14 張是 Orientation=1，兩種都當作正的（方向數字是 2026-12-22 重掃的，當天也是 89 張，但不保證跟 12-21 是同一批檔案；P46 補註）；改版前後補出來的檔案逐位元組相同（P45 更正，原寫「全是 Orientation=1」；重現：`python3 -I tools/scan_exif_orientation.py <image_store 路徑>`，需要 Pillow）。
    - 某張讀不出來或補不了，就用原圖上傳、在圖片欄結果註記「圖 N 補白邊失敗，用原圖」，不擋其他張。有補的話結果加「N 張補白邊成正方形」。
    - 已上架的 CL-9301C：P39 通過後經使用者同意（動手前再問一次）用 Admin API 換成補白邊的版本；其他已上架商品不動。
15. （2026-12-22，P43，P42 審查後使用者裁示「其他解碼點也要照 EXIF 轉正，整條換字流程一起改」）
    - 轉正抽成共用模組 `src/image_upright.rs`（`open`／`decode`／`size`／`needs_turning`），`square_pad` 改呼叫它。
    - 一律轉正的地方：X／Threads 附圖壓縮（`xpost/images.rs`）、剪貼簿點陣（`ui_logic/clipboard_image.rs`）、文字辨識整張與裁切重跑（`retext/ocr.rs`）、換字讀原圖（`retext/files.rs`）、告訴 Claude 的原圖寬高（`translate/image_retext.rs` `image_size`）、送 Claude 的切段（`translate/image_split.rs`）。
    - 換字流程這幾處必須同一個方向，字框座標才對得上；方向以使用者在瀏覽器看到的（照 EXIF）為準。
    - 送 Claude 的圖：不用切又沒有轉向標記的照舊原檔送出；**帶轉向標記的轉正後存成 JPEG 再送**，不靠 Claude 那端看不看 EXIF。
    - 不轉的地方：附圖沒超過上限照原檔送（EXIF 跟著走，X／Threads 自己轉正）；`image_replace.rs` 只驗證檔案解得開；正方形照搬原檔。
    - 2026-12-22 正式資料 337 張圖：314 張沒有方向標記、23 張是 Orientation=1，兩種都當作正的；已存的字框、換字圖不受影響，不用重畫（P44 更正，原寫「全是 Orientation=1」）。

## 約束

- 只操作程式自己開的分頁；不得讀取或操作使用者原有分頁、cookie、帳密。
- 商店網址沿用 `STORE_PRODUCTS_URL`（v0.7.9 起改讀 `shopify_config.json` 的 `store_handle`），新增商品頁為 `<STORE_PRODUCTS_URL>/new`；不寫死在多處。
- Shopify 未登入（被導到登入頁）時，不嘗試登入，回報「請先在 9222 的 Chrome 登入 Shopify 後台」。
- 任一欄位找不到或填寫失敗：不中斷其餘欄位，最後在狀態列列出失敗欄位；不得假裝成功。
- CSV 匯出功能保留成備用（UI 另一顆按鈕或選項），不刪除。
- 程式是 Windows 版（`target/release/shopify_lister.exe`），Chrome 也在 Windows；上傳檔案的路徑要用 Chrome 那一端看得到的絕對路徑。

## 階段

| 階段 | 內容 | 驗收 |
|---|---|---|
| S0 偵察 | 用 CDP 實際打開新增商品頁，記錄標題、描述編輯器（contenteditable／iframe）、售價、重量、媒體上傳欄位的 selector 與填值方式（React 受控元件需觸發 input 事件），寫進 `docs/shopify-new-product-dom.md`。不得填值或儲存 | DOM 文件＋截圖 |
| S1 開頁與文字欄位 | 新增 `shopify::fill_new_product_page`：開新分頁 → 等頁面就緒 → 填標題、描述、售價、重量；登入偵測；逐欄回報結果 | 實機截圖：四欄已填、未儲存；未登入時的錯誤訊息 |
| S2 圖片 | 確保圖片已在 `image_cache/`（缺的先下載），用 `DOM.setFileInputFiles` 上傳到媒體欄位 | 實機截圖：圖片張數與商品一致、順序正確 |
| S2b 未儲存圖片清理 | 盯住自開分頁：儲存（網址變 `/products/<id>`）後刪這次上傳但商品未使用的檔案；分頁關閉或捨棄則刪這次上傳的全部檔案（裁示 7） | 實機：捨棄後檔案庫無殘留；儲存後商品圖完整、無多餘檔案 |
| S3 接 UI | 「建立／重新上架」改走網頁填寫；CSV 匯出保留為備用；狀態列顯示「已填好 N 欄，請檢查後按儲存」與失敗欄位 | 從 UI 按鈕端到端實機一次 |

每階段送審前：`cargo build`、`cargo test`、`cargo clippy -- -D warnings`。

## 執行狀態表

| 階段 | 狀態 | 審查 | 備註 |
|---|---|---|---|
| S0 | 完成 | r1 FAIL → r2 PASS | BASE `b4358e2`；`docs/shopify-new-product-dom.md`、`docs/images/s0-new-product.png` |
| S1 | 完成 | r1 PASS | BASE `d8fe87c`；`src/shopify/web_fill.rs`、`src/shopify/js/`（尚未接 UI，S3 接） |
| S2 | 完成 | r1 PASS | BASE `54902f6`；`src/shopify/web_fill/images.rs`、`src/amazon.rs`（下載逐張回報）；含 S1 質詢 1～4 |
| S2b | 完成 | r1 FAIL → r2 FAIL → r3 PASS | BASE `9e580f6`；`src/shopify/web_fill/{admin_api,cleanup,file_ids}.rs`；含描述編輯器 ID 改為動態讀取（S1 缺陷） |
| S3 | 完成 | r1 PASS | BASE `44ba707`；接 UI、安裝程式（裁示 11）、爬蟲修正（`SPEC-amazon-scraper.md`）、裁示 12 |
| L1 新版面 | PASS | r2 | BASE `949a3a9`，v0.15.8；r2 補標籤前核對 handle／建立時間；裁示 13：兩種版面、既有標籤存好後補、「選取檔案」視窗照順序勾選、檔案 ID 照檔名排序 |
| P39 補白邊 | 完成 | r1 PASS | BASE `9c6dd53`；裁示 14：上傳 Shopify 前非正方形圖補白邊成正方形、不放大；`web_fill/square_pad.rs`、`images.rs` `stage_renamed` 回傳 `Staged`；PASS 後 v0.15.18 |
| P41 等 handle 跟上 | 完成 | r1 PASS | BASE `7c14748`；`tag_patch::{judge_identity,settle_identity}`，`HANDLE_SETTLE_WAIT` 3 分鐘、`HANDLE_POLL` 10 秒；取代 `check_same_product`；v0.15.20 |
| P42 補白邊轉正 | 完成 | r1 PASS | BASE `f5d5865`；處理 P39 r1 質詢 1：`square_pad::decode_upright` 照 EXIF Orientation 轉正再補；v0.15.21 |
| P43 其他解碼點轉正 | 完成 | r1 PASS | BASE `cb817ac`；裁示 15：共用 `image_upright`，附圖壓縮、剪貼簿、OCR、換字、圖片寬高、切段都照 EXIF 轉正；v0.15.22 |
| P44 方向統計更正 | 完成 | r1 PASS | BASE `551f626`；處理 P43 r1 質詢 1：裁示 15 與 README P43 記錄改成「314 張沒有標記、23 張是 1」；只改文件不升版 |
| P45 P42 方向統計更正 | 完成 | r1 PASS | BASE `2e48da8`；處理 P44 r1 質詢 1：裁示 14 與 README v0.15.21 記錄改成「75 張沒有標記、14 張是 1」，寫明掃描範圍並附重現指令；只改文件不升版 |
| P46 重掃日期與壞檔 | 完成 | r1 PASS | BASE `6e43a8b`；處理 P45 r1 質詢 1：裁示 14 補註方向數字是 12-22 重掃；`tools/scan_exif_orientation.py` 讀不出來的檔記為「讀不出來」、列出路徑、不中止；只改文件與工具不升版 |
| discard-stay 捨棄留在原頁 | 完成 | r1 PASS | BASE `18487f2`；裁示 9 補充（2027-01-02）：按捨棄後留在 `/products/new`、表單清空也算捨棄並當下清理；`js/new_product_discard.js`、`web_fill/discard_watch.rs`、`TabOutcome::DiscardedInPlace`；`54361bf` → v0.15.53 |
