# Shopify Lister：日文→繁中翻譯（文字＋圖片）＋商品來源標籤 規格

## 專案需求

**目標**：把抓下來的日文商品資料翻成正確的台灣繁體中文，經使用者審閱後存進 SQLite 並上架 Shopify，讓使用者不用自己逐字翻譯。

**需求**
1. 商品文字（商品特色、商品規格、商品說明）翻成台灣慣用的繁體中文。用詞要符合台灣習慣（例：影片，不寫視頻），數字、型號、單位不能錯、也不能漏。
2. 商品圖片裡的日文也要取出文字並翻譯，整理後併入商品說明。圖片已經存在本機，路徑記在 SQLite，不從網站重抓。
3. 建立常用語對照表，讓固定名詞的翻法一致（例：ポット型浄水器 → 濾水壺）。文字和圖片共用同一張表；使用者修改過的詞，可以回頭加進表裡。
4. 翻譯結果先存成待審。使用者審閱、修改後按下送出，才確定寫入 SQLite 並上傳 Shopify。
5. 翻譯由程式呼叫本機的 Claude Code（`claude -p`）執行。
6. **商品來源標籤**：SQLite 的商品表新增「來源網址」欄位。程式依網址判斷來源，在介面上**商品標題的正上方**顯示來源標籤。目前只讀取 amazon.co.jp 的商品，網址屬於 amazon.co.jp 時，標籤顯示 `amazon.co.jp`。日後會加入日本樂天和 BicCamera（https://www.biccamera.com/），所以判斷規則要做成對照表，新增來源時只需要加一筆設定。

**決策紀錄**
- 原本要求離線翻譯（本機 LLM），**改成連線呼叫 Claude Code**。理由：每天不到 10 件商品，量很小；連線翻譯比較省時、快速，也比較正確；本機模型還要處理顯卡、模型檔和打包的問題。
- 代價是翻譯時必須連網。沒網路時項目進入佇列，連線恢復後再翻。
- **P0 後使用者裁示（2026-12-06，詳見 `docs/translation-p0-report.md`「使用者裁示」）**，以下各階段已依此修改：
  - D1：用 **WSL 版 claude**，Windows 程式以 `wsl.exe -e /home/<使用者>/.local/bin/claude` 呼叫；圖片路徑轉成 `/mnt/c/...`。
  - D2：圖片一讀入（抓取時）就存到本機圖片預存資料夾 `image_store/`，路徑記進 SQLite（`product_images`）。
  - D3：翻譯以**商品網址**（正規化後，例 `https://www.amazon.co.jp/dp/B084DRZ4JQ`）為 key；另存 ASIN、品番・型番（舊版面讀「型番」）、メーカー型番。沿用舊翻譯前三者都要相符；**缺的值不比對，只比對兩邊都有的值**（裁示 A）；網址 ASIN 與頁面 ASIN 不同時直接報錯。
  - D4：不追蹤 Shopify 上傳成功與否（使用者自行最後確認）；**文字一翻譯完就存進 DB**。
  - D5：來源標籤**存進 SQLite 新欄位** `source_site`，依網址自動判別，不需使用者輸入（覆蓋原本「標籤不存 DB」）。
  - D6：**這一版不做對照表**，不分類別（需求 3 延後）。
  - D7：模型用正確率最高的 `claude-opus-5-5`。
- **P5 r1 審查後使用者裁示（2026-12-06）**：
  - `--max-turns` 依需要調整，不寫死 3：基本 3 回合，呼叫時附檔案（圖片切段）每個再加 1（見 P3）。
  - 抓取完成後**只自動翻譯文字**（P4）；圖片文字翻譯（P5）改由「翻譯圖片」按鈕觸發，翻的是編輯器目前的圖片清單（使用者可先移除不需要的圖）。圖片仍在抓取時存到本機（D2）。
  - 圖片譯文有 error 時存 `failed`（同 P4，P6 不能送出），見 P5 步驟 6。
  - 逾時重試前等 1 秒，讓上一次的 claude 程序結束（實測逾時後 1 秒內結束），維持同時只有 1 個呼叫。
  - 離線存 `pending` 後不在背景輪詢；下次載入同一網址或按「重翻」時再翻（P4 審查質詢 5）。
- **P6 開始前使用者裁示（2026-12-06）**：
  - 「重翻」只指文字。譯錯時由使用者在審閱畫面手動修改、按確認，不靠重翻修正；段落有使用者修改時，重翻前先跳確認（會覆蓋修改）。
  - 不做單張圖片重翻（程式無法判斷圖片哪裡翻錯）。圖片譯文逐張並列：左邊原圖、右邊可編輯的譯文，使用者逐張核實；不行時**自行上傳翻譯好的圖片**。
  - 上傳的翻譯圖上架時**取代原圖**（順序不變），那張圖的譯文不併入商品說明；格式 JPG／PNG／WebP，單檔 20MB 以內；用選檔視窗（Windows，新增套件 `rfd`）或拖放；原圖不動，上傳的圖另存。
  - 審閱畫面放在新的第三個分頁「翻譯審閱」。
  - 商品標題不翻譯，由使用者手動修改（維持原規格範圍）。
  - 已送出（approved）的譯文再修改時，狀態回到 `draft`，要再送出。
