# P0 現況盤點報告：日文→繁中翻譯＋商品來源標籤

- 規格：`shopify-lister-translation-spec.md`（專案根目錄，使用者放置，未進版控）
- 盤點日期：2026-12-06
- 基準 commit：`ad68401`（工作目錄另有待審的 0.3.9 價格修正，未 commit，本階段未碰）
- 本階段只讀：DB 一律以 `mode=ro` 唯讀開啟；輔助腳本放在 session 暫存區，不在專案內。

---

## 1. 專案根目錄

```
$ pwd
/home/<使用者>/shopify_lister
```

WSL2 內開發。`C:\Users\<使用者>\shopify_lister` 未讀取、未修改。

## 2. 執行平台、語言框架、建置方式

- 語言：Rust 2021 單一 crate（`Cargo.toml` version `0.3.9`）。
- 框架：eframe／egui 0.29（介面）、chromiumoxide 0.7（CDP）、reqwest 0.12、rusqlite 0.32（`features = ["bundled"]`，SQLite 編進程式）、tokio。
- **實際執行平台：交叉編譯成 Windows exe，在 Windows 執行。** WSL 內 `cargo build` 只用於開發與測試。

```
$ cat installer/build.sh   （節錄）
TARGET=x86_64-pc-windows-gnu
command cargo build --release --target "$TARGET"
x86_64-w64-mingw32-strip -o "$EXE" "target/$TARGET/release/shopify_lister.exe"
makensis -V2 -DVERSION="$VERSION" ... installer/shopify_lister.nsi

$ awk '/InstallDir|SetOutPath/' installer/shopify_lister.nsi
InstallDir "$LOCALAPPDATA\${APP_ID}"
  SetOutPath "$INSTDIR"
  ; SetOutPath 決定捷徑的「開始位置」：程式的資料檔都相對於這裡
  SetOutPath "$INSTDIR"

$ ls -la /mnt/c/Users/<使用者>/AppData/Local/ShopifyLister
image_cache/  shopify_csv_exports/  products.db 104.0K  shopify_lister.exe 26.0M  uninstall.exe 112.9K
```

## 3. SQLite 檔案絕對路徑

程式內是相對路徑（相對於工作目錄＝安裝目錄）：

```
src/db.rs:8:  const DB_PATH: &str = "products.db";
src/db.rs:11:     let conn = Connection::open(DB_PATH)?;
```

| 用途 | 絕對路徑 |
|---|---|
| **實際使用（Windows 安裝版）** | `C:\Users\<使用者>\AppData\Local\ShopifyLister\products.db`（WSL：`/mnt/c/Users/<使用者>/AppData/Local/ShopifyLister/products.db`） |
| 開發用（WSL `cargo run`） | `/home/<使用者>/shopify_lister/products.db` |

## 4. Schema 與狀態欄位

Windows 安裝版 DB（唯讀）：

```
CREATE TABLE listed_products (
            id TEXT PRIMARY KEY,
            amazon_url TEXT NOT NULL,
            title TEXT NOT NULL,
            description_text TEXT NOT NULL,
            price_jpy REAL NOT NULL,
            multiplier REAL NOT NULL,
            weight_kg REAL NOT NULL,
            forwarding_fee_twd REAL NOT NULL,
            domestic_shipping_twd REAL NOT NULL,
            final_price_twd REAL NOT NULL,
            image_urls_json TEXT NOT NULL,
            updated_at TEXT NOT NULL
        , jpy_to_twd_rate REAL NOT NULL DEFAULT 0.215, field_overrides_json TEXT NOT NULL DEFAULT '{}');
CREATE TABLE scrape_cache (
            normalized_url TEXT PRIMARY KEY,
            raw_url TEXT NOT NULL,
            title TEXT NOT NULL,
            price_jpy REAL NOT NULL,
            description_text TEXT NOT NULL,
            weight_kg REAL NOT NULL,
            image_urls_json TEXT NOT NULL,
            cached_at TEXT NOT NULL
        , scraper_version INTEGER NOT NULL DEFAULT 0);
CREATE TABLE app_kv_cache (
            k TEXT PRIMARY KEY,
            v TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
-- rows listed_products: 8
-- rows scrape_cache: 3
-- rows app_kv_cache: 1
```

開發用 DB 相同，但 `scrape_cache` 尚無 `scraper_version` 欄（舊檔，程式啟動時才會補欄）；列數 1／1／1。

