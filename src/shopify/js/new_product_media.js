// web-fill S2：讀取新增商品頁媒體區目前的圖片（只讀，不改頁面）。
// 呼叫方式：`(<本檔內容>)(null)`；回傳 JSON 字串 { tiles: [{src,x,y,w,h}...], previews: n }。
//   tiles：已上傳完成、網址在 cdn.shopify.com/s/files/ 的圖與它在畫面上的位置大小；
//          排順序、排除「+N」疊放縮圖由 Rust 端（media_order.rs）處理，才能單元測試
//   previews：還在上傳中的本機預覽圖（data:／blob:）張數
// 依 S2 實驗：上傳中先顯示 data: 預覽，完成後換成 cdn.shopify.com 網址；
// 寬度 60px 以下的是介面小圖示，不計入。
(_unused) => {
  const deep = (root, sel) => {
    let out = [...root.querySelectorAll(sel)];
    for (const el of root.querySelectorAll("*")) {
      if (el.shadowRoot) out = out.concat(deep(el.shadowRoot, sel));
    }
    return out;
  };
  const media = deep(document, "img")
    .map((img) => ({
      src: img.currentSrc || img.src,
      rect: img.getBoundingClientRect(),
    }))
    .filter((m) => m.rect.width >= 60 && m.rect.height >= 60);
  const tiles = media
    .filter((m) => m.src.includes("cdn.shopify.com/s/files/"))
    .map((m) => ({
      src: m.src,
      x: m.rect.x,
      y: m.rect.y,
      w: m.rect.width,
      h: m.rect.height,
    }));
  const previews = media.filter(
    (m) => m.src.startsWith("data:image") || m.src.startsWith("blob:"),
  ).length;
  return JSON.stringify({ tiles, previews });
};