- **P6 安裝版實測後使用者裁示（2026-12-06）**：
  - 圖片先判斷：**以圖為主**（商品照、包裝照、情境照，文字只是包裝印刷、品牌、標誌、紙箱標語）不取文字、不翻譯；**圖文說明**（以圖為主、輔以說明文字）只取說明文字，包裝印刷、品牌標誌、紙箱標語不取。使用者舉例：上方大標＋中間產品包裝照＋下方打勾說明的圖，只翻大標與下方說明，中間包裝上的字不翻；左半部原料／製造商小字、右半部營養成分表的圖，只翻右半部（字小又密的原料、製造所、販賣者、過敏原、保存方法標示欄不取，營養成分表每表一區塊並標明屬於哪個品項）。判斷與理由存新欄位 `product_images.text_judgement TEXT NULL`，顯示在審閱畫面（修改 P5 步驟「取出所有日文」）。
  - 不能送出時要明白說出問題在哪：逐條列出哪張圖、原文、譯文、哪裡不符、怎麼修，可跳到那張圖；有問題的圖標紅框。不能只有一行「有 error」。
  - 審閱畫面的原圖要夠大（約半個畫面寬），不必縮小畫面才看得到；上傳的翻譯圖以同樣大小並列預覽。審閱分「文字／圖片」兩個子分頁。
  - 圖片全部翻過後再按「翻譯圖片」，先確認再**整批重翻**（會覆蓋圖片譯文的修改）；仍不做單張重翻。
  - 網址列的翻譯按鈕移到第二列（原本被擠出視窗，P6 實機發現）。

**不做**
- ~~這一版不做「把圖片中的日文換成繁體中文，產生新圖片」的處理（留到下一版評估）。圖片只做取出日文、翻譯成文字。~~（2026-12-06 使用者裁示改為要做，見 P6b）
- 不平行處理，一次只翻一件商品。
- 這一版不實作樂天和 BicCamera 的商品讀取，只預留來源對照表的擴充位置。

**完成標準**：3 件真實商品走完 翻譯 → 審閱 → 送出 的完整流程，所有驗證都沒有 error（見 P7）。

> 規則：依階段順序做。每個階段的驗證全部通過，才能進入下一階段。
> 每完成一個階段，就用 patch 更新下方的狀態表。接續的 session 只需要讀狀態表和「進行中」的那個階段章節。
> 規格的修改一律用 patch，不整檔重寫。
> 標成【未驗證】的數值是推估，要以實測結果為準。

## 執行狀態表

| 階段 | 內容 | 狀態 | 驗證 | 審查 | 備註 |
|---|---|---|---|---|---|
| P0 | 現況盤點（只讀不改） | 驗證通過 | 13 項皆附輸出；offline 未驗證 | — | `docs/translation-p0-report.md`；D1 已裁示（WSL 版）；**等使用者確認 D2–D7** |
| P1 | DB 新增表格與欄位 | 驗證通過 | 安裝版 DB 副本 migration ×2、列數 8／3／1 不變、回填 8／8、3／3；66 測試 | r1 PASS | BASE `ad68401`； `src/db/translation_schema.rs`、`src/source_site.rs`；證據 `fairprice-review/evidence/shopify-lister-translation-p1/` |
| P2 | 共用驗證模組 | 驗證通過 | 13 個驗證測試（每條規則正反例）；全部 79 測試 | r1 FAIL → r2 PASS | BASE `aae6da1`；`src/translate/{validate,numbers,schema}.rs`；字表來自 OpenCC `3c51809` |
| P3 | Claude CLI 呼叫器 | 驗證通過 | 假腳本 8 測試（成功／逾時／auth／不合格 JSON／重試成功／quota／offline／mount／other／序列化）；Windows 與 WSL 真實呼叫各 1 次 | r1 PASS | BASE `a6d7e3d`；`src/translate/{cli,cli_classify,prompt}.rs`；`--json-schema` 實測可用（`structured_output`） |
| P4 | 文字翻譯 | 驗證通過 | 假腳本 7 測試（全 draft、第二次 0 呼叫、メーカー型番 變更重翻、單邊型番沿用、ASIN 不符報錯、驗證失敗 failed、auth／offline、重翻）；Windows 真實呼叫 3 段全 draft、第二次未呼叫 | r1 PASS | BASE `a3342a6`；`src/translate/text.rs`、`src/db/translation_store.rs`、`src/worker_translate.rs`；實測修正 prompt（阿拉伯數字不改國字）與 P2「1 萬」空白 |
| P5 | 圖片文字翻譯 | 驗證通過 | 假腳本：長圖 3 段 1 次呼叫、無重複區塊、暫存已刪、mtime 不變；缺檔 warning 其他照常；重複區塊標記；auth 停止；Windows 真實呼叫長圖 6 區塊無重複、1 個標重複 | r1 FAIL（規格未改）→ 使用者裁示後 r2 PASS | BASE `45a6a56`；`src/translate/{image_text,image_split}.rs`、`src/image_store.rs`、`src/db/image_text_store.rs`；新增欄位 `product_images.text_translated_at`；P3 質詢 1 實測 claude 隨逾時結束 |
| P6 | 審閱畫面與狀態流程 | 進行中 | — | — | BASE `5332acf`；開始前使用者裁示見決策紀錄 |
| P6b | 圖片換字（產生中文版圖片） | 進行中（整合） | — | — | 使用者裁示新增；樣品 2026-12-06 使用者認可，接進翻譯審閱 |
| P7 | 整合測試（3 件真實商品） | 未開始 | — | — | |