- **商品表**＝`listed_products`（已存檔的商品）；`scrape_cache`＝爬蟲快取。
- **沒有圖片表。** 圖片只以 JSON 陣列存在 `image_urls_json`（見第 5 項）。
- **沒有狀態欄位。** 唯一接近的是 `scrape_cache.scraper_version`（爬蟲版本，舊版快取視為失效，非流程狀態）。`app_kv_cache` 目前只有 `jpy_to_twd_rate` 一個鍵。

## 5. 圖片路徑格式

**DB 不存本機路徑，存的是 Amazon 原圖網址。** 本機檔案在 `<安裝目錄>\image_cache\`，檔名由程式算出：

```
src/amazon.rs:
fn cached_image_name(index: usize, url: &str) -> String {
    let ext = if url.ends_with(".png") { "png" } else { "jpg" };
    format!("{:02}_{:016x}.{}", index, hash_url(url), ext)
}
fn hash_url(url: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    hasher.finish()
}
```

3 筆實例（最新一筆 `listed_products`，用同一演算法在暫存區重算檔名，再檢查檔案）：

```
https://m.media-amazon.com/images/I/515nQJ5W0FL.jpg -> 01_afb993de0254fc43.jpg exists=true
https://m.media-amazon.com/images/I/51WjuT-a7tL.jpg -> 02_ede9a9b2e882f872.jpg exists=true
https://m.media-amazon.com/images/I/61PvOqR2JIL.jpg -> 03_f9981f3e78f33303.jpg exists=true
```

`image_cache` 共 61 個檔案（59 張圖＋`pending_upload_cleanup.json`、`upload_cleanup.log`）。

**對 P5 的影響（需使用者決定，見文末 D2）：**
- 圖片只有在按過「建立」（web-fill）後才會下載到本機；剛抓完、還沒建立的商品沒有本機圖片。
- 檔名雜湊用 `DefaultHasher`，Rust 官方不保證不同版本算出相同值；升級工具鏈後，從網址回推檔名可能對不上。
- 檔名序號依圖片在清單中的位置，使用者在介面移除圖片後，序號會跟著變。

## 6. 類別欄位

**沒有。** `listed_products`、`scrape_cache` 都沒有類別欄。唯一相關的是 Shopify 61 欄的 `Type (自訂商品類型)`（第 6 欄），依 2026-12-03 使用者裁示預設留空，可由使用者手填，存在 `field_overrides_json`：

```
src/models.rs:256:         // 2026-12-03 使用者裁示：類型、標籤預設留空
src/models.rs:257:         ("1. 基本識別與內容", "Type (自訂商品類型)", String::new(), false),
```

## 7. Claude Code 安裝位置、版本、參數

兩邊都有安裝：

```
$ which -a claude | sort -u ; readlink -f "$(which claude)"
/home/<使用者>/.local/bin/claude
/usr/bin/claude          （-> ../lib/node_modules/@anthropic-ai/claude-code/cli.js，舊的 npm 版）
/home/<使用者>/.local/share/claude/versions/2.1.337
$ claude --version
2.1.337 (Claude Code)            exit=0

> where claude                    （Windows cmd）
C:\Users\<使用者>\.local\bin\claude.exe
> C:\Users\<使用者>\.local\bin\claude.exe --version
2.1.162 (Claude Code)            exit=0
```

`--help` 參數比對（WSL 2.1.337／Windows 2.1.162 結果相同）：

| 參數 | 在 `--help` 中 | 實測 |
|---|---|---|
| `-p` / `--print` | 有 | 可用 |
| `--output-format json` | 有 | 可用 |
| `--json-schema <schema>` | 有（"JSON Schema for structured output"） | P3 再實測 |
| `--allowedTools` | 有 | — |
| `--disallowedTools` | 有 | — |
| `--max-turns` | **沒有**（隱藏參數） | **可用**：`--max-turns 1` exit 0、`num_turns: 1` |
| `--append-system-prompt` | 有 | — |

另有降低成本相關參數：`--strict-mcp-config`、`--setting-sources`、`--no-session-persistence`、`--model`、`--bare`（見第 8、9 項）。

## 8. 實測 `claude -p "回覆 OK" --output-format json`

WSL 版（在空的暫存資料夾執行，加 `--max-turns 1`）：exit 0，回傳單一 JSON 物件，頂層欄位：

```
type: "result"            subtype: "success"        is_error: false
api_error_status: null    result: "OK"              stop_reason: "end_turn"
terminal_reason: "completed"   num_turns: 1         session_id, uuid
duration_ms: 5446         duration_api_ms: 3520     ttft_ms: 4585
total_cost_usd: 0.2278328
usage{input_tokens: 2, cache_creation_input_tokens: 28232, cache_read_input_tokens: 9444, output_tokens: 4, ...}
modelUsage{"claude-opus-5-5": ...}   permission_denials[]   subagent_stats{}
safety_stops: 0   fast_mode_state: "off"   credential_expires_at: "2026-12-16T11:14:22.044Z"
（另有 ttft_stream_ms、time_to_request_ms、first_content_frame_ms、queued_turn_count、result_index）
```

**成本發現**：回一個「OK」花 0.228 美元，因為預設會載入使用者的全域設定、CLAUDE.md、hooks 與 MCP（cache_creation 28,232 tokens）。加上下列參數後：

```
$ claude -p "回覆 OK" --output-format json --max-turns 1 \
    --strict-mcp-config --setting-sources project --no-session-persistence --model claude-opus-5-5
