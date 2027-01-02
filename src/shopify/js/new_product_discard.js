// 捨棄留在原頁：讀新增商品頁的標題欄與儲存列（只讀，不改頁面、不點任何東西）。
// 呼叫方式：`(<本檔內容>)(null)`；回傳 JSON 字串 { title: true|false|null, bar: true|false }。
//   title：標題欄有沒有字；找不到標題欄 → null（不拿來判斷）
//   bar：頂端「未儲存的商品｜捨棄｜儲存」列在不在畫面上。
//        2027-01-01 實測：按捨棄後網址仍是 /products/new、標題清空，捨棄鈕還在 DOM 但移到畫面外（y=-34），
//        所以看按鈕位置，不看存不存在；列上文字會變（「未儲存的商品」），不看文字。
//   不看媒體區（S2b r2 必改 1）。
() => {
  const host = document.querySelector('s-internal-text-field[name="title"]');
  const input =
    (host && host.shadowRoot
      ? host.shadowRoot.querySelector('input[name="title"]')
      : null) || document.querySelector('input[name="title"]');
  const discard = [...document.querySelectorAll("button")].filter(
    (b) =>
      /ButtonDiscard/.test(String(b.className)) ||
      /^(捨棄|Discard)$/.test(b.textContent.trim()),
  );
  const onScreen = discard.some((b) => {
    const r = b.getBoundingClientRect();
    return (
      r.width > 0 && r.height > 0 && r.bottom > 0 && r.top < window.innerHeight
    );
  });
  return JSON.stringify({
    title: input ? input.value.trim() !== "" : null,
    bar: onScreen,
  });
};