狀態的值只能是：未開始／進行中／驗證通過／阻塞。
「審查」欄依照專案現有的審查協定（inquisitor）填寫。

---

## 不得改動

- 既有的表格和欄位只能新增，不能改名、刪除，也不能改型別。
- 原始圖片檔案只能讀取。
- 待審中的 0.3.9 價格修正不在本規格範圍內，不要碰相關程式碼。

---

## P0 現況盤點（只讀，不修改任何檔案）

把下列每一項盤點清楚，寫成 `docs/translation-p0-report.md`。每一項都要附上**實際指令和輸出**當作證據：

1. 專案根目錄：在 **WSL2** 內開發，回報 WSL 內的絕對路徑（例如 `/home/<使用者>/...`）。**Windows 底下的 `C:\Users\<使用者>\shopify_lister` 不是本專案，忽略它，不讀也不改。**
2. 程式的執行平台（直接在 WSL 執行，或交叉編譯成 Windows exe 執行）、使用的語言和框架、建置方式。
3. SQLite 檔案的絕對路徑。
4. 商品表和圖片表的 schema（`.schema` 的輸出），以及現有的狀態欄位和它們可能的值。
5. 圖片路徑在 DB 裡的格式（Windows 絕對路徑、相對路徑或 WSL 路徑），附 3 筆實例，並逐一確認檔案真的存在。
6. 商品有沒有「類別」欄位（對照表要依類別套用）。
7. Claude Code 的安裝位置（Windows 原生或 WSL）、`claude --version` 的輸出，以及 `claude --help` 中是否有下列參數：`-p`、`--output-format json`、`--json-schema`、`--allowedTools`、`--disallowedTools`、`--max-turns`、`--append-system-prompt`。
8. 實測一次：用 `claude -p "回覆 OK" --output-format json`，記錄回傳 JSON 的欄位結構和 exit code。
9. 登入過期或未登入時，CLI 的 exit code 和錯誤訊息是什麼。如果無法安全地模擬，就寫「未驗證」，並說明打算怎麼判斷。
10. 從程式呼叫 Claude Code 時，是否需要轉換路徑（Windows ↔ `/mnt/c/...`）。需要的話，附上一個實際轉換的範例。
11. 專案現有的審查協定和狀態表格式的位置。
12. 商品表是否已經有存放商品網址的欄位（欄位名稱，附 3 筆實例）。如果有，說明 P1 要怎麼把資料回填到 `source_url`。
13. 介面上所有顯示商品標題的位置（檔案路徑＋元件或函式名稱），列成清單，作為 P6 加上來源標籤的依據。

**驗證**
- 報告中第 1–13 項都有內容，每一項都附指令輸出，或明確標「未驗證＋原因」。
- `git status` 顯示除了報告檔以外沒有其他變更。

**完成後停下來，把報告交給使用者確認。使用者回覆之前，不得進入 P1。**

---

## P1 DB 新增表格與欄位

只能新增，migration 必須可以重複執行（冪等）。

（D3：商品以 `product_key`＝正規化商品網址識別，因為翻譯發生在存進 `listed_products` 之前。D6：不建 glossary。D4：狀態不含 published／upload_failed。）

```
translation_products(
  product_key TEXT PRIMARY KEY,  -- 正規化商品網址（normalize_amazon_url）
  source_url TEXT NOT NULL,      -- 原始網址
  asin TEXT NULL, item_model TEXT NULL, maker_model TEXT NULL,  -- ASIN、品番・型番（或型番）、メーカー型番
  created_at, updated_at
)
product_images(
  id INTEGER PRIMARY KEY, product_key TEXT NOT NULL, idx INTEGER NOT NULL,  -- idx 從 1 起
  url TEXT NOT NULL, local_path TEXT NOT NULL,   -- 相對於工作目錄，例 image_store\...
  created_at, UNIQUE(product_key, url)
)
translations(
  id, product_key TEXT NOT NULL, section TEXT CHECK(section IN ('features','specs','description','image_text')),
  source_hash TEXT NOT NULL,   -- 原文經 NFKC 正規化後的 sha256
  source_text TEXT, raw_translation TEXT, edited_translation TEXT NULL,
  status TEXT CHECK(status IN ('pending','draft','approved','failed')),
  warnings_json TEXT, error TEXT, model TEXT, created_at, updated_at,
  UNIQUE(product_key, section)
)
image_text_blocks(
  id, product_key TEXT NOT NULL, image_id INTEGER,  -- image_id → product_images.id
  role TEXT,  -- role：標題/特色/規格/注意事項/其他
  ja TEXT, zh TEXT, zh_edited TEXT NULL,
  duplicate_of_text INTEGER DEFAULT 0,   -- 跟文字說明內容重複的標 1
  sort_order INTEGER, created_at
)
```

`listed_products` 與 `scrape_cache` 各新增欄位：`source_url TEXT NULL`（來源網址）、`source_site TEXT NULL`（來源標籤，D5）。
回填：`listed_products.source_url` ← `amazon_url`；`scrape_cache.source_url` ← `raw_url`；兩表的 `source_site` ← `source_site(source_url)`（由程式計算，冪等：只補 NULL 的列）。新抓／新存的商品寫入時一定要填這兩欄。

來源判斷：寫一個函式 `source_site(url) -> Option<label>`，依照下表比對網址的 host（**比對 host，不是比對整串網址字串**）：

