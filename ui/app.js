"use strict";
/* Shopify 自動上架系統 — Tauri 前端主程式
   狀態、文案與行為對照舊 egui 介面（src/ui.rs 與 src/ui/*.rs）。
   呈現邏輯（翻譯鍵三態、啟用條件、狀態分類、售價、61 欄）由 Rust commands 計算。 */

const { invoke, convertFileSrc } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { getCurrentWebview } = window.__TAURI__.webview;

const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => (
  { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

/* 與 models::normalize_amazon_url 相同（只用來判斷是不是同一件商品） */
function normalizeAmazonUrl(raw) {
  const t = String(raw || "").trim();
  for (const marker of ["/dp/", "/gp/product/"]) {
    const pos = t.indexOf(marker);
    if (pos >= 0) {
      const asin = (t.slice(pos + marker.length).match(/^[A-Za-z0-9]*/) || [""])[0];
      if (asin.length >= 10) return `https://www.amazon.co.jp/dp/${asin}`;
    }
  }
  return t.split("?")[0];
}

const NO_PRODUCT_HINT = "畫面上沒有商品資料：先貼上網址按 Enter 抓到商品";
const PAUSED_HINT = "抓取暫停中：先「再等一下」抓完或「放棄」";
const NO_URL_HINT = "先輸入商品網址";
const URL_CHANGED_NOTE = "⚠ 網址已改，畫面上還是原本那件商品：按 Enter 抓新網址，或把網址改回去";
const SCRAPING_LOCK_NOTE = "⏳ 抓取中：網址欄與商品欄位已鎖定，抓完、暫停或放棄後才能修改";
const ABANDONED_STATUS = "⚠ 已放棄抓取，保留的分頁已關閉";
/** 61 欄 #03：Body (HTML 描述) */
const OVERRIDE_BODY_INDEX = 3;

const S = {
  tab: "editor",
  url: "",
  title: "",
  description: "",
  priceJpy: 0,
  rate: 0.215,
  multiplier: 1.3,
  weightKg: 0.5,
  forwardingFee: 500,
  domesticShipping: 68,
  imageUrls: [],
  originalImageUrls: [],
  overrides: {},
  showOnlyFilled: false,
  editingId: null,
  editingTitle: null,       // original_title_for_delete
  scrapedTitle: "",         // 抓到的日文原標題（標題自動帶入比對用）
  autoTitle: "",            // 上次自動帶入的 title_zh
  scrapedDescription: null, // 抓到的原文描述（已送出譯文自動帶入比對用；null＝不自動帶）
  statusText: "正在連接 127.0.0.1:9222 Chrome...",
  rateStatus: "正在取得即時日幣匯率...",
  pendingCleanup: null,     // {ok:true,count} | {ok:false,error}
  cacheCount: 0,
  lastLoadedFromCache: false,
  listedProducts: [],
  listedSites: {},
  listedSearch: "",
  isBusy: false,
  scraping: false,
  scrapePaused: null,
  lastAutoScrapedUrl: "",
  chromeConnected: false,
  loadedUrl: null,
  loadedSnapshot: null,
  sourceLabel: null,
  fillProgress: null,
  barColors: [],
  reviewRgb: [15, 118, 110],
  platformWindows: true,
  isTranslating: false,
  translatingJob: null,
  retranslatingImage: null,
  translateBtns: null,
  gate: null,
  totalTwd: 0,
  fields61: null,
  urlCheck: { ok: false, error: "" },
};

function snapshot() {
  return {
    title: S.title.trim(),
    description: S.description,
    price_jpy: S.priceJpy,
    weight_kg: S.weightKg,
    image_urls: [...S.imageUrls],
    overrides: { ...S.overrides },
  };
}
function urlChanged() {
  return S.loadedUrl !== null &&
    normalizeAmazonUrl(S.loadedUrl) !== normalizeAmazonUrl(S.url);
}
function validUrl() {
  const u = S.url.trim();
  return (u.startsWith("http://") || u.startsWith("https://")) &&
    (u.includes("amazon.co.jp") || u.includes("amzn."));
}
function hasProductData() {
  return S.title.trim() !== "" || S.imageUrls.length > 0;
}
function productBlockReason() {
  if (S.scrapePaused) return PAUSED_HINT;
  if (!hasProductData()) return NO_PRODUCT_HINT;
  if (urlChanged()) return URL_CHANGED_NOTE;
  if (!validUrl()) return NO_URL_HINT;
  return null;
}
function rememberLoaded() {
  S.loadedSnapshot = snapshot();
  S.loadedUrl = S.url.trim();
}
function rememberSaved(item) {
  S.loadedSnapshot = {
    title: item.title,
    description: item.description_text,
    price_jpy: item.price_jpy,
    weight_kg: item.weight_kg,
    image_urls: [...item.image_urls],
    overrides: { ...(item.shopify_field_overrides || {}) },
  };
  S.loadedUrl = item.amazon_url.trim();
}
/* P1：重抓同一件商品（上次載入的網址正規化後相同）時留下使用者改過的廠商 #04，其餘覆寫照舊清掉 */
function keptVendorOverride() {
  const same = S.loadedUrl !== null && normalizeAmazonUrl(S.loadedUrl) === normalizeAmazonUrl(S.url);
  const v = S.overrides[VENDOR_INDEX];
  return same && v !== undefined ? { [VENDOR_INDEX]: v } : {};
}
function forgetLoaded() {
  S.loadedSnapshot = null;
  S.loadedUrl = null;
}
function clearProductData() {
  S.title = "";
  S.description = "";
  S.scrapedDescription = null;
  S.priceJpy = 0;
  S.weightKg = 0.5;
  S.imageUrls = [];
  S.originalImageUrls = [];
  S.overrides = {};
  S.sourceLabel = null;
  S.editingId = null;
  S.editingTitle = null;
  S.lastLoadedFromCache = false;
  window.Review.reset();
  forgetLoaded();
}

/* ── 狀態列 ─────────────────────────────────────────── */
let statusSeq = 0;
async function renderStatus() {
  const seq = ++statusSeq;
  $("rate-label").textContent = S.tab === "review" ? "" : S.rateStatus;
  const pc = S.pendingCleanup;
  $("pending-cleanup").textContent = !pc || (pc.ok && pc.count === 0) ? ""
    : pc.ok ? `🧹 上傳圖片待清理 ${pc.count} 筆（關掉的分頁會在下次啟動時清）`
    : `⚠️ 讀不到待清理清單：${pc.error}`;
  try {
    const v = await invoke("status_view", { text: S.statusText });
    if (seq !== statusSeq) return;
    const tag = $("status-tag");
    tag.textContent = v.show ? v.level : "就緒";
    tag.className = "status-tag" + (v.show ? ` tag-${v.level}` : "");
    $("status-text").textContent = v.show ? v.display : "";
  } catch (_) { /* 狀態列分類失敗不擋操作 */ }
  const cells = $("progress-cells");
  if (S.fillProgress && S.fillProgress.total > 0) {
    cells.hidden = false;
    cells.title = S.fillProgress.step;
    const filledCount = Math.round((S.fillProgress.done / S.fillProgress.total) * S.barColors.length);
    cells.innerHTML = S.barColors.map((c, i) =>
      `<span class="progress-cell${i < filledCount ? " filled" : ""}" style="${i < filledCount ? `background:rgb(${c[0]},${c[1]},${c[2]})` : ""}"></span>`).join("");
  } else {
    cells.hidden = true;
    cells.innerHTML = "";
  }
}
function setStatus(text) {
  S.statusText = text;
  renderStatus();
  refreshGate();
}

/* ── P7k：停用的按鈕點了要有反應 ───────────────────────
   按鈕不用 disabled（停用的按鈕點了完全沒反應，使用者以為按了），
   改成 aria-disabled 看起來停用，原因放 data-block-reason，點了在狀態列說明（同 P7e 送出） */
// 原因不加開頭符號：狀態列統一用「⚠️ 現在不能按「…」：原因」
const BUSY_HINT = "正在處理（抓取、建立、匯出或填入中），完成後再按";
// 原因可能有好幾行（X／Threads 門檻）：狀態列只有一行，換行改成「；」
function oneLine(reason) {
  return String(reason).split("\n").map((s) => s.trim()).filter(Boolean).join("；");
}
// 樣板字串用：有原因就輸出停用屬性
function blockAttr(reason) {
  return reason ? `aria-disabled="true" data-block-reason="${esc(oneLine(reason))}"` : "";
}
// 已存在的按鈕用：有原因就停用、沒有就恢復
function setBlocked(btn, reason) {
  if (!btn) return;
  btn.disabled = false;
  if (reason) {
    btn.setAttribute("aria-disabled", "true");
    btn.dataset.blockReason = oneLine(reason);
  } else {
    btn.removeAttribute("aria-disabled");
    delete btn.dataset.blockReason;
  }
}
// 捕獲階段先攔：停用的按鈕不執行原本的動作，只在狀態列說明原因
// （沒有 data-block-reason 的 aria-disabled 按鈕照舊交給自己的處理，例：審閱頁送出）
document.addEventListener("click", (e) => {
  const b = e.target instanceof Element ? e.target.closest('button[aria-disabled="true"]') : null;
  if (!b || !b.dataset.blockReason) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  setStatus(`⚠️ 現在不能按「${b.textContent.trim().slice(0, 20)}」：${b.dataset.blockReason}`);
  showDialogBlockNote(b);
}, true);

// 彈出視窗（X／Threads 預覽）會蓋住狀態列：在視窗裡、按鈕下方另顯示一行原因，幾秒後消失（使用者裁示，審查 P7k r1 質詢 1）
const BLOCK_NOTE_MS = 6000;
function showDialogBlockNote(btn) {
  const dialog = btn.closest('[role="dialog"]');
  if (!dialog) return;
  dialog.querySelectorAll(".block-note").forEach((n) => n.remove());
  const note = document.createElement("div");
  note.className = "block-note";
  note.setAttribute("role", "status");
  note.textContent = `⚠️ 現在不能按：${btn.dataset.blockReason}`;
  btn.insertAdjacentElement("afterend", note);
  setTimeout(() => note.remove(), BLOCK_NOTE_MS);
}

/* ── 通用確認框（確認後才執行，與舊版相同） ───────────── */
let confirmResolve = null;
function askConfirm(title, lines, yesLabel, noLabel) {
  return new Promise((resolve) => {
    confirmResolve = resolve;
    $("confirm-title").textContent = title;
    $("confirm-lines").innerHTML = lines.map((l) => `<div>${esc(l)}</div>`).join("");
    $("confirm-yes").textContent = yesLabel;
    $("confirm-no").textContent = noLabel;
    $("confirm-modal").hidden = false;
    $("confirm-no").focus();
  });
}
function closeConfirm(answer) {
  $("confirm-modal").hidden = true;
  if (confirmResolve) { confirmResolve(answer); confirmResolve = null; }
}
$("confirm-yes").addEventListener("click", () => closeConfirm(true));
$("confirm-no").addEventListener("click", () => closeConfirm(false));

/* ── 分頁 ───────────────────────────────────────────── */
function switchTab(tab) {
  if (S.scraping && tab !== "editor") return;
  S.tab = tab;
  document.querySelectorAll("#main-tabs .tab").forEach((b) =>
    b.classList.toggle("active", b.dataset.tab === tab));
  $("panel-editor").hidden = tab !== "editor";
  $("panel-listed").hidden = tab !== "listed";
  $("panel-review").hidden = tab !== "review";
  $("panel-analytics").hidden = tab !== "analytics";
  renderStatus();
  if (tab === "review") window.Review.enter();
  if (tab === "listed") renderListed();
  if (tab === "analytics") renderAnalytics();
}
document.querySelectorAll("#main-tabs .tab").forEach((b) =>
  b.addEventListener("click", () => switchTab(b.dataset.tab)));

/* ── 訪客分析（SEO-5）：報表入口，點連結在 9222 Chrome 開新分頁 ── */
async function renderAnalytics() {
  const root = $("analytics-root");
  const v = await invoke("analytics_data");
  if (!v.ok) {
    root.innerHTML = `<div class="card"><h2 class="card-title">📊 訪客分析</h2>
      <p>讀不到商店設定：${esc(v.error)}</p></div>`;
    return;
  }
  const ga4Note = v.ga4_configured
    ? ""
    : `<p class="muted">GA4 連結目前開首頁（要直達資源：在 shopify_config.json 填 ga4_property_id，GA4 管理 → 資源設定看得到純數字 ID）。</p>`;
  root.innerHTML = v.sections.map((section) => `
    <div class="card">
      <h2 class="card-title">${esc(section.title)}</h2>
      ${section.links.map((l) => `
        <div class="analytics-link-row">
          <button type="button" class="btn btn-primary analytics-open" data-url="${esc(l.url)}">開啟</button>
          <div>
            <div><strong>${esc(l.title)}</strong> <span class="muted">（${esc(l.source)}）</span></div>
            <div>${esc(l.description)}</div>
            <div class="muted">${esc(l.note)}</div>
          </div>
        </div>`).join("")}
    </div>`).join("") + `
    <div class="card">
      <p class="muted">${esc(v.api_note)}</p>
      ${ga4Note}
      <p class="muted">限制：手機具體型號 Shopify 看不到（GA4 有型號欄位）；社群單篇貼文要靠下方 UTM 連結區分；不要把 Email／電話放進 UTM。</p>
    </div>`;
  root.querySelectorAll(".analytics-open").forEach((b) =>
    b.addEventListener("click", async () => {
      const r = await invoke("open_analytics_link", { url: b.dataset.url });
      if (!r.ok) setStatus(`⚠ ${r.error}`);
    }));
}

$("utm-generate").addEventListener("click", async () => {
  const r = await invoke("utm_link", {
    target: $("utm-target").value,
    source: $("utm-source").value,
    campaign: $("utm-campaign").value,
    content: $("utm-content").value,
  });
  if (r.ok) {
    $("utm-result").value = r.url;
    $("utm-note").textContent = "把這個連結貼進團購文；之後在 Shopify Sessions by referrer 加 UTM 維度、或 GA4 流量開發看成效。";
  } else {
    $("utm-result").value = "";
    $("utm-note").textContent = `⚠ ${r.error}`;
  }
});
$("utm-copy").addEventListener("click", async () => {
  const text = $("utm-result").value;
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    $("utm-note").textContent = "已複製。";
  } catch {
    $("utm-result").select();
    $("utm-note").textContent = "複製失敗，連結已選取，請按 Ctrl+C。";
  }
});

function renderChrome() {
  $("tab-listed").textContent = `📋 已上架商品 (${S.listedProducts.length})`;
  $("tab-listed").disabled = S.scraping;
  $("tab-review").disabled = S.scraping;
  $("tab-analytics").disabled = S.scraping;
  $("cache-label").textContent = `⚡ 網址快取：${S.cacheCount} 筆`;
  $("clear-cache").hidden = S.cacheCount === 0;
}

/* ── 編輯器渲染 ─────────────────────────────────────── */
function renderPresets() {
  $("multiplier-presets").innerHTML = [1.3, 1.4].map((v) =>
    `<button type="button" class="preset-btn${Math.abs(S.multiplier - v) < 0.0001 ? " active" : ""}" data-mult="${v}">× ${v.toFixed(1)}</button>`).join(" ");
  $("multiplier-presets").querySelectorAll("[data-mult]").forEach((b) =>
    b.addEventListener("click", () => { S.multiplier = parseFloat(b.dataset.mult); syncEditorInputs(); refreshPricing(); }));
  $("shipping-presets").innerHTML = [68, 72, 78].map((v) =>
    `<button type="button" class="preset-btn${Math.abs(S.domesticShipping - v) < 0.1 ? " active" : ""}" data-ship="${v}">${v} 元</button>`).join(" ");
  $("shipping-presets").querySelectorAll("[data-ship]").forEach((b) =>
    b.addEventListener("click", () => { S.domesticShipping = parseFloat(b.dataset.ship); syncEditorInputs(); refreshPricing(); }));
}

function syncEditorInputs() {
  $("url-input").value = S.url;
  $("f-title").value = S.title;
  $("f-description").value = S.description;
  $("f-price-jpy").value = S.priceJpy;
  $("f-rate").value = S.rate.toFixed(4);
  $("f-multiplier").value = S.multiplier;
  $("f-weight").value = S.weightKg;
  $("f-forwarding").value = S.forwardingFee;
  $("f-forwarding-input").value = Math.round(S.forwardingFee);
  $("f-shipping").value = Math.round(S.domesticShipping);
  $("f-shipping-range").value = Math.min(200, Math.max(68, S.domesticShipping));
  renderPresets();
  renderEditorMeta();
}

function renderEditorMeta() {
  const chip = $("title-source");
  chip.hidden = !S.sourceLabel;
  chip.textContent = S.sourceLabel || "";
  $("image-count").textContent = `${S.imageUrls.length} 張高解析度圖片（已啟用本機快取）`;
  const banner = $("editing-banner");
  banner.hidden = !S.editingTitle;
  if (S.editingTitle) $("editing-banner-text").textContent = `✏️ 正在修改已上架商品：「${S.editingTitle}」`;
  $("url-changed-note").hidden = !urlChanged();
  $("url-changed-note").textContent = URL_CHANGED_NOTE;
  $("scraping-note").hidden = !S.scraping;
  $("scraping-note").textContent = SCRAPING_LOCK_NOTE;
  $("url-input").title = S.scraping ? SCRAPING_LOCK_NOTE : "";
  const pause = $("pause-box");
  pause.hidden = !S.scrapePaused;
  if (S.scrapePaused) $("pause-text").textContent = `⏸ ${S.scrapePaused}`;
  renderImageList();
  renderSubmitRow();
  renderButtons();
  renderMarkdownPreview();
}

function renderSubmitRow() {
  const block = S.isBusy ? BUSY_HINT
    : urlChanged() ? URL_CHANGED_NOTE.replace(/^⚠\s*/, "")
    : S.title.trim() === "" ? (hasProductData() ? "標題是空的，先填標題" : NO_PRODUCT_HINT)
    : null;
  const dis = blockAttr(block);
  const row = $("submit-row");
  if (S.editingId && S.editingTitle) {
    row.innerHTML = /* trusted：dis 由 blockAttr 跳脫 */ `
      <button type="button" class="btn btn-relist btn-big" id="btn-relist" ${dis}>🔁 重新上架（把商店裡的草稿改回上架中）</button>
      <button type="button" class="btn btn-big" id="btn-relist-csv" ${dis} title="只更新標題、描述、廠商、類別、標籤、售價、SEO：圖片、銷售管道、庫存、重量、運送等設定都不動；空白欄位不帶；匯入後是草稿">📥 匯出覆寫 CSV（不動圖片）</button>`;
    $("btn-relist").addEventListener("click", relistActivate);
    $("btn-relist-csv").addEventListener("click", relistCsv);
  } else {
    row.innerHTML = `
      <button type="button" class="btn btn-primary btn-big" id="btn-create" ${dis}>🛒 確認運費並開 Shopify 新增商品頁自動填寫</button>
      <button type="button" class="btn btn-big" id="btn-csv" ${dis}>📥 匯出 CSV（備用）</button>`;
    $("btn-create").addEventListener("click", createShopify);
    $("btn-csv").addEventListener("click", exportCsv);
  }
}

function renderButtons() {
  const busy = S.isBusy;
  const translating = S.isTranslating;
  const rerendering = window.Review && window.Review.isRerendering();
  // 抓取中鎖定網址欄與商品欄位（裁示 31）
  $("url-input").disabled = S.scraping;
  $("editor-fieldset").disabled = S.scraping;
  setBlocked($("force-scrape"), !S.chromeConnected ? "Chrome 還沒連上，連上後才能強制重抓"
    // 網址檢查還沒回來或失敗時 error 是空字串：一律給原因，不能讓按鈕變成可按（審查 P7k r1 問題 1）
    : busy ? BUSY_HINT : !S.urlCheck.ok ? (S.urlCheck.error || "網址檢查中，稍後再按") : null);
  $("force-scrape").title = S.urlCheck.ok ? "" : S.urlCheck.error;

  const blocked = productBlockReason();
  const canTranslate = !busy && !translating && !rerendering && !blocked;
  const btns = S.translateBtns;
  const textBtn = $("btn-translate-text");
  const imgBtn = $("btn-translate-images");
  if (btns) {
    textBtn.textContent = btns.text_look.label;
    textBtn.style.background = `rgb(${btns.text_look.rgb.join(",")})`;
    imgBtn.textContent = btns.image_look.label;
    imgBtn.style.background = `rgb(${btns.image_look.rgb.join(",")})`;
  }
  const translateBlock = busy ? BUSY_HINT
    : translating ? ((btns && btns.running_hint) || "翻譯中，完成後再按")
    : rerendering ? "重畫圖片中，完成後再按"
    : blocked;
  setBlocked(textBtn, canTranslate ? null : translateBlock);
  setBlocked(imgBtn, !canTranslate ? translateBlock : S.imageUrls.length === 0 ? "這件商品沒有圖片" : null);
  const reviewBtn = $("btn-goto-review");
  reviewBtn.style.background = `rgb(${S.reviewRgb.join(",")})`;
  reviewBtn.style.color = "#fff";
  setBlocked(reviewBtn, blocked);
  const lockHint = blocked || (btns ? btns.running_hint : null);
  // 不能按的原因已顯示在 X／Threads 按鍵旁邊，這裡只顯示「另一顆翻譯中」，
  // 免得同一句話出現三次（舊版鎖定原因只放 hover 提示）
  $("translate-lock-hint").textContent = (btns && btns.running_hint) || "";
  textBtn.title = lockHint || "";
  imgBtn.title = lockHint || "";
  reviewBtn.title = blocked || "";

  const gateOk = !blocked && S.gate && S.gate.ok;
  const gateReason = blocked || (S.gate && !S.gate.ok ? S.gate.reason : "");
  for (const [btnId, reasonId] of [["btn-xpost", "x-gate-reason"], ["btn-threads", "threads-gate-reason"]]) {
    const btn = $(btnId);
    if (!btn.dataset.defaultTitle) btn.dataset.defaultTitle = btn.title;
    setBlocked(btn, gateReason || (!gateOk ? "發文條件還在檢查，稍後再按" : busy ? BUSY_HINT : translating ? "翻譯中，完成後再按" : null));
    const el = $(reasonId);
    el.textContent = gateReason ? `⛔ ${gateReason.split("\n")[0]}` : "";
    btn.title = gateReason || btn.dataset.defaultTitle;
  }
  renderChrome();
}

/* 翻譯按鍵三態（Rust 讀 DB 計算） */
let translateBtnsSeq = 0;
async function refreshTranslateButtons() {
  const seq = ++translateBtnsSeq;
  try {
    const v = await invoke("translate_buttons", {
      url: S.url.trim(), imageUrls: S.imageUrls, running: S.translatingJob,
    });
    if (seq !== translateBtnsSeq) return;
    S.translateBtns = v;
  } catch (_) { /* 讀不到就維持舊外觀 */ }
  renderButtons();
}

/* X／Threads 啟用條件（Rust 端快取，狀態列文字有變才重查） */
let gateSeq = 0;
async function refreshGate() {
  if (productBlockReason()) { renderButtons(); return; }
  const seq = ++gateSeq;
  try {
    const v = await invoke("post_gate", {
      url: S.url.trim(), imageUrls: S.imageUrls, statusText: S.statusText,
    });
    if (seq !== gateSeq) return;
    S.gate = v;
  } catch (_) { /* 維持舊結果 */ }
  renderButtons();
}

async function refreshUrlCheck() {
  try {
    S.urlCheck = await invoke("check_url", { url: S.url.trim() });
  } catch (_) { S.urlCheck = { ok: false, error: "" }; }
  renderButtons();
}

/* 貼上網址就判別來源站，標籤顯示在標題左邊（amazon.co.jp／rakuten.co.jp／biccamera.com） */
let sourceLabelSeq = 0;
async function refreshSourceLabel() {
  const seq = ++sourceLabelSeq;
  const label = (await invoke("source_site", { url: S.url.trim() }).catch(() => null)) || null;
  if (seq !== sourceLabelSeq) return;
  S.sourceLabel = label;
  renderEditorMeta();
}

/* 售價與 61 欄（Rust 計算） */
let pricingSeq = 0;
async function refreshPricing() {
  const seq = ++pricingSeq;
  try {
    const p = await invoke("pricing", {
      priceJpy: S.priceJpy, rate: S.rate, multiplier: S.multiplier,
      weightKg: S.weightKg, forwardingFeeTwd: S.forwardingFee,
      domesticShippingTwd: S.domesticShipping,
    });
    if (seq !== pricingSeq) return;
    S.totalTwd = p.total_twd;
    $("price-jpy-hint").textContent = `折合台幣約 ${p.jpy_twd.toFixed(1)} TWD`;
    $("rate-hint").textContent = `1 JPY = ${S.rate.toFixed(4)} TWD`;
    $("multiplier-hint").textContent =
      `¥${S.priceJpy.toFixed(0)} × ${S.rate.toFixed(4)} × ${S.multiplier} = ${p.base_twd.toFixed(1)} TWD`;
    $("weight-hint").textContent = `海運 170/kg = ${p.sea_freight_twd.toFixed(1)} TWD`;
    $("forwarding-hint").textContent = `目前設定：${S.forwardingFee.toFixed(0)} TWD（可拖動或直接輸入）`;
    $("shipping-hint").textContent = `目前選擇：${S.domesticShipping.toFixed(0)} TWD`;
    $("price-total").textContent = `NT$ ${p.total_twd.toFixed(0)}`;
  } catch (_) { /* 忽略 */ }
  refreshFields61();
}

let fieldsSeq = 0;
async function refreshFields61() {
  const seq = ++fieldsSeq;
  try {
    const v = await invoke("fields61", {
      title: S.title, description: S.description, totalTwd: S.totalTwd,
      weightKg: S.weightKg, imageUrls: S.imageUrls, amazonUrl: S.url,
      overrides: S.overrides, listedId: S.editingId,
    });
    if (seq !== fieldsSeq) return;
    S.fields61 = v;
    renderFields61();
  } catch (_) { /* 忽略 */ }
  refreshShopOpener();
}

/* 裁示 73：描述預覽卡最上面提示寫入 Shopify 時會先加的開場白（拿掉問句由後端做） */
let shopOpenerSeq = 0;
async function refreshShopOpener() {
  const seq = ++shopOpenerSeq;
  const el = $("shop-opener-hint");
  let v = null;
  if (S.url) {
    try { v = await invoke("opener_shop_preview", { url: S.url }); } catch (e) { v = { ok: false, error: String(e) }; }
  }
  if (seq !== shopOpenerSeq) return;
  // 和 CSV（contains_key）、網頁填寫（override_of 有鍵就走覆寫）同一個判斷；空白已在存的時候拿掉（P53）
  const overridden = Object.prototype.hasOwnProperty.call(S.overrides, OVERRIDE_BODY_INDEX);
  let msg = "";
  if (v && !v.ok) msg = `⚠️ ${v.error}`;
  else if (v && v.text && overridden) msg = "🗣 產品描述已手動覆寫，不會加開場白";
  else if (v && v.text) {
    msg = `🗣 寫入 Shopify 時，描述最上面會先加開場白：『${v.text}』（要改請到 X／Threads 預覽）`;
    if (v.stale) msg += "　⚠ 特色或規格改過，可到預覽按『🔄 重寫開場白』";
  }
  el.textContent = msg;
  el.hidden = msg === "";
}

/* SEO 字數提示（#44 n/60、#45 n/160，超標標色不擋存檔） */
function charHint(r) {
  const limit = r.index === 44 ? 60 : r.index === 45 ? 160 : 0;
  if (!limit) return "";
  const n = [...r.value].length;
  return ` <span class="${n > limit ? "char-over" : "char-hint"}">${n}/${limit}</span>`;
}

// 上架欄位 T6：#08 Published、#09 Status 固定（建立一律草稿、CSV 一律 draft／FALSE），不給改
const LOCKED_INDEXES = [8, 9];
const LOCKED_HINT = "一律建立／匯出成草稿；確認無誤後到 Shopify 後台改成上架中";
function field61Attrs(r) {
  if (r.index === CATEGORY_INDEX) return `readonly title="類別只能用下面的搜尋或建議選" placeholder="（用下面的搜尋或建議選類別）"`;
  if (LOCKED_INDEXES.includes(r.index)) return `readonly title="${LOCKED_HINT}"`;
  return `placeholder="（留空，點擊可輸入自訂內容）"`;
}
function field61State(r) {
  if (LOCKED_INDEXES.includes(r.index)) return `<span class="state-locked" title="${LOCKED_HINT}">固定</span>`;
  if (r.is_overridden) return `<span class="state-overridden">已自訂</span> <button type="button" class="btn btn-ghost btn-sm" data-restore="${r.index}">還原</button>`;
  return r.value === "" ? `<span class="state-auto">留空</span>` : `<span class="state-custom">自動帶入</span>`;
}
function renderFields61() {
  const data = S.fields61;
  if (!data) return;
  const overridden = Object.keys(S.overrides).length;
  $("fields61-title").textContent =
    `📋 Shopify 商品完整 ${data.rows.length} 欄位預填 / 編輯總覽（已賦值 ${data.populated} 欄 / 已自訂 ${overridden} 欄）`;
  $("fields61-restore-all").hidden = overridden === 0;
  // P2：#05 類別留空時也要顯示（選擇器在這一列）
  const rows = data.rows.filter((r) => !S.showOnlyFilled || r.value !== "" || r.index === CATEGORY_INDEX);
  $("fields61-body").innerHTML = rows.map((r) => {
    const state = field61State(r);
    return `<tr>
      <td class="col-idx">${String(r.index).padStart(2, "0")}</td>
      <td class="col-group">${esc(r.group)}</td>
      <td class="col-name">${esc(r.field_name)}</td>
      <td><input type="text" class="input field61-input" data-index="${r.index}" value="${esc(r.value)}" ${field61Attrs(r)}>${charHint(r)}${r.index === VENDOR_INDEX ? vendorExtras(data, r) : ""}${r.index === CATEGORY_INDEX ? categoryExtras(data) : ""}</td>
      <td class="col-state">${state}</td>
    </tr>`;
  }).join("");
  $("fields61-body").querySelectorAll(".field61-input").forEach((input) => {
    input.addEventListener("input", () => {
      const idx = Number(input.dataset.index);
      const limit = idx === 44 ? 60 : idx === 45 ? 160 : 0;
      if (!limit) return;
      const hint = input.parentElement.querySelector(".char-hint, .char-over");
      if (!hint) return;
      const n = [...input.value].length;
      hint.textContent = `${n}/${limit}`;
      hint.className = n > limit ? "char-over" : "char-hint";
    });
    input.addEventListener("change", () => {
      const idx = Number(input.dataset.index);
      const row = S.fields61.rows.find((r) => r.index === idx);
      if (!row) return;
      // P53（P52 r1 質詢 2，使用者 12-23 同意）：#03 描述只填空白＝還原為自動帶入值，不存成覆寫
      // （否則 CSV／網頁填寫會用空白當描述、商品頁變空的；其他欄位清空可能是刻意的，照舊存）
      const blankBody = idx === OVERRIDE_BODY_INDEX && input.value.trim() === "";
      if (input.value === row.default_value || blankBody) delete S.overrides[idx];
      else S.overrides[idx] = input.value;
      refreshFields61();
    });
  });
  $("fields61-body").querySelectorAll("[data-restore]").forEach((b) =>
    b.addEventListener("click", () => { delete S.overrides[Number(b.dataset.restore)]; refreshFields61(); }));
  $("fields61-body").querySelectorAll("[data-vendor-choice]").forEach((b) =>
    b.addEventListener("click", () => {
      const row = S.fields61.rows.find((r) => r.index === VENDOR_INDEX);
      const v = b.dataset.vendorChoice;
      if (row && v === row.default_value) delete S.overrides[VENDOR_INDEX];
      else S.overrides[VENDOR_INDEX] = v;
      refreshFields61();
    }));
  // 「確認廠商」：漢字假名混合的預填值，使用者確認後存成手動值才放行（值和預設一樣也要存）
  $("fields61-body").querySelectorAll("[data-vendor-confirm]").forEach((b) =>
    b.addEventListener("click", () => { S.overrides[VENDOR_INDEX] = b.dataset.vendorConfirm; refreshFields61(); }));
  bindCategory($("fields61-body"));
}

/* P1：#04 廠商——選項（品牌／品牌英文／製造商）、套用規則、擋下與提醒（後端同一份規則，建立／匯出 CSV 時照此擋下） */
const VENDOR_INDEX = 4;
function vendorExtras(data, r) {
  const info = data.vendor || {};
  const v = r.value.trim();
  const button = (attr, value, text, on) =>
    `<button type="button" class="btn btn-sm ${on ? "btn-primary" : "btn-ghost"}" ${attr}="${esc(value)}">${esc(text)}</button>`;
  const choices = (info.choices || []).map((c) => button("data-vendor-choice", c.value, `${c.label}：${c.value}`, c.value === v));
  if (info.suggest) choices.push(button("data-vendor-choice", info.suggest, `套用品牌：${info.suggest}`, false));
  if (info.needs_confirm && v) choices.push(button("data-vendor-confirm", v, `確認廠商：${v}`, false));
  const lines = [
    ...(info.blocks || []).map((t) => `<div class="vendor-warn">⛔ ${esc(t)}（建立／匯出 CSV 時會擋下）</div>`),
    ...(info.warnings || []).map((t) => `<div class="vendor-note">⚠ ${esc(t)}</div>`),
  ];
  const rule = info.rule && !r.is_overridden ? `<div class="vendor-note">自動帶入依據：規則 ${esc(info.rule)}</div>` : "";
  return (choices.length ? `<div class="vendor-choices">${choices.join(" ")}</div>` : "") + lines.join("") + rule;
}

/* 圖片清單 */
function renderImageList() {
  const wrap = $("image-list-wrap");
  if (S.imageUrls.length === 0 && S.originalImageUrls.length === 0) {
    wrap.hidden = true;
    return;
  }
  wrap.hidden = false;
  const removed = Math.max(0, S.originalImageUrls.length - S.imageUrls.length);
  $("image-list-label").textContent = removed > 0
    ? `🖼 全部抓取圖片清單（上傳 ${S.imageUrls.length} 張，已移除 ${removed} 張）：`
    : `🖼 全部抓取圖片清單（共 ${S.imageUrls.length} 張）：`;
  $("restore-images").hidden = removed === 0;
  $("image-list").innerHTML = S.imageUrls.map((url, i) => `
    <div class="image-row">
      <img src="${esc(url)}" alt="圖 ${i + 1}" loading="lazy">
      <span class="img-idx">圖 ${String(i + 1).padStart(2, "0")}</span>
      <button type="button" class="btn btn-danger-outline btn-sm" data-remove-img="${i}">🗑 移除這張</button>
      <span class="img-url">${esc(url)}</span>
    </div>`).join("");
  $("image-list").querySelectorAll("[data-remove-img]").forEach((b) =>
    b.addEventListener("click", () => {
      S.imageUrls.splice(Number(b.dataset.removeImg), 1);
      renderEditorMeta();
      refreshPricing();
      refreshTranslateButtons();
      refreshGate();
    }));
}

/* Markdown 預覽（與舊版 render_markdown_preview 相同的簡化渲染） */
function mdInline(text) {
  return esc(text).replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>");
}
function renderMarkdown(md) {
  const lines = String(md || "").split("\n");
  let html = "";
  let inList = false;
  for (const raw of lines) {
    const line = raw.trim();
    const bullet = line.startsWith("- ") ? line.slice(2)
      : line.startsWith("* ") ? line.slice(2)
      : line.startsWith("・") ? line.slice(1) : null;
    if (bullet !== null) {
      if (!inList) { html += "<ul>"; inList = true; }
      html += `<li>${mdInline(bullet.trim())}</li>`;
      continue;
    }
    if (inList) { html += "</ul>"; inList = false; }
    if (!line) continue;
    if (line.startsWith("### ")) html += `<h3>${mdInline(line.slice(4).trim())}</h3>`;
    else if (line.startsWith("## ")) html += `<h2>${mdInline(line.slice(3).trim())}</h2>`;
    else if (line.startsWith("# ")) html += `<h2>${mdInline(line.slice(2).trim())}</h2>`;
    else if (line === "---" || line === "***") html += "<hr>";
    else if (raw.startsWith("  ")) html += `<p class="cont">${mdInline(line)}</p>`;
    else html += `<p>${mdInline(line)}</p>`;
  }
  if (inList) html += "</ul>";
  return html;
}
function renderMarkdownPreview() {
  const el = $("md-preview");
  if (!S.description.trim()) {
    el.innerHTML = `<p class="md-empty">（尚無產品描述內容，抓取商品或在上方輸入 Markdown 後會即時排版顯示）</p>`;
  } else {
    el.innerHTML = renderMarkdown(S.description);
  }
}

/* ── 編輯器欄位事件 ─────────────────────────────────── */
$("f-title").addEventListener("input", (e) => { S.title = e.target.value; renderSubmitRow(); renderButtons(); refreshFields61(); });
$("f-description").addEventListener("input", (e) => {
  S.description = e.target.value;
  renderMarkdownPreview();
  refreshFields61();
});
function bindNumber(id, apply) {
  $(id).addEventListener("input", (e) => {
    const v = parseFloat(e.target.value);
    if (Number.isFinite(v)) apply(v);
    refreshPricing();
  });
}
bindNumber("f-price-jpy", (v) => { S.priceJpy = v; });
bindNumber("f-rate", (v) => { if (v > 0) S.rate = v; });
bindNumber("f-multiplier", (v) => { if (v >= 0) { S.multiplier = v; renderPresets(); } });
bindNumber("f-weight", (v) => { S.weightKg = v; });
bindNumber("f-forwarding", (v) => { S.forwardingFee = v; $("f-forwarding-input").value = Math.round(v); });
bindNumber("f-forwarding-input", (v) => { if (v >= 0) { S.forwardingFee = v; $("f-forwarding").value = v; } });
bindNumber("f-shipping", (v) => {
  if (v >= 0) {
    S.domesticShipping = v;
    $("f-shipping-range").value = Math.min(200, Math.max(68, v));
    renderPresets();
  }
});
$("f-shipping-range").addEventListener("input", (e) => {
  S.domesticShipping = parseFloat(e.target.value) || 0;
  $("f-shipping").value = Math.round(S.domesticShipping);
  renderPresets();
  refreshPricing();
});
$("fields61-only-filled").addEventListener("change", (e) => { S.showOnlyFilled = e.target.checked; renderFields61(); });
$("fields61-restore-all").addEventListener("click", () => { S.overrides = {}; refreshFields61(); });
$("restore-images").addEventListener("click", () => {
  S.imageUrls = [...S.originalImageUrls];
  renderEditorMeta();
  refreshPricing();
  refreshTranslateButtons();
  refreshGate();
});
$("btn-rate-update").addEventListener("click", () => {
  S.rateStatus = "⏳ 正在取得最新匯率...";
  renderStatus();
  invoke("fetch_rate", { forceRefresh: true });
});
$("clear-cache").addEventListener("click", async () => {
  try {
    const v = await invoke("clear_cache");
    S.cacheCount = 0;
    S.lastLoadedFromCache = false;
    setStatus(`🧹 已清除 ${v.deleted} 筆商品抓取快取，下次將重新連線抓取。`);
  } catch (_) { /* 舊版失敗時不顯示訊息 */ }
  renderChrome();
});
$("cancel-edit").addEventListener("click", () => {
  resetEditor();
  setStatus("已切回全新商品上架模式。");
});

/* ── 抓取 ───────────────────────────────────────────── */
function triggerScrape(url, forceRefresh) {
  S.isBusy = true;
  S.scraping = true;
  S.lastAutoScrapedUrl = url;
  setStatus(forceRefresh
    ? "⏳ 正在重新讀取 Amazon 商品頁（有進度就一直等，完全沒進度滿 90 秒才暫停）..."
    : "⏳ 正在查詢本機快取 / Amazon 商品資料...");
  renderEditorMeta();
  invoke("scrape", { url, forceRefresh });
}

async function requestScrape(url, forceRefresh) {
  let check;
  try {
    check = await invoke("scrape_guard_check", {
      loaded: S.loadedSnapshot, loadedUrl: S.loadedUrl,
      now: snapshot(), currentUrl: S.url,
    });
  } catch (_) {
    triggerScrape(url, forceRefresh);
    return;
  }
  if (check.unsaved) {
    const yes = await askConfirm("有未存的修改", [
      "畫面上的商品有還沒存的修改。",
      "抓取新網址後（不論成功、暫停或失敗），這些修改都會被蓋掉或清掉。確定要抓嗎？",
    ], "放棄修改並抓取", "取消（保留我的修改）");
    if (!yes) {
      S.url = check.url_after_cancel;
      syncEditorInputs();
      setStatus("已取消抓取，你的修改保留；網址欄已改回目前這件商品的網址。");
      refreshUrlCheck();
      refreshGate();
      return;
    }
  }
  triggerScrape(url, forceRefresh);
}

$("url-input").addEventListener("input", (e) => {
  S.url = e.target.value;
  refreshUrlCheck();
  refreshSourceLabel();
  renderEditorMeta();
  refreshTranslateButtons();
  refreshGate();
  window.Post.onUrlChanged();
});
$("url-input").addEventListener("keydown", async (e) => {
  if (e.key !== "Enter" || S.isBusy) return;
  const trimmed = S.url.trim();
  const check = await invoke("check_url", { url: trimmed }).catch(() => ({ ok: true }));
  if (check.ok) requestScrape(trimmed, false);
  else setStatus(`⚠ ${check.error}`);
});
$("force-scrape").addEventListener("click", () => requestScrape(S.url.trim(), true));
$("pause-resume").addEventListener("click", () => {
  S.scrapePaused = null;
  S.isBusy = true;
  S.scraping = true;
  setStatus("⏳ 繼續等同一個 Amazon 分頁...");
  renderEditorMeta();
  invoke("scrape_resume");
});
$("pause-abandon").addEventListener("click", () => {
  S.scrapePaused = null;
  renderEditorMeta();
  invoke("scrape_abandon");
});

/* ── 翻譯 ───────────────────────────────────────────── */
$("btn-translate-text").addEventListener("click", async () => {
  const url = S.url.trim();
  // 翻譯規格 P7 裁示 2：查不到有沒有修改時當成有修改，照樣確認
  const edited = await invoke("retranslate_needs_confirm", { url }).catch(() => true);
  if (edited) {
    const yes = await askConfirm("確認重翻文字", [
      "你在「翻譯審閱」改過的文字譯文，重翻後會被新的機器譯文覆蓋。",
      "確定要重翻嗎？",
    ], "覆蓋並重翻", "取消（保留我的修改）");
    if (!yes) { setStatus("已取消重翻，你的修改保留。"); return; }
  }
  S.isTranslating = true;
  S.translatingJob = "text";
  const v = await invoke("start_retranslate", { url });
  setStatus(v.status);
  refreshTranslateButtons();
  renderButtons();
});

$("btn-translate-images").addEventListener("click", async () => {
  const url = S.url.trim();
  const allDone = S.translateBtns && S.translateBtns.images_all_done;
  if (allDone) {
    const yes = await askConfirm("確認整批重翻圖片", [
      `這 ${S.imageUrls.length} 張圖都已翻過。要整批重翻嗎？（每張約 12 秒，會用到 Claude 額度）`,
      "重翻會覆蓋你對圖片譯文的修改與「併入說明」勾選；已上傳的翻譯圖保留。",
    ], "整批重翻", "取消");
    if (!yes) { setStatus("已取消重翻圖片。"); return; }
  }
  S.isTranslating = true;
  S.translatingJob = "images";
  const v = await invoke("start_image_translate", {
    url, imageUrls: S.imageUrls, force: !!allDone, only: null,
  });
  if (v.status) setStatus(v.status);
  refreshTranslateButtons();
  renderButtons();
});

$("btn-goto-review").addEventListener("click", () => switchTab("review"));
$("btn-xpost").addEventListener("click", () => window.Post.openX());
$("btn-threads").addEventListener("click", () => window.Post.openThreads());

/* ── 建立／匯出／重新上架 ───────────────────────────── */
function nowTimestamp() {
  const d = new Date();
  const p = (n) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}
function buildProduct(id) {
  return {
    id,
    amazon_url: S.url.trim(),
    title: S.title.trim(),
    description_text: S.description,
    price_jpy: S.priceJpy,
    jpy_to_twd_rate: S.rate,
    multiplier: S.multiplier,
    weight_kg: S.weightKg,
    forwarding_fee_twd: S.forwardingFee,
    domestic_shipping_twd: S.domesticShipping,
    final_price_twd: S.totalTwd,
    image_urls: [...S.imageUrls],
    shopify_field_overrides: { ...S.overrides },
    updated_at: nowTimestamp(),
  };
}
function newProductId() {
  return String(Math.floor(Date.now() / 1000));
}
// P3（P0 決定 5）：按下立即停用「建立」與「匯出 CSV」，忙碌中再按不送第二次
function lockSubmitButtons() {
  for (const id of ["btn-create", "btn-csv"]) {
    setBlocked($(id), "已經按過，處理中，完成前不能再按");
  }
}
function createShopify() {
  if (S.isBusy) return;
  lockSubmitButtons();
  S.isBusy = true;
  const item = buildProduct(newProductId());
  S.fillProgress = null;
  setStatus(`正在開 Shopify 新增商品頁並填寫、上傳 ${item.image_urls.length} 張圖片（圖多時約 1～3 分鐘），請稍候…`);
  renderEditorMeta();
  invoke("create_shopify", { product: item });
}
function exportCsv() {
  if (S.isBusy) return;
  lockSubmitButtons();
  S.isBusy = true;
  setStatus("⏳ 正在生成 Shopify 官方標準 CSV 檔案...");
  renderEditorMeta();
  invoke("export_csv", { product: buildProduct(newProductId()) });
}
/* 上架欄位 T8：覆寫既有商品的 CSV（不含圖片欄位、不帶空白欄；先到商店核對網址代碼） */
function relistCsv() {
  S.isBusy = true;
  setStatus("⏳ 正在核對商店裡的網址代碼，再匯出覆寫 CSV（不含圖片欄位）...");
  renderEditorMeta();
  invoke("relist_shopify", { product: buildProduct(S.editingId) });
}
/* 重新上架（使用者 2026-12-17）：用網址代碼找到商店裡的草稿 → 確認 → 改回上架中；內容、圖片、價格、庫存都不動 */
async function relistActivate() {
  S.isBusy = true;
  setStatus("⏳ 正在用網址代碼到商店找這件商品...");
  renderEditorMeta();
  const done = (text) => { S.isBusy = false; setStatus(text); renderEditorMeta(); };
  try {
    const v = await invoke("relist_lookup", { product: buildProduct(S.editingId) });
    if (!v.ok) { done(v.error); return; }
    const yes = await askConfirm("確認重新上架", [
      `商店裡的名稱：${v.title}`,
      `網址代碼：${v.handle}`,
      "目前狀態：草稿",
      "按「改成上架中」後，商店裡這件商品會改回上架中；內容、圖片、價格、庫存都不動。",
    ], "改成上架中", "取消");
    if (!yes) { done("已取消重新上架，商店裡沒有改動"); return; }
    setStatus("⏳ 正在把商店裡的商品改回上架中...");
    const r = await invoke("relist_activate", { id: S.editingId, handle: v.handle, gid: v.gid });
    if (!r.ok) { done(r.error); return; }
    S.listedProducts = r.listed_products;
    S.listedSites = r.listed_sites;
    resetEditor();
    done(r.message);
    if (S.tab === "listed") renderListed();
  } catch (e) {
    done(`❌ 重新上架失敗：${e}`);
  }
}

function resetEditor() {
  S.url = "";
  S.lastAutoScrapedUrl = "";
  S.title = "";
  S.description = "";
  S.scrapedDescription = null;
  S.priceJpy = 0;
  S.multiplier = 1.3;
  S.weightKg = 0.5;
  S.forwardingFee = 500;
  S.domesticShipping = 68;
  S.imageUrls = [];
  S.originalImageUrls = [];
  S.overrides = {};
  S.lastLoadedFromCache = false;
  S.editingId = null;
  S.editingTitle = null;
  S.sourceLabel = null;
  window.Review.reset();
  forgetLoaded();
  syncEditorInputs();
  refreshPricing();
  refreshTranslateButtons();
  refreshUrlCheck();
}

function loadIntoEditor(item) {
  S.url = item.amazon_url;
  S.lastAutoScrapedUrl = item.amazon_url;
  S.title = item.title;
  S.description = item.description_text;
  S.scrapedDescription = null; // 編輯已存商品：不自動換描述
  S.priceJpy = item.price_jpy;
  S.rate = item.jpy_to_twd_rate;
  S.multiplier = item.multiplier;
  S.weightKg = item.weight_kg;
  S.forwardingFee = item.forwarding_fee_twd;
  S.domesticShipping = item.domestic_shipping_twd;
  S.imageUrls = [...item.image_urls];
  S.originalImageUrls = [...item.image_urls];
  S.overrides = { ...(item.shopify_field_overrides || {}) };
  S.lastLoadedFromCache = true;
  S.editingId = item.id;
  S.editingTitle = item.title;
  S.sourceLabel = S.listedSites[item.id] || null;
  window.Review.reset();
  rememberLoaded();
  syncEditorInputs();
  refreshPricing();
  refreshTranslateButtons();
  refreshUrlCheck();
  refreshGate();
  switchTab("editor");
  setStatus(`📝 已從資料庫載入「${item.title}」（0ms 秒開），修改後請點擊下方「重新上架」。`);
}

/* ── 已上架清單 ─────────────────────────────────────── */
$("listed-search").addEventListener("input", (e) => {
  S.listedSearch = e.target.value;
  $("listed-clear-search").hidden = !S.listedSearch;
  renderListed();
});
$("listed-clear-search").addEventListener("click", () => {
  S.listedSearch = "";
  $("listed-search").value = "";
  $("listed-clear-search").hidden = true;
  renderListed();
});
function renderListed() {
  if (S.listedProducts.length === 0) {
    $("listed-list").innerHTML =
      `<div class="listed-empty">目前尚無已上架紀錄。當你在「新增 / 編輯上架」填入 Shopify 後，商品會自動保存在 SQLite 資料庫中。</div>`;
    return;
  }
  const filter = S.listedSearch.trim().toLowerCase();
  const items = S.listedProducts.filter((p) => !filter || p.title.toLowerCase().includes(filter));
  $("listed-list").innerHTML = items.map((p) => `
    <div class="listed-card">
      ${p.image_urls.length ? `<img src="${esc(p.image_urls[0])}" alt="" loading="lazy">` : ""}
      <div class="listed-body">
        ${S.listedSites[p.id] ? `<span class="source-chip">${esc(S.listedSites[p.id])}</span>` : ""}
        <div class="listed-title">${esc(p.title)}</div>
        <div class="listed-meta">售價：NT$ ${p.final_price_twd.toFixed(0)}　|　原價：¥${p.price_jpy.toFixed(0)} × ${p.jpy_to_twd_rate.toFixed(4)} × ${p.multiplier}　|　重量：${p.weight_kg.toFixed(2)}kg　|　台灣運費：${p.domestic_shipping_twd.toFixed(0)}元</div>
        <div class="listed-meta">最後更新：${esc(p.updated_at)}</div>
      </div>
      <div class="listed-actions">
        <button type="button" class="btn btn-primary btn-sm" data-load="${esc(p.id)}">📝 載入修改 / 重新上架</button>
        <button type="button" class="btn btn-danger-outline btn-sm" data-delete="${esc(p.id)}">🗑 移除紀錄</button>
      </div>
    </div>`).join("");
  $("listed-list").querySelectorAll("[data-load]").forEach((b) =>
    b.addEventListener("click", () => {
      const item = S.listedProducts.find((p) => p.id === b.dataset.load);
      if (item) loadIntoEditor(item);
    }));
  $("listed-list").querySelectorAll("[data-delete]").forEach((b) =>
    b.addEventListener("click", async () => {
      const v = await invoke("delete_listed", { id: b.dataset.delete });
      S.listedProducts = v.listed_products;
      S.listedSites = v.listed_sites;
      renderListed();
      renderChrome();
      setStatus("已從 SQLite 資料庫移除該筆紀錄。");
    }));
}

/* ── 背景工作事件 ───────────────────────────────────── */
async function onWorkerMsg(p) {
  switch (p.type) {
    case "connected":
      S.chromeConnected = p.ok;
      setStatus(p.text);
      renderButtons();
      break;
    case "rate":
      if (p.ok) {
        S.rate = p.rate;
        $("f-rate").value = p.rate.toFixed(4);
        S.rateStatus = p.from_cache
          ? `⚡ 快取匯率：1 JPY = ${p.rate.toFixed(4)} TWD`
          : `🟢 最新即時匯率：1 JPY = ${p.rate.toFixed(4)} TWD`;
        refreshPricing();
      } else {
        S.rateStatus = `⚠️ ${p.error}（目前預設 ${S.rate.toFixed(4)}）`;
      }
      renderStatus();
      break;
    case "status":
      setStatus(p.text);
      break;
    case "fill_discarded":
      // P7l：新增商品頁按了「捨棄」，這次「建立」寫的本機已上架紀錄已刪，清單跟著更新
      S.listedProducts = p.listed_products;
      S.listedSites = p.listed_sites;
      setStatus(p.text);
      renderEditorMeta();
      if (S.tab === "listed") renderListed();
      break;
    case "scraped": {
      S.isBusy = false;
      S.scraping = false;
      S.scrapePaused = null;
      S.cacheCount = p.cache_count;
      if (p.ok) {
        // worker 接著在背景翻譯，結束時送 translated
        S.isTranslating = true;
        S.translatingJob = "text";
        window.Review.reset();
        S.sourceLabel = (await invoke("source_site", { url: S.url }).catch(() => null)) || null;
        S.title = p.product.title;
        S.scrapedTitle = p.product.title;
        S.autoTitle = "";
        S.description = p.product.description_text;
        S.scrapedDescription = p.product.description_text;
        S.priceJpy = p.product.price_jpy;
        S.weightKg = p.product.weight_kg;
        S.originalImageUrls = [...p.product.image_urls];
        S.imageUrls = [...p.product.image_urls];
        // P1：同一件商品重抓時，使用者改過的廠商（#04）不被覆蓋；換商品才清掉
        S.overrides = keptVendorOverride();
        S.editingId = null;
        S.editingTitle = null;
        rememberLoaded();
        let text;
        if (p.cached_at) {
          S.lastLoadedFromCache = true;
          text = `⚡ 命中本機快取秒開（快取時間：${p.cached_at}，共 ${S.imageUrls.length} 張圖）！若要重抓最新網頁請按「強制重抓」。`;
        } else {
          S.lastLoadedFromCache = false;
          text = `✅ 線上抓取成功並已寫入本機快取（共 ${S.imageUrls.length} 張圖片）！下次貼上同網址將 0 秒載入。`;
        }
        if (p.notes && p.notes.length) text += `　⚠️ ${p.notes.join("；")}`;
        setStatus(text);
        syncEditorInputs();
        refreshPricing();
      } else {
        clearProductData();
        setStatus(`❌ 抓取失敗：${p.error}`);
        syncEditorInputs();
        refreshPricing();
      }
      refreshTranslateButtons();
      refreshGate();
      renderChrome();
      break;
    }
    case "scrape_paused":
      S.isBusy = false;
      S.scraping = false;
      setStatus(`⚠ 抓取暫停：${p.message}`);
      S.scrapePaused = p.message;
      clearProductData();
      syncEditorInputs();
      refreshPricing();
      renderButtons();
      break;
    case "scrape_abandoned":
      S.isBusy = false;
      S.scraping = false;
      S.scrapePaused = null;
      clearProductData();
      setStatus(ABANDONED_STATUS);
      syncEditorInputs();
      refreshPricing();
      renderButtons();
      break;
    case "created":
    case "csv_exported": {
      S.isBusy = false;
      // 填完保留最後的圖片進度條；沒有張數的步驟才清掉
      if (!S.fillProgress || S.fillProgress.total === 0) S.fillProgress = null;
      if (p.ok) {
        rememberSaved(p.product);
        S.listedProducts = p.listed_products;
        S.listedSites = p.listed_sites;
        setStatus(p.message);
      } else {
        // T4 決定 2：匯出 CSV 失敗不寫「上架失敗」
        setStatus(`❌ ${p.type === "csv_exported" ? "匯出 CSV 失敗" : "上架失敗"}：${p.error}`);
      }
      renderEditorMeta();
      renderStatus();
      if (S.tab === "listed") renderListed();
      break;
    }
    case "relisted": {
      S.isBusy = false;
      if (p.ok) {
        S.listedProducts = p.listed_products;
        S.listedSites = p.listed_sites;
        S.editingId = null;
        S.editingTitle = null;
        rememberSaved(p.product);
        setStatus(p.message);
      } else {
        setStatus(`❌ 匯出覆寫 CSV 失敗：${p.error}`);
      }
      renderEditorMeta();
      if (S.tab === "listed") renderListed();
      break;
    }
    case "pending_cleanup":
      S.pendingCleanup = p.ok ? { ok: true, count: p.count } : { ok: false, error: p.error };
      renderStatus();
      break;
    case "fill_progress": {
      setStatus(`正在${p.step}`);
      // 上傳之後的步驟沒有張數：保留圖片進度條，不被蓋掉
      const keepUpload = p.total === 0 && S.fillProgress && S.fillProgress.total > 0;
      if (!keepUpload) S.fillProgress = { step: p.step, done: p.done, total: p.total };
      renderStatus();
      break;
    }
    case "translated": {
      S.isTranslating = false;
      S.translatingJob = null;
      setStatus(p.text);
      // SEO-2：翻譯標題自動帶入（標題欄還是日文原題、或上次自動帶入的值才換；使用者改過不覆蓋）
      try {
        const seo = await invoke("product_seo", { url: S.url });
        if (seo && seo.title_zh && (S.title === S.scrapedTitle || S.title === S.autoTitle)) {
          S.title = seo.title_zh;
          S.autoTitle = seo.title_zh;
          // P7d：程式自動帶入的譯名已存在資料庫（product_seo），不算使用者沒存的修改
          window.App.markTitleSaved();
          syncEditorInputs();
        }
      } catch (_) { /* 忽略，61 欄走備援 */ }
      // 使用者 2026-12-17：已送出過的譯文自動帶入產品描述（描述還是抓下來的原文才換；使用者改過不覆蓋）
      try {
        const ad = await invoke("approved_description", { url: S.url });
        if (ad && ad.ok && ad.markdown && S.description === S.scrapedDescription) {
          S.description = ad.markdown;
          syncEditorInputs();
          refreshPricing();
          window.App.markDescriptionSaved();
          setStatus(`${p.text}　✅ 已送出過的中文譯文已帶入產品描述`);
        } else if (ad && !ad.ok) {
          setStatus(`${p.text}　⚠️ 讀取已送出的譯文失敗：${ad.error}`);
        }
      } catch (e) {
        setStatus(`${p.text}　⚠️ 讀取已送出的譯文失敗：${e}`);
      }
      refreshFields61();
      refreshTranslateButtons();
      renderButtons();
      window.Review.onTranslated(p.text);
      break;
    }
    case "x_filled":
      window.Post.onXFilled(p);
      break;
    case "threads_filled":
      window.Post.onThreadsFilled(p);
      break;
    case "opener_generated":
      window.Post.onOpenerGenerated(p);
      break;
  }
}

/* ── 拖放檔案（審閱頁上傳翻譯圖；其他分頁忽略，與舊版相同） ── */
async function setupDragDrop() {
  try {
    await getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type !== "drop") return;
      const paths = event.payload.paths || [];
      if (paths.length === 0 || S.tab !== "review") return;
      window.Review.onDropFile(paths[0]);
    });
  } catch (_) { /* 拖放不可用時仍可按上傳鍵選檔 */ }
}

