# 填入 X 發文：P0 實測＋盤點報告（2026-12-07）

證據放在 `/home/<使用者>/fairprice-review/evidence/shopify-lister-x-post-p1/p0/`（隨 P1 送審；P1 r1 質詢 1 更正路徑）。

> 時間戳說明（P1 r1 質詢 1）：`probe-output.txt` 是同一次執行的原始輸出，沒有合併或修改。行首時間取自 WSL 的系統時鐘，執行中被往回校正過，所以時間會倒退。同一天的另一次執行也一樣：「建立前 14:30:16」之後緊接「target id 14:30:13」。P3 改用單調時鐘（`performance.now()`）記錄經過時間。

各檔案：
- 腳本：`probe.mjs`、`dom-probe.mjs`、`count-probe.mjs`
- 原始輸出：`probe-output.txt`、`dom-probe-output.txt`、`count-probe-output.txt`
- 截圖：`compose-filled-unposted.png`

全程遵守兩條規則：
- 只操作程式自己開的分頁（`Target.createTarget` 回傳的 target id）。
- 沒有點 Post，沒有送出 Ctrl/Cmd+Enter。

測完都先清空發文框，再用 `Target.closeTarget` 關掉自開分頁。

## 實測結果

| 項目 | 結果 | 證據 |
|---|---|---|
| CDP 連 9222、開 `https://x.com/compose/post` | 成功，target id 每次不同（例：`01E5C2FFEA946D2C04C5243233F44797`） | probe-output |
| 登入判斷 | 已登入，發文對話框出現 | probe-output |
| **回覆檔指定的選擇器** | ❌ **兩個都失效**：X 已改版，頁面上只剩 1 個 data-testid（`SearchBox_Search_Input`），找不到 `tweetTextarea_0` 和 `fileInput` | dom-probe-output |
| 改用的選擇器 | 文字框：`[role="dialog"] textarea`（現在是普通的 textarea，不是 Draft.js）<br>附圖：`[role="dialog"] input[type="file"]`（`multiple`，接受 jpg/png/webp/gif/mp4/mov） | dom-probe-output |
| 逐字輸入後讀回 | `Input.insertText` 一次送一個字；讀回的 `value` 與輸入完全相同（含換行、網址、emoji） | probe-output：`讀回＝輸入 true` |
| 附圖做法 A：`DOM.setFileInputFiles`（傳 Windows 路徑） | 可行，附件數 0→1 | probe-output |
| 附圖做法 B：buffer → DataTransfer → change 事件 | 可行，附件數 1→2 | probe-output |
| 大圖（12MB PNG 雜訊圖） | X **直接接受**，附件數 2→3，沒有任何錯誤提示 | probe-output |
| 其他分頁 | 數量（5）與網址雜湊在測試前後相同；只記數量與雜湊，不讀內容 | probe-output |

## 字數規則（X 發文框實測）

做法：在自開分頁填入不同長度的文字，只讀取 Post 鍵是否停用，以及剩餘字數。

| 填入內容 | 剩餘字數 | Post 鍵 |
|---|---|---|
| 中文 12,500 字 | 0 | 可按 |
| 中文 12,501 字 | −2 | 停用 |
| 英文 25,000 字 | 0 | 可按 |
| 英文 25,001 字 | −1 | 停用 |
| 101 字元網址＋空白＋中文 12,488 字 | 0 | 可按 |
| 同上，中文 12,489 字 | −2 | 停用 |
| emoji 12,500 個 | 0 | 可按 |
| emoji 12,501 個 | −2 | 停用 |

結論：
- 每個字的計算：中文 2、英文 1、emoji 2，網址不論長短都算 23。
- 上限剛好是 25,000。
- 與回覆檔的加權規則完全一致。

## 盤點

| 範本欄位 | 程式裡對應的欄位 |
|---|---|
| {品名}、{品名規格} | `listed_products.title`／編輯器標題。**目前是日文原文**，例如「カゴメ 野菜スープ…」。翻譯規格沒有翻標題，依回覆檔指示只回報，不自行加功能 |
| {台幣售價} | 由 `calc_total_twd`（`src/models.rs:74`）算出；編輯器的 `current_total_twd()`（`src/ui.rs:197`）呼叫它，結果存成 `listed_products.final_price_twd`（例：2397）。要用哪個值，等使用者指示 |
| {賣點1..3} | `translations` 的 `features` 段（`edited_translation`，沒有時用 `raw_translation`） |
| {規格n} | `translations` 的 `specs` 段，每一列一行 |
| {適用情境}、{emoji} | 程式裡沒有對應欄位，照回覆檔：預覽時手填，emoji 用設定檔預設值 |
| 圖片 | 換字圖 `product_images.retext_path`；有上傳的翻譯圖時優先用 `replacement_path`。~~以圖為主的圖用原圖 `local_path`~~：使用者裁示附圖只能用翻譯好的圖，原圖不列入（P1 r1 質詢 4 更正） |

**款式資料：沒有。** 抓取只取「目前選定款式」的圖片與價格。同一商品的不同款式（例：クリンスイ 1.0L 與 2.2L）在已上架清單裡是兩筆各自獨立的商品。因此多款規則目前沒有資料可以套用。

## 待使用者決定
1. **選擇器改用新的**：回覆檔指定的 `tweetTextarea_0`、`fileInput` 已經失效。是否改用 `[role="dialog"] textarea`、`[role="dialog"] input[type="file"]`（集中放在 `src/xpost/selectors.rs`），並更新回覆檔與規格？
2. **標題是日文**：發文裡的 {品名} 要怎麼處理？
3. **多款**：程式沒有款式資料。P1 是否先只做單款，等之後有款式資料再做多款？
4. **附圖做法**：A、B 都可行，建議用 A（直接傳 Windows 路徑，不必把整張圖讀進記憶體）。
5. **大圖**：12MB 的 PNG，X 照樣接受，規格 P3 的「超過上限先壓縮」可能不需要。這次只測了一張，建議保留壓縮功能，但門檻放進設定檔。