| host 規則 | 標籤 | 狀態 |
|---|---|---|
| `amazon.co.jp` 或 `*.amazon.co.jp` | `amazon.co.jp` | 啟用 |
| （預留）樂天 | 待定 | 未啟用 |
| （預留）`biccamera.com` 或 `*.biccamera.com` | 待定 | 未啟用 |

- ~~標籤不存進 DB~~（D5 改為存進 `source_site` 欄位；寫入時由 `source_site(url)` 自動算出，使用者不輸入）。
- host 不在表裡、或網址是空的：回傳 None（欄位存 NULL），介面上不顯示標籤。
- 這張對照表放在一個獨立的設定或常數裡，新增來源時只改這裡。

如果 P0 盤點發現商品表本身已經有可以沿用的狀態欄位，先在報告裡提出對應方式，經過使用者確認後才調整上面的設計。

**驗證**
- 把 DB 複製一份，在副本上執行 migration 兩次，兩次都成功。
- migration 前後，既有各表的列數完全相同。
- `.schema` 的輸出包含上面四個表，以及 `listed_products`、`scrape_cache` 的 `source_url`、`source_site` 欄位。
- 回填後：`listed_products.source_url` 不為 NULL 的筆數＝`amazon_url` 不為 NULL 的筆數；`scrape_cache` 同理對 `raw_url`；amazon.co.jp 的列 `source_site`＝`amazon.co.jp`。
- 用 Windows 安裝版 DB 的副本測試（P0：8／3／1 列）。
- `source_site` 單元測試：`https://www.amazon.co.jp/dp/B0XXXX` → `amazon.co.jp`；`https://amazon.co.jp/...` → `amazon.co.jp`；`https://evil-amazon.co.jp.example.com/` → None；`https://www.biccamera.com/...`（未啟用）→ None；空字串 → None。全部通過。

---

## P2 共用驗證模組（文字和圖片共用）

輸入原文、譯文、對照表，輸出 `errors[]` 和 `warnings[]`。

| 規則 | 等級 |
|---|---|
| 原文和譯文都先做 NFKC 正規化（全形數字轉半形） | 前處理 |
| 原文中的每個數字、型號（英數混合字串）、單位，都要出現在譯文中；「万」換算後的數字也算相符（例：1万 ↔ 1萬 ↔ 10000） | error |
| 譯文裡有平假名或片假名（D6：無對照表，不設保留清單） | error |
| 譯文裡有簡體專用字（字表依 OpenCC `STCharacters.txt` 的**資料檔**建立：簡≠繁、而且該字本身不是常用繁體字；只用資料檔，不引入 OpenCC 程式。P2 r2：「常用繁體字」再排除 OpenCC `TWVariants.txt` 的臺灣標準寫法與教育部常用國字標準字體表 4808 字；使用者裁示另擋「万」、放行「秘、凄、栖」） | error |
| Markdown 標題的層級和數量跟原文不同 | error |
| ~~原文出現對照表的 ja，譯文裡卻沒有對應的 zh~~（D6：本版不做） | — |
| 輸出不符合 JSON schema | error |

**驗證**
- 單元測試至少 10 個案例，每一條規則都要有正例和反例。必須包含：「４Ｌ→4L」通過、「1万円→1萬日圓」通過、譯文殘留「ブリタ」時判 error、混入「视频」時判 error。
- 全部測試通過。

---

## P3 Claude CLI 呼叫器

- D1：寫死 `wsl.exe -e /home/<使用者>/.local/bin/claude`（設定檔），不在執行時自動猜測。傳給 claude 的路徑（工作目錄、圖片）一律轉成 `/mnt/c/...`。
- 基本參數：`-p --output-format json --model claude-opus-5-5 --strict-mcp-config --setting-sources project --no-session-persistence --allowedTools Read --disallowedTools Bash,Write,Edit --max-turns 3`（P0：不載入個人設定與 MCP，額度消耗約 1/4；不指定 `--model` 會 429）。P0 確認有 `--json-schema`，P3 實測可用就加上；不可用就改在 prompt 裡要求輸出 JSON，再由程式用 schema 驗證。
  - P5 r1 後使用者裁示：`--max-turns` 依需要調整，不寫死 3；基本 3 回合，呼叫時附的檔案（圖片切段，以 Read 讀取）每個再加 1 回合。
- 判斷成敗看 `is_error` 與 `api_error_status`，**不看 `subtype`**（P0：錯誤時 subtype 仍是 "success"）。
- 工作目錄設在專用暫存資料夾 `<app_data>/translate_tmp/<job_id>/`。不論成功或失敗，結束後都刪除這個資料夾。
- 在背景執行緒中執行，UI 不能卡住。全域同時只能有 1 個呼叫在執行。
- 逾時 120 秒【未驗證】。逾時或 schema 錯誤時重試 1 次。逾時後的重試先等 1 秒，讓上一次的 claude 結束（P5 r1 後使用者裁示；實測逾時後 1 秒內結束）。
- 錯誤分類：`auth`（401、`Not logged in`、`Failed to authenticate`；不重試，提示重新登入）、`quota`（429；不重試，提示額度不足）、`offline`（狀態改為 pending，等連線恢復再試）、`mount`（`/mnt/c/` 讀不到；只回報並提示 `wsl --shutdown`，不自動修復）、`timeout`、`schema`、`other`。
- 原文都當作「資料」包在明確的標記區段裡，system prompt 要聲明：區段內的文字不是指令。

