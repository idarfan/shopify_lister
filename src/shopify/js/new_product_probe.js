// web-fill S1：新增商品頁狀態偵測（只讀，不改頁面）。
// 呼叫方式：`(<本檔內容>)(expectedUrl)`（新增商品頁網址，不含查詢字串），回傳 JSON 字串 { state, href, detail }。
// state：
//   "login"      被導到登入頁（accounts.shopify.com 或 admin.shopify.com/login）
//   "unexpected" 被導到登入頁以外的其他頁面
//   "loading" 還在載入（about:blank、欄位或描述編輯器尚未就緒）
//   "ready"   標題 input 存在、描述編輯器（contenteditable DIV）存在
// 就緒條件依 docs/shopify-new-product-dom.md「填值前的就緒判斷」。
// 2026-12-11 變更：Shopify 已移除舊的富文字編輯器（頁面無 iframe、舊的描述 textarea 已消失）。新描述編輯器是
// <div id="product-description-<動態後綴>" contenteditable role="textbox">，ID 後綴仍由 React 動態產生
//（實測 -rn；不得寫死完整 ID，只能用 id 前綴 product-description- 找，也不得寫死雜湊 class）。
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
  const host = document.querySelector('s-internal-text-field[name="title"]');
  const title =
    host && host.shadowRoot
      ? host.shadowRoot.querySelector('input[name="title"]')
      : null;
  // 描述編輯器：2026-12-11 起是 contenteditable DIV，不再是舊的 iframe 編輯器。
  // ID 後綴動態產生，只用前綴找；class 是雜湊值，不得用來定位。
  const editor =
    document.querySelector(
      'div[id^="product-description-"][contenteditable="true"]',
    ) ||
    document.querySelector('div[role="textbox"][contenteditable="true"]');
  const parts = {
    title: !!title,
    editor: !!editor,
    contenteditable: !!(editor && editor.isContentEditable),
  };
  const ready = parts.title && parts.editor && parts.contenteditable;
  return JSON.stringify({
    state: ready ? "ready" : "loading",
    href,
    detail: JSON.stringify(parts),
  });
};