exit=0
{'is_error': False, 'api_error_status': None, 'result': 'OK', 'total_cost_usd': 0.0569448, 'duration_ms': 2003}
input 2 / cache_creation 6871 / cache_read 9444
```

成本降約 75%、回應 2 秒。**不帶 `--model` 時回 429**（見第 9 項），所以 P3 必須明確指定模型。

## 9. 登入過期／未登入／額度不足時的行為

三種都實測到（未刻意破壞任何登入狀態）：

| 情況 | 如何觸發 | exit | `is_error` | `api_error_status` | `result` |
|---|---|---|---|---|---|
| **token 過期** | Windows 端 `claude.exe` 現況 | 1 | true | **401** | `Failed to authenticate. API Error: 401 OAuth access token has expired. Re-authenticate to continue.` |
| **未登入** | WSL `--bare`（不讀憑證） | 1 | true | null | `Not logged in · Please run /login` |
| **額度不足／模型不可用** | WSL `--setting-sources project` 且未指定 `--model` | 1 | true | **429** | `You're out of usage credits. Switch to another model, or manage usage credits at https://claude.ai/settings/usage?... to continue.` |

Windows 401 的原始輸出（節錄）：

```
exit=1
{"type":"result","subtype":"success","is_error":true,"api_error_status":401,"duration_ms":3023,
 "duration_api_ms":0,"num_turns":1,"result":"Failed to authenticate. API Error: 401 OAuth access token has expired. Re-authenticate to continue.", ...,"total_cost_usd":0}
```

**注意：錯誤時 `subtype` 仍是 `"success"`，判斷必須看 `is_error` 和 `api_error_status`。**

P3 的分類建議：
- `auth`：`api_error_status == 401`，或 `result` 含 `Not logged in`／`Failed to authenticate`。
- 新增 `quota`（規格沒有）：`api_error_status == 429`，不重試，提示使用者換模型或等額度。
- `offline`：**未驗證**（無法在不影響本機其他服務的情況下安全斷網）。打算在 P3 用假 `claude` 腳本模擬，判斷依據暫定為：exit≠0 且輸出不是合法 JSON，或 `result` 含連線錯誤字樣；P3 實作前先查 Claude Code 文件確認離線時的實際輸出。

## 10. 路徑轉換

程式在 Windows 執行，所以取決於 P3 用哪個 `claude`：

- **用 Windows 原生 `claude.exe`**：不需轉換，直接給 `C:\Users\<使用者>\AppData\Local\ShopifyLister\image_cache\...`。
- **用 WSL 的 `claude`（經 `wsl.exe`）**：需要轉換，規則為 `C:\X\Y` → `/mnt/c/X/Y`（磁碟代號轉小寫、反斜線改斜線）：

```
$ wslpath -u 'C:\Users\<使用者>\AppData\Local\ShopifyLister\image_cache\01_afb993de0254fc43.jpg'
/mnt/c/Users/<使用者>/AppData/Local/ShopifyLister/image_cache/01_afb993de0254fc43.jpg
$ wslpath -w /mnt/c/Users/<使用者>/AppData/Local/ShopifyLister/image_cache/01_afb993de0254fc43.jpg
C:\Users\<使用者>\AppData\Local\ShopifyLister\image_cache\01_afb993de0254fc43.jpg
```

從 Windows 叫 WSL 的 `claude` 要用絕對路徑（`bash -lc "..."` 在 cmd 的引號處理會出錯）：