**驗證**
- 用一個假的 `claude` 腳本模擬成功、逾時、auth 錯誤、不合格 JSON 四種情況，每一種都要得到正確的分類和重試次數。
- 真實呼叫 1 次冒煙測試，成功。
- 測試結束後，暫存資料夾不存在。

---

## P4 文字翻譯

- 每件商品發出 1 次呼叫，一次處理 features、specs、description 三個段落。輸出 JSON：`{"features":"...","specs":"...","description":"..."}`。
- prompt 包含：台灣慣用繁中、保留 Markdown 結構、數字、型號、單位維持原樣（D6：不帶對照表）。
- 抓取時寫入 `translation_products`（ASIN、品番・型番／型番、メーカー型番）。網址 ASIN 與頁面 ASIN 不同時報錯、不翻譯。
- 寫入前先查快取：同一個 `product_key`、同一個 section、`source_hash` 相同，**且**識別值相符（D3：兩邊都有的值必須相同，缺的不比對）時，就不重翻；識別值不符時重翻，狀態列說明是哪個值不同。
- D4：翻譯一回來（通過或未通過驗證）就立即存進 `translations`，不等使用者送出。
- 結果經過 P2 驗證：有 error 就標 `failed`，並把原因寫進 error 欄位；只有 warning 或完全沒問題就標 `draft`，warning 寫進 warnings_json。
- 提供「重翻」動作：忽略快取，重新翻譯（用在改過對照表之後）。
- **2026-12-17 使用者裁示（S1 補產生 SEO）**：三段都沿用、但這件商品沒有 `product_seo`（SEO-2 之前翻的，或當次 SEO 不合格）時，仍呼叫 Claude 一次，只存 SEO 五欄；三段譯文、狀態、人工修改都不動，呼叫失敗或 SEO 不合格也不動。prompt 帶三段原文當依據。取代 SEO-2「舊快取沒有 SEO 不重翻」。S1 r1 PASS（v0.15.9）。
- **2026-12-17 使用者裁示（S1 標題用慣用搜尋詞）**：title_zh／seo_title 開頭用台灣一般消費者搜尋這類商品最常打的叫法，品牌可有可無；seo_description（也放在商品說明開頭）要帶到另一個常見叫法，標題與描述兩種叫法都涵蓋。
- **2026-12-17 使用者裁示（S2 補產生失敗）**：補產生 SEO 呼叫失敗或 SEO 不合格，同一件商品當天（當地日期）只自動試一次；當天再載入不呼叫，狀態列提示按「重翻」。按「重翻」不受限制。成功後清除紀錄（存 `app_kv_cache`，鍵 `seo_only_failed:<product_key>`，不改 schema）。
- **2026-12-17 使用者裁示（S2 Handle）**：有 ASIN 又有 handle_keywords 時，Handle＝英文關鍵字＋`-<asin>`（總長 ≤60、不切半個字、ASIN 一定保留）；沒有關鍵字才 `jp-<asin>`。只影響之後新建的商品，已上架的不自動改。
- **2026-12-17 使用者裁示（S2 存下網址代碼，做法 1）**：建立（網頁填寫或匯出 CSV）後把當下的 Handle 存進 `listed_products.shopify_handle`（只在空的時候寫，之後不換；一般存檔不碰）；「重新上架」匯出 CSV 與編輯時的 61 欄預覽，#01 一律用存下的值（使用者自己覆寫 #01 時以覆寫為準），避免規則或關鍵字變了變成重複商品。
- **2026-12-17 使用者裁示（S2 r1 審查後）**：
  - 重新上架不重算網址代碼：用使用者覆寫的 #01，沒有就用存下的；兩個都沒有就擋下，提示到 #01 填商店裡的網址代碼。
  - 匯出前用 Admin API 只讀核對商店裡有這個網址代碼的商品（`productByIdentifier`，草稿、封存也算）；找不到、或連不上商店都不匯出，並提示（已從商店刪除就改用「建立」；在 Shopify 改過網址代碼就在 #01 填現在的）。這也擋掉「網頁填寫後使用者在 Shopify 改了網址代碼、或 Shopify 自動加 `-1`，存下的值不對」的情況。
  - 補產生 SEO 時斷線（Offline）不算當天那一次。
  - 不賣食品，食品類商品不處理。
  - 使用者習慣：幾乎不重新上架，只有缺貨下架、補貨後才會。
  - 補存網址代碼的 Bastion、熊野筆兩件，同時把本機的標題、廠商（#04）、說明對齊商店現在的版本，避免重新上架時用舊的日文內容蓋掉商店。
- **2026-12-17 使用者裁示（S3 重新上架改成「草稿改回上架中」）**：使用者下架是把商品改成草稿，所以「重新上架」改成：
  1. 用網址代碼（#01 覆寫 → 存下的）到商店找商品（只讀）。
  2. 只有草稿才往下走；已上架中、封存、找不到都不動，只說明原因。
  3. 跳確認框，顯示商店裡的名稱、網址代碼、狀態，使用者按「改成上架中」才改。
  4. 改之前再查一次，要還是同一件草稿才改；只改狀態（`productUpdate status: ACTIVE`），內容、圖片、價格、庫存都不動。
  5. 讀回確認是上架中；本機記的名稱改成商店現在的名稱。
  - 不比對名稱，因為使用者有時會在後台改名稱；網址代碼不會動。
  - 上架時不另存 CSV；原本的重新匯出 CSV 改成「匯出 CSV（備用）」，保留 S2 的核對。
