---
version: alpha
name: shopify_lister
description: Shopify 單品上架助手桌面工具的設計系統。密度優先、滿寬少留白，欄寬合字寬；版面規則來自使用者裁示，改介面前先讀本檔。
colors:
  primary: "#0f766e"
  primary-dark: "#115e59"
  primary-soft: "#e6f4f1"
  accent: "#ea580c"
  accent-dark: "#c2410c"
  accent-soft: "#fff4ec"
  danger: "#b91c1c"
  danger-soft: "#fdf1f1"
  ok: "#15803d"
  ok-soft: "#eef8f0"
  warn: "#b45309"
  warn-soft: "#fdf6e7"
  ink: "#1f2937"
  muted: "#6b7280"
  line: "#e3e8ee"
  bg: "#f4f6f8"
  card: "#ffffff"
typography:
  body:
    fontFamily: '"Microsoft JhengHei", "Noto Sans TC", "PingFang TC", "Segoe UI", system-ui, sans-serif'
    fontSize: 19px
    lineHeight: 1.55
rounded:
  md: 14px
  sm: 10px
---

# shopify_lister DESIGN.md

格式依 Google Labs DESIGN.md 規格（YAML tokens + markdown 散文）：
https://github.com/google-labs-code/design.md/blob/main/docs/spec.md
tokens 是規範值；下方散文是套用規則。實際 CSS 變數在 `ui/styles.css` 的 `:root`，
改顏色/字級時兩邊同步。與 muse_kafis 共用同一套視覺語言。

## Overview

單人使用的 Windows 桌面工作工具（Tauri 2 + 純 HTML/CSS/JS，無 Node 建置、
離線可用）。設計目標是**一屏看完最多資料、不截斷**：滿寬、少留白、
欄寬剛好合字寬。egui 版因「醜的太厲害」被淘汰，不要回到那種原生控件感。
使用者是唯一使用者，他的裁示就是規格；不要自作主張加按鈕、徽章或說明文字。

## Colors

teal 主色、橘色強調；語意色只用於狀態（成功/警告/危險），不裝飾。

## Typography

內文 19px，系統字型（Microsoft JhengHei 優先），不載外部字型、離線可用。

## Layout

- 滿寬少留白，欄寬合字寬，不留白佔版面；表頭標題置中。
- 省下的寬度給主要內容（譯文、品名、圖片預覽）。
- 編輯器網址欄左邊提示只留「（有快取 0 秒載入）：」
  （使用者裁示，移除「貼上 Amazon 網址後按 Enter」）。
- 貼上網址即判別來源標籤顯示在標題左邊（amazon.co.jp／rakuten.co.jp／
  biccamera.com）；未實作的來源按 Enter 要明說還沒做，不假裝成功。
- X／Threads 發文預覽用彈出層；圖片只放串文第一則。

## Components

- 下拉選單箭頭要清楚（粗 chevron icon，不要原生小箭頭）。
- 狀態訊息要分辨錯誤原因並顯示原因（前例：X 填入失敗要顯示原因；
  Threads 未登入 vs 找不到「新串文」入口要分開，不要誤報未登入）。
- 自動填入永遠不點發佈；發佈由使用者自己按。

## 圖片換字（retext）

使用者裁示（2026-12-13，圖 10 規格清單重畫後）：

- **字體大小要一致**：同一清單/同組文字用同一字級（以原圖行高為準），
  不要每列各自縮放造成大小不一；譯文較長時整組一起縮，優先整組一致。
- **原本字是什麼色就應該是什麼色**：新字顏色比照原字取樣，混色段
  （例：標籤白、數字橘）各自用原色繪製，不要全變白色。
- **列基線與原列對齊**：新字垂直位置對齊原列中心、與列首圖示置中對齊，
  不要上下漂移。
- **超框就小一級，絕不壓到其它物品**（使用者裁示 2026-12-13）：
  譯文若超出框體、會壓到圖示/照片/鄰列，字級可以小一級塞入框內；
  絕不溢出、絕不壓到其它物品。
- **右側的字級是多少，左側就應該是多少**（使用者裁示 2026-12-13，圖 7）：
  新字字級比照原圖同位置字級，原圖大字就大字、原圖小字就小字，
  不要自行縮放（例：「2%配合」的「添加」要跟原「配合」一樣大，
  不可縮成小字躲在 % 旁）；僅超框壓到其它物品時小一級。
- **字級用量的，不用推估**（使用者裁示 2026-12-13，圖 8）：原字級是多少就用多少，
  判斷不出來可以用量的——擦字時實測原字筆畫像素高，新字渲染墨跡高對齊實測值
  （容差 ±5%）；框高只當上限夾制，不當字級依據。保留段（例：2026）像素不可被
  鄰段擦字/修補碰到。
- **擦字修補不可傷及背景照片主體**（使用者裁示 2026-12-13，圖 7）：
  背景熊臉/毛皮等照片區不可被修補抹糊；修補只收斂在筆畫附近，
  框外與照片區的乾淨背景原樣保留。

## Do's and Don'ts

- ✅ 改介面前讀本檔；新裁示先寫進本檔再實作。
- ✅ 批次交付：小修正累積成一包，一次建置驗證。
- ❌ 不要加使用者沒要求的按鈕/徽章/欄位/提示文字。
- ❌ 不要左右大留白、不要欄寬超出字寬、不要表頭靠左。
