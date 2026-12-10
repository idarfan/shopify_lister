// web-fill S1：新增商品頁狀態偵測（只讀，不改頁面）。
// 呼叫方式：`(<本檔內容>)(expectedUrl)`（新增商品頁網址，不含查詢字串），回傳 JSON 字串 { state, href, detail }。
// state：
//   "login"      被導到登入頁（accounts.shopify.com 或 admin.shopify.com/login）
//   "unexpected" 被導到登入頁以外的其他頁面
//   "loading" 還在載入（about:blank、欄位或 TinyMCE 尚未就緒）
//   "ready"   標題 input 存在、TinyMCE 已初始化、iframe body#tinymce 存在
// 就緒條件依 docs/shopify-new-product-dom.md「填值前的就緒判斷」。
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
  // 描述編輯器 ID 由 React 動態產生（實測後綴 -ro／-rn 都出現過），
  // 從固定 name 的 textarea 讀當下 ID，不寫死
  const ta = document.querySelector('textarea[name="descriptionHtml"]');
  const edId = ta && ta.id ? ta.id : null;
  const tm = window.tinymce;
  const ed = edId && tm && typeof tm.get === "function" ? tm.get(edId) : null;
  const frame = edId ? document.getElementById(edId + "_ifr") : null;
  let body = null;
  try {
    body =
      frame && frame.contentDocument
        ? frame.contentDocument.querySelector("body#tinymce")
        : null;
  } catch (e) {
    body = null;
  }
  const parts = {
    title: !!title,
    editor: !!ed,
    initialized: !!(ed && ed.initialized),
    body: !!body,
  };
  const ready = parts.title && parts.initialized && parts.body;
  return JSON.stringify({
    state: ready ? "ready" : "loading",
    href,
    detail: JSON.stringify(parts),
  });
};