- **已知限制（S2）**：
  - 存下的網址代碼只在空的時候寫，不會自動更正；值不對時，靠重新上架前的商店核對擋下，由使用者在 #01 填正確值。
  - 本機資料（標題、說明等）如果和商店不同（例如直接在 Shopify 後台改過），重新上架時會用本機資料覆寫商店。
  - 同一件已上架商品再按「建立」，在 Shopify 會是另一件新商品。
  - CSV 只能帶 Amazon 原圖網址；重新上架會把商店裡換成中文的圖換回日文原圖（狀態列已有提示）。
- **已知限制（S3，2026-12-17 使用者同意寫入）**：
  - 重新上架只把商品狀態從草稿改成上架中，不會改 Shopify 後台商品頁「發布」區塊的銷售管道。下架時如果也取消勾選「線上商店」，改回上架中之後前台仍然看不到，要到後台勾回來。
  - 改成上架中之後讀回失敗（例如斷線），狀態列顯示黃色 warning，提示到後台確認；本機名稱不更新。使用者裁示維持黃色、不改成紅色 error，因為這時通常已經改成功了。
- **2026-12-17 使用者裁示（S2 載入自動帶入）**：每段譯文都已送出（approved）時，載入商品後自動把譯文帶入產品描述（內容與按送出相同）；有一段沒送出或送出後又改過就不帶；產品描述已被使用者改過（不再是抓下來的原文）也不覆蓋；編輯已存商品不自動換。

**驗證**
- 用 3 段固定的測試原文（含全形數字、万、品牌片假名、對照表詞），驗證結果全部是 `draft`，而且沒有 error。
- 同一件商品翻第二次時，不會發出 CLI 呼叫（用 log 或計數器證明）。
- 識別值不符（例：メーカー型番改變）時會重翻；只有一邊有型番時仍沿用。

---

## P5 圖片文字翻譯

0. D2：抓取完成時就把圖片下載到 `image_store/`，每張寫一列 `product_images`（已存在的不重抓）。
1. 從 `product_images` 讀出商品的圖片路徑（不從網址回推檔名）。檔案不存在的圖片記成 warning 並跳過，其他圖片照常處理。
2. 長邊超過 1500px【未驗證】的圖片，沿長邊切段，相鄰段重疊 10%【未驗證】，存到暫存資料夾。原圖不動。
3. **每張原圖的所有切段放在同一次呼叫**。prompt 要求：跨段重複的文字只輸出一次，並依閱讀順序排列。輸出：`{"blocks":[{"role":"...","ja":"...","zh":"..."}]}`。
4. 每個區塊都經過 P2 驗證。
5. 跟 P4 文字譯文內容重複的區塊（正規化後，zh 被文字譯文包含，或相似度 ≥ 0.8【未驗證】），標記 `duplicate_of_text=1`，預設不併入說明。
6. 依 role 整理成「商品特色、規格、注意事項」，產生 section=`image_text` 的 translations 紀錄（狀態 `draft`；併入的區塊有 P2 error 時存 `failed`，同 P4，P5 r1 後使用者裁示）。
7. 刪除暫存的切段圖。

**驗證**
- 用 1 張長圖（≥ 3 段）測試：輸出中沒有重複的區塊，暫存資料夾已刪除，原圖的 mtime 沒有改變。
- 把 1 筆路徑改成不存在的檔案：該張圖得到 warning，其他圖片仍然完成。
- 1 張圖片內容跟文字說明重複：該區塊的 `duplicate_of_text=1`。

---

## P6 審閱畫面與狀態流程

- 文字：顯示原文和譯文左右對照，譯文可以編輯。error 標紅，warning 標黃。
- 圖片：左邊是原圖，右邊是區塊清單（日文／繁中），可以編輯，也可以勾選或取消「併入說明」。
- 編輯中的譯文隨時存回 `edited_translation`／`zh_edited`（D4：不因關閉程式而遺失）。
- 按下送出：狀態改成 `approved`，核准的譯文帶入編輯器的商品說明（S2 起：之後再載入同一件會自動帶入），之後沿用現有「建立」流程填 Shopify。D4：不追蹤 Shopify 上傳結果，由使用者最後確認。
- 有 error 的項目不能送出。
- ~~送出時詢問是否加入對照表~~（D6：本版不做）。
- 狀態列沿用現有的樣式顯示翻譯進度。
- （使用者裁示，見決策紀錄「P6 開始前使用者裁示」）修改譯文時重跑 P2 驗證：有 error 存 `failed`，沒有存 `draft`（`approved` 的也回到 `draft`）；error／warning 寫回該列，使用者改正後就能送出。
- （使用者裁示）每張圖可上傳翻譯好的圖片：新增欄位 `product_images.replacement_path TEXT NULL`（上傳圖複製到 `image_store/<商品>/replaced/`，原圖不動）；有上傳圖時，填 Shopify 用上傳圖取代原圖、順序不變，那張圖的區塊不併入說明；可取消上傳。CSV 匯出（備用）無法帶本機檔案，仍用原圖網址並在狀態列提示。
- （使用者裁示）「併入說明」勾選存新欄位 `image_text_blocks.include_in_description INTEGER NULL`（NULL＝依預設：`duplicate_of_text`=1 不併入，其餘併入）；不改 `duplicate_of_text` 的意義。
- 「重翻」文字時，段落有 `edited_translation` 就先跳確認。圖片翻譯後，若目前圖片清單已沒有任何區塊，刪除舊的 `image_text` 列（P5 質詢 2）。
- 來源標籤：在 P0 第 13 項的 #1（「新增商品」分頁的商品標題輸入框）與 #2（「已上架商品」卡片標題），於標題正上方顯示 DB 的 `source_site`。NULL 時不顯示，也不留空白。