/* ── 啟動 ───────────────────────────────────────────── */
async function init() {
  const v = await invoke("initial_state");
  $("version-label").textContent = `v${v.version}`;
  document.title = `Shopify 自動上架系統 v${v.version}`;
  S.cacheCount = v.cache_count;
  S.listedProducts = v.listed_products;
  S.listedSites = v.listed_sites;
  S.barColors = v.bar_colors;
  S.reviewRgb = v.review_rgb;
  S.platformWindows = v.platform_windows;
  if (v.cached_rate) {
    S.rate = v.cached_rate.rate;
    S.rateStatus = `⚡ 快取匯率：1 JPY = ${v.cached_rate.rate.toFixed(4)} TWD（${v.cached_rate.ts}）`;
  }
  await listen("worker-msg", (e) => onWorkerMsg(e.payload));
  // S4 裁示 7：「已連接 Chrome」可能在開始收訊息前就送出而丟失，收訊息後再補查一次
  const link = await invoke("chrome_link_state").catch(() => null);
  if (link) onWorkerMsg(link);
  await listen("rerender-done", (e) => window.Review.onRerenderDone(e.payload));
  syncEditorInputs();
  refreshPricing();
  refreshTranslateButtons();
  refreshUrlCheck();
  renderStatus();
  renderChrome();
  setupDragDrop();
  trackTopbarHeight();
}

/* P7c 裁示 10：狀態列固定在頂端分頁列正下方；分頁列會因視窗寬度換行，高度用量的 */
function trackTopbarHeight() {
  const bar = document.querySelector(".topbar");
  if (!bar) return;
  const set = () => document.documentElement.style.setProperty("--topbar-h", `${bar.offsetHeight}px`);
  set();
  new ResizeObserver(set).observe(bar);
}

window.App = {
  S, $, esc, invoke, convertFileSrc, askConfirm, setStatus,
  switchTab, renderButtons, refreshTranslateButtons, refreshGate,
  productBlockReason, urlChanged, normalizeAmazonUrl, renderMarkdown, mdInline,
  syncEditorInputs, refreshPricing, refreshShopOpener,
  markDescriptionSaved() {
    if (S.loadedSnapshot) S.loadedSnapshot.description = S.description;
  },
  markTitleSaved() {
    if (S.loadedSnapshot) S.loadedSnapshot.title = S.title;
  },
};
init();
