// web-fill S1：新增商品頁狀態偵測（只讀，不改頁面）。
// 呼叫方式：`(<本檔內容>)(expectedUrl)`（新增商品頁網址，不含查詢字串），回傳 JSON 字串 { state, href, detail }。
// state：
//   "login"      被導到登入頁（accounts.shopify.com 或 admin.shopify.com/login）
//   "unexpected" 被導到登入頁以外的其他頁面
//   "loading" 還在載入（about:blank、欄位或描述編輯器尚未就緒）
//   "ready"   標題 input 存在、描述編輯器就緒（兩種版面任一）
// 就緒條件依 docs/shopify-new-product-dom.md「填值前的就緒判斷」。
// Shopify 會來回換版面，兩種都要認得（detail 的 layout 記錄這次是哪一種）：
// - contenteditable（2026-12-11 實測）：標題在 s-internal-text-field 的 shadow root 裡；描述是
//   <div id="product-description-<動態後綴>" contenteditable role="textbox">。
// - tinymce（2026-12-17 實測，TinyMCE 6.8.6）：標題是一般 input[name="title"]；描述是 TinyMCE，
//   編輯器 ID 從 textarea[name="descriptionHtml"] 讀（實測 -rk），iframe「<ID>_ifr」裡有 body#tinymce。
// ID 後綴由 React 動態產生，不得寫死完整 ID，也不得寫死雜湊 class。
(expectedUrl) => {
  const href = location.href;
  if (location.protocol === "about:" || location.href === "") {
    return JSON.stringify({ state: "loading", href, detail: "about:blank" });
  }
  if (location.hostname === "accounts.shopify.com") {
    return JSON.stringify({
      state: "login",
      href,
      detail: "accounts.shopify.com",
    });
  }
  // admin.shopify.com/login?errorHint=no_cookie_session（S1 實測）也是登入頁
  if (
    location.hostname === "admin.shopify.com" &&
    /^\/login(\/|$)/.test(location.pathname)
  ) {
    return JSON.stringify({ state: "login", href, detail: "admin login" });
  }
  // 其他頁面（例如商店網址錯、權限不足被導走）：與未登入分開回報（S1 質詢 3）
  if (location.origin + location.pathname.replace(/\/$/, "") !== expectedUrl) {
    return JSON.stringify({
      state: "unexpected",
      href,
      detail: "unexpected location",
    });
  }
  // 標題：shadow root 裡的（contenteditable 版面）或一般 input（tinymce 版面）
  const host = document.querySelector('s-internal-text-field[name="title"]');
  const title =
    (host && host.shadowRoot
      ? host.shadowRoot.querySelector('input[name="title"]')
      : null) || document.querySelector('input[name="title"]');
  // 描述（contenteditable 版面）：ID 後綴動態產生，只用前綴找
  const editor =
    document.querySelector(
      'div[id^="product-description-"][contenteditable="true"]',
    ) ||
    document.querySelector('div[role="textbox"][contenteditable="true"]');
  // 描述（tinymce 版面）：編輯器已初始化，且 iframe 裡的 body#tinymce 已出現
  const ta = document.querySelector('textarea[name="descriptionHtml"]');
  const tm = window.tinymce;
  const ed = ta && ta.id && tm && typeof tm.get === "function" ? tm.get(ta.id) : null;
  const frame = ta && ta.id ? document.getElementById(ta.id + "_ifr") : null;
  let body = null;
  try {
    body =
      frame && frame.contentDocument
        ? frame.contentDocument.querySelector("body#tinymce")
        : null;
  } catch (e) {
    body = null;
  }
  const tinyReady = !!(ed && ed.initialized && body);
  const editableReady = !!(editor && editor.isContentEditable);
  const parts = {
    layout: tinyReady ? "tinymce" : editableReady ? "contenteditable" : "unknown",
    title: !!title,
    editor: !!editor,
    contenteditable: editableReady,
    tinymce: !!ed,
    initialized: !!(ed && ed.initialized),
    body: !!body,
  };
  const ready = parts.title && (tinyReady || editableReady);
  return JSON.stringify({
    state: ready ? "ready" : "loading",
    href,
    detail: JSON.stringify(parts),
  });
};