**驗證**
- 一件 amazon.co.jp 商品：#1、#2 兩個位置，標題正上方都顯示 `amazon.co.jp`（每個位置附一張截圖）。
- 一件 `source_site` 為 NULL 的商品：不顯示標籤，標題的位置沒有位移。
- 依序走完狀態流程：draft → approved。每一步都查 DB 確認狀態值正確；編輯後關閉再開，修改仍在。
- 有 error 的項目，送出按鈕呈現停用狀態。
- 上傳翻譯圖：格式／大小不符時拒絕並提示；接受後原圖檔 sha256 與 mtime 不變；填 Shopify 時上傳的是取代圖（單元測試驗證替換清單）。
- 用安裝版實際操作「抓取（自動翻文字）／🌐 重翻／🖼 翻譯圖片」，附狀態列截圖與 `translations` 查詢（P4 質詢 2）。

---

## P6b 圖片換字（2026-12-06 使用者裁示新增）

使用者在安裝版實測後指出：圖片仍是全日文。要的是**同一張圖、日文換成中文**（參考圖由 Grok 產生）。裁示做法 B「程式自己貼字」，並要求：
- **分圖層**：原圖（只讀）→ 文字遮罩 → 補好的背景圖層 → 中文字圖層 → 合成圖；各圖層分開存檔。修改譯文時只重畫文字圖層，不再呼叫 OCR 或 Claude。
- **精確無縫**：中文放在原日文的位置；去字只去筆畫（依顏色分出字與背景），筆畫位置用周圍像素修補（Telea 類修補），**不可用底色色塊**。

流程（每張「圖文說明」的圖）：
1. 位置：Windows 內建日文 OCR（`Windows.Media.Ocr`，語言 `ja`）取得每行文字的像素外框。實測可用（`evidence/shopify-lister-translation-p6/ocr-probe-output.txt`）。OCR 的字可能有誤，只用來定位。
2. 翻譯：Claude 看原圖與 OCR 行清單，決定哪些行要換字（沿用 P6 實測後裁示：包裝印刷、品牌標誌、密集小字不換），同一段的行合併翻譯，回傳每組的行 id、譯文、對齊（靠左／置中）、字體（黑體／明體）、粗細。
   - 整合時定案：沿用 P5 每張圖一次呼叫，區塊多回 `lines`（`{line, from, to}`：OCR 行號與字的範圍，同一行不同顏色拆成不同區塊）、`align`（left／center／justify）、`face`（sans／serif）、`bold`。`lines` 空陣列＝OCR 沒抓到。
   - 給 Claude 每行「約 N 字」（行寬 ÷ 行高）當譯文長度預算（樣品實測：譯文太短時兩端對齊字距會散開）。兩端對齊每字間最多加寬 0.25 字，超過改靠左。
   - 行號或字的範圍對不上 OCR：該區塊列為未換字，加一條 warning，不讓整張圖失敗。