```
> wsl.exe -e bash -lc "claude --version"
--version": -c: line 1: unexpected EOF while looking for matching `"'     exit=2
> wsl.exe -e /home/<使用者>/.local/bin/claude --version
2.1.337 (Claude Code)
```

另外，全域 CLAUDE.md 記錄過：電腦睡眠／喚醒後，WSL 的 `/mnt/c/` 會出現 `Input/output error`。如果用 WSL 的 `claude` 讀安裝目錄裡的圖片，會受這個問題影響。

## 11. 審查協定與狀態表格式

- 撰寫端協定：`/home/<使用者>/fairprice-review/WRITER-PROTOCOL.md`（章節：生效條件／審查單位／流程／禁止）。
- 專案差異：`/home/<使用者>/shopify_lister/CLAUDE.md`「審查協定」節：request／verdict 放 `/home/<使用者>/fairprice-review/`，檔名 `request-shopify-lister-<規格名或任務簡稱>-<單位>-r<n>.md`；SQL 執行計畫填「不適用（SQLite）」，改 schema 要附 `.schema` 前後差異；送審前跑 `cargo build`／`cargo test`／`cargo clippy -- -D warnings`。
- 過往紀錄：`verdict-shopify-lister-web-fill-S2-r1.md` … `verdict-shopify-lister-web-fill-S3-r1.md`。
- 狀態表格式範例（`SPEC-web-fill.md:62`）：

```
| 階段 | 狀態 | 審查 | 備註 |
| S2b | 完成 | r1 FAIL → r2 FAIL → r3 PASS | BASE `9e580f6`；`src/shopify/web_fill/{admin_api,cleanup,file_ids}.rs`；... |
```

## 12. 商品網址欄位

**已有：`listed_products.amazon_url TEXT NOT NULL`**（8 筆全部有值）。另有 `scrape_cache.raw_url`／`normalized_url`。

```
1796302213 | https://www.amazon.co.jp/dp/B0FLCJW132/ref=twister_B0H7HTR784?_encoding=UTF8&th=1
1796302157 | https://www.amazon.co.jp/dp/B0FLCJW132/ref=twister_B0H7HTR784?_encoding=UTF8&th=1
1796301918 | https://www.amazon.co.jp/dp/B0D4C8KZ3Q/ref=twister_B0H7HTR784?_encoding=UTF8&th=1
```

P1 回填：`UPDATE listed_products SET source_url = amazon_url WHERE source_url IS NULL;`（冪等）。驗證時 `source_url` 不為 NULL 的筆數應等於 8。新存檔的商品同時寫 `amazon_url` 和 `source_url`（`amazon_url` 是 NOT NULL，不能拿掉）。

順帶發現：`scrape_cache` 中 `B084DRZ4JQ` 的 `price_jpy` 是 `0.0`、`scraper_version` 2。這就是待審 0.3.9 修正的問題，0.3.9 把爬蟲版本升到 3 後，這筆會自動失效。

## 13. 介面上顯示商品標題的位置

全部在 `src/ui.rs`（`src/ui/` 只有 `image_list.rs`、`status_bar.rs`，不顯示標題）：

| # | 位置 | 函式 | 說明 | P6 是否加來源標籤 |
|---|---|---|---|---|
| 1 | `src/ui.rs:518` | `render_new_listing_tab` | 「新增商品」分頁 `pricing_grid` 的「商品標題」輸入框 | **是**（主要位置） |
| 2 | `src/ui.rs:1020` | `render_listed_items_tab` | 「已上架商品」清單每張卡片的標題（22pt 粗體） | **是** |
| 3 | `src/ui.rs:762`、`:826` | `render_new_listing_tab` | Shopify 61 欄預覽表中的 Title 那一列（`build_shopify_61_fields`） | 建議否（表格列，非標題） |
| 4 | `src/ui.rs:435` | `render_new_listing_tab` | 「✏️ 正在修改已上架商品：「標題」」提示橫幅 | 建議否（句子中引用） |
| 5 | `src/ui.rs:238`、`:932` | `load_into_editor`、`render_new_listing_tab` | 狀態列訊息中引用標題 | 否（暫時訊息） |

第 3、4 項是否也要加，請使用者決定（D5）。

---

## 需要使用者決定的事項（進 P1 前）

**D1. 用哪個 `claude`（P3 寫死在設定檔）**
- 建議：**Windows 原生 `claude.exe`**。理由：程式本身在 Windows 執行，不用轉換路徑，也不受睡眠／喚醒後 `/mnt/c/` 失效影響。代價：目前 token 已過期（401）、版本 2.1.162 較舊，要先在 PowerShell 執行 `claude` 重新登入並更新。
- 替代：`wsl.exe -e /home/<使用者>/.local/bin/claude`（已登入、2.1.337），但要轉換路徑，睡眠後可能失效。

**D2. 圖片從哪裡讀（影響 P1、P5）**
DB 沒有本機路徑，檔名是由網址雜湊算出來的，而且只有按過「建立」的商品才有本機圖片。建議 P1 加一張 `product_images`（商品、序號、網址、本機路徑）表，下載圖片時寫入路徑；P5 只依這張表讀檔，不從網址回推檔名。剛抓完、還沒下載的圖片，P5 要先下載到 `image_cache`，這會牴觸規格的「不從網站重抓」，請確認是否允許，或改成翻譯前必須先下載。

**D3. 翻譯要掛在哪個商品識別上（影響 P1）**
規格的 `translations.product_id` 假設商品已經存在商品表，但現在的流程是：抓取 → 編輯 → 「建立」或存檔，才寫進 `listed_products`。翻譯發生在存檔之前，那時還沒有 `listed_products.id`。建議改用 `scrape_cache.normalized_url`（例：`https://www.amazon.co.jp/dp/B084DRZ4JQ`）當作 key，存檔時再對應到 `listed_products.id`。