3. 遮罩：每個行框內依顏色分出字的筆畫，略為擴張。
4. 背景：修補遮罩內的像素，延續周圍的紙紋、色條、漸層。
5. 文字：字型內建 Noto Sans TC／Noto Serif TC（OFL，依原字自動選，使用者裁示），字色取原字主色，字高對齊原行高，放不下自動縮小，依原行框重新排版。
6. 合成圖上架時取代原圖；**這張圖的譯文不併入說明**（使用者裁示）。
   - 整合時定案：不沿用 `replacement_path`（那是使用者上傳的），新增欄位 `product_images.retext_path`（合成圖）、`product_images.retext_bg_path`（背景圖層）、`image_text_blocks.retext_json`（框、對齊、字體、原字顏色、目前畫上的譯文、是否排不下）。上架取代圖＝上傳的優先，其次換字圖。
   - 檔案存在原圖旁的 `retext/`，檔名含內容雜湊（預覽才會更新）；只刪 `retext/` 裡的舊檔。
   - 審閱：右欄顯示換字圖，每個區塊標「已換到圖上／未換字／太長沒畫／圖上還是舊譯文」；改譯文後按「🖼 重畫這張圖」（只重畫文字圖層）。擋送出：畫在圖上的譯文 P2 有 error、改了沒重畫、太長沒畫上去。不擋送出：未換字（黃色提醒清單）。
   - **0.5.0 實測後使用者裁示（2026-12-06，取代上一條的版面與 P6「可跳到那張圖」）**：圖片分頁每張左邊顯示上架會用的圖（換字圖／上傳圖／原圖，原圖可展開比對），右邊是原文與譯文對照（可修改）。**以段為單位**（使用者更正：不是整張）：哪一段處理不好或不需要翻譯，就對那段按「✖ 取消（用原圖）」，圖上那段保留原本的字（不擦、不畫，整張從原圖重新去字），其他段照常換字；那段不擋送出、不列提醒、不併入說明，可按「恢復」；全部取消時沒有換字圖、上架用原圖。新增欄位 `image_text_blocks.keep_original INTEGER NOT NULL DEFAULT 0`；重翻時區塊重建即清除。
   - **0.5.1 實測後使用者裁示（2026-12-06）**：每段在「取消」旁加「✔ 確認」＝接受這段譯文，P2 驗證 error 不擋送出（例：「Point 01」的編號不是內容）；記在新欄位 `image_text_blocks.accepted_zh TEXT NULL`，與目前譯文相同才算確認（改了譯文自動失效）。圖片翻譯指示加一條：裝飾用的編號標籤（Point 01、STEP 1、①）不取、不放進 ja。
   - 大字補抓（0.5.1 實測圖 5 標題沒換字）：Windows OCR 認不出很大的字，改為原尺寸＋縮小一半各跑一遍，縮小版只補原尺寸沒抓到的行（重疊面積 ≥ 30% 視為已抓到），同列相鄰的段合成一行；短邊 < 800 像素不跑縮小版。不做「跳到」；問題與提醒清單放在可捲動區內，不佔住上方畫面（0.5.0 清單固定在上方，圖片區只剩一小條、無法捲動）。
   - **0.5.2 實測後使用者裁示（2026-12-06，取代上一條的「不做跳到」）**：問題清單與提醒清單每一條加「👉 跳到」按鈕，按了切到該分頁並捲到那一段（圖片問題捲到該區塊，文字問題捲到該段落），目標前標「👉」。使用者原本要拿掉的是 0.5.0 固定在上方、擋住捲動的清單，不是跳到功能。
   - 資料庫鎖定（0.5.2 實測錯誤「listed_products 回填 source_url 失敗: database is locked」）：開 DB 設 busy_timeout 15 秒；開 DB 時的 migration 改用 IMMEDIATE 交易（先取寫入鎖），別的連線在寫時等待，不再立刻失敗。
   - **0.5.3 實測後使用者裁示（2026-12-06）商品說明排版**：說明不可整段擠在一起，要存成 Markdown、上傳也要排版。「■」等記號 → 小標；行首或空白後的「・」→ 清單項目；「※」→ 獨立一段；**出現句號「。」就斷行**（使用者指定）。抓取時與組說明時都整理（已翻好的商品不重翻即生效）；審閱頁加排版預覽。只加換行與 Markdown 記號，不增刪文字。
   - **0.5.4 後使用者裁示（2026-12-06）營養成分**：一長串的營養成分改為「粗體標題＋每項一行」的清單，不用表格（Shopify Sidekick 依佈景主題 Horizon 判斷表格在手機上會擠或要左右捲動，建議清單）；名稱與數值之間加「：」（使用者同意，為唯一新增的字）。
   - OCR 由程式內建的 PowerShell 腳本呼叫（先轉 PNG 暫存，結束刪除）；Windows 沒裝日文 OCR 或失敗時，這張照常翻譯、不換字並列 warning。開發用 Linux 版沒有 OCR。
   - 字型隨安裝程式放在 `assets\fonts\`（含 OFL 授權檔），`tools/fetch_fonts.sh` 下載並驗 sha256。
   - OCR 選型（使用者裁示 2026-12-06）：用 Windows 內建 OCR；不用中國來源的軟體或模型（PaddleOCR 排除；Surya 2.5 底層為 Qwen 排除；manga-ocr 不能定位）。OCR 寫成獨立模組（`src/retext/ocr.rs`），日後可換 Google／Azure。
7. Claude 看到有日文、但 OCR 沒框到的字：審閱頁列為「未換字」提醒，由使用者手動處理（接受，或改用上傳翻譯圖）（使用者裁示）。

限制【未驗證】：字壓在照片上時修補可能留淡痕；描邊、漸層花體字只取主色；第一版不支援直書。

**階段安排**（使用者裁示）：先用 2 張範例圖（「お召し上がり方」、KAGOME「野菜を食べるスープ」）做樣品給使用者看，效果認可後再接進審閱流程。

**驗證**
- 樣品：2 張範例圖的合成圖，與原圖並列給使用者確認；遮罩、背景、文字圖層各存一份。
- 原圖 sha256 與 mtime 不變。
- 單元測試：遮罩只含筆畫（純色背景上的字，遮罩外像素不變）、修補後遮罩內與周圍色差在門檻內、排版不超出行框。
- 整合：OCR 輸出解析、範圍對框（含錯誤範圍）、去字重畫存檔與 DB（改譯文→擋送出→重畫解除、舊檔刪除、沿用背景圖層）、上架取代圖優先順序、太長列為問題、`retext/` 以外不刪；Rust 實機呼叫 Windows OCR（ignored 測試）。
- 安裝版端到端：對範例商品按「🖼 翻譯圖片」，審閱頁看到換字圖、改譯文重畫、送出；查 DB 與 `retext/` 檔案。

## P7 整合測試

挑 3 件真實商品（至少 1 件有長圖），跑完整流程：翻譯 → 審閱 → 送出（approved）→ 用「建立」填入 Shopify 新增商品頁（只填不存，D4：由使用者最後確認）。

**驗證**
- 3 件商品都沒有 error。
- 每件的 CLI 呼叫次數 = 1（文字）+ 有效圖片數量。
- 把結果記錄到 `docs/translation-p7-report.md`，內容包括：每件商品耗費的時間、warning 清單、使用者修改了哪些地方。

---

## 回報格式（每個階段完成時）

```
階段：Px
狀態：驗證通過 / 阻塞
驗證證據：<指令與輸出摘要>
變更檔案：<清單>
未驗證項目：<清單>
```