**D4. 「上傳 Shopify」的成功與失敗怎麼判斷（影響 P6）**
目前的「建立」是開 Shopify 新增商品頁自動填寫，**由使用者自己按儲存**，程式無法得知是否真的存檔。建議：web-fill 填寫完成＝`published`，web-fill 失敗＝`upload_failed`；或者把狀態名稱改成 `filled`。

**D5. 來源標籤要加在哪幾個位置**：建議第 13 項的 #1、#2；#3、#4 是否也要加？

**D6. 類別**：目前沒有類別欄位，對照表先全部用 `category = NULL`；或是以 61 欄的 `Type` 當作類別（目前預設空白）。

**D7. 模型與費用**：用 `--strict-mcp-config --setting-sources project --no-session-persistence --model <模型>` 呼叫，實測 Opus 5.5 回一句「OK」約 0.057 美元；實際翻譯一件商品的 token 數多很多，P3 會實測。要指定哪個模型？錯誤分類另外新增 `quota`（429）。

**D8. `--max-turns`** 不在說明裡，但實測可以用；照規格保留。

---

## 驗證

- 第 1–13 項都有內容，每一項都附指令輸出；`offline` 的行為標「未驗證」並寫明原因與判斷方式（第 9 項）。
- `git status`（見下）：本階段只新增本報告。其他變更是本階段之前已存在的待審 0.3.9 修正，以及使用者放的規格檔。

```
$ git status --short
 M Cargo.lock                      ← 0.3.9 價格修正（P0 之前已存在，待審）
 M Cargo.toml                      ← 同上
 M README.md                       ← 同上
 M src/amazon.rs                   ← 同上
 M src/amazon/extract.js           ← 同上
 M src/amazon/parse_tests.rs       ← 同上
?? docs/translation-p0-report.md   ← 本階段唯一新增
?? shopify-lister-translation-spec.md  ← 使用者放置的規格（狀態表依規格規則更新 P0 列）
```

## 使用者裁示

| 項目 | 裁示 | 日期 |
|---|---|---|
| D1 用哪個 `claude` | **WSL 版**：Windows 程式以 `wsl.exe -e /home/<使用者>/.local/bin/claude` 呼叫（寫死在設定檔）；圖片路徑轉為 `/mnt/c/...`。睡眠／喚醒後 `/mnt/c/` 失效時，只回報錯誤並提示 `wsl --shutdown`，不自動修復。 | 2026-12-06 |
| D2 圖片來源 | 圖片一讀入（抓取時）就存到本機新建的圖片預存資料夾，路徑記進 SQLite；P5 只讀這裡。 | 2026-12-06 |
| D3 翻譯綁定 | 以商品網址為 key；為避免錯置，另存 品番・型番・ASIN，三者要相符才沿用（缺欄位時的處理待確認）。 | 2026-12-06 |
| D4 上傳狀態 | 不追蹤 Shopify 上傳成功與否（使用者自行最後確認）；**文字一翻譯完就要預存**。 | 2026-12-06 |
| D5 來源標籤 | **存進 SQLite 新欄位**（覆蓋規格「標籤不存 DB」），依網址自動判別，不需使用者輸入。 | 2026-12-06 |
| D6 對照表 | 這一版先不做對照表，不分類別。 | 2026-12-06 |
| D7 模型 | 選正確率最高的模型。 | 2026-12-06 |
