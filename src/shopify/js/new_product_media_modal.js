// web-fill：2026-12-17 版面的「選取檔案」視窗（媒體區沒有 file input，要先開這個視窗）。
// 呼叫方式：`(<本檔內容>)({ action, ids })`；回傳 JSON 字串 { ok, detail }。
//   action "open"：點「上傳圖片、影片或 3D 模型」開視窗（實測不會開 Windows 檔案對話框），等檔案 input 出現
//   action "pick"：上傳完的檔案會自動勾選，但順序照上傳完成先後；商品圖順序＝勾選順序（實測），
//                  所以先全部取消勾選，再照 ids 的順序逐一勾選，最後按視窗的「完成」（只關視窗、把圖放進媒體區，
//                  不是商品的儲存）。勾選框 s-internal-checkbox 的 id 就是檔案 ID（gid://shopify/MediaImage/…）。
async ({ action, ids }) => {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const dialog = () =>
    document.querySelector('[aria-label="檔案選擇器互動視窗"]');
  const input = () => {
    const d = dialog();
    return d
      ? d.querySelector('.Polaris-Modal-Section input[type="file"]')
      : null;
  };
  const waitFor = async (fn, ms) => {
    const end = Date.now() + ms;
    for (;;) {
      const v = fn();
      if (v || Date.now() > end) return v;
      await sleep(250);
    }
  };
  const done = (ok, detail) => JSON.stringify({ ok, detail });

  if (action === "open") {
    if (input()) return done(true, "視窗已開");
    const btn = document.querySelector(
      'button[aria-label="上傳圖片、影片或 3D 模型"]',
    );
    if (!btn) return done(false, "找不到「上傳圖片、影片或 3D 模型」按鈕");
    btn.click();
    return (await waitFor(input, 10000))
      ? done(true, "視窗已開")
      : done(false, "點了上傳按鈕，但「選取檔案」視窗的檔案欄位沒有出現");
  }

  const grid = await waitFor(() => {
    const d = dialog();
    return d && d.querySelector('ul[aria-label="可選取檔案的網格"]');
  }, 10000);
  if (!grid) return done(false, "找不到「選取檔案」視窗的檔案格子");
  // 視窗重畫時格子可能整個換掉：每次都重新找
  const currentGrid = () => {
    const d = dialog();
    return (d && d.querySelector('ul[aria-label="可選取檔案的網格"]')) || grid;
  };
  const boxOf = (host) =>
    host && host.shadowRoot
      ? host.shadowRoot.querySelector('input[type="checkbox"]')
      : null;
  const hostOf = (id) =>
    [...currentGrid().querySelectorAll("s-internal-checkbox")].find(
      (h) => h.id === id,
    );
  for (const id of ids) {
    if (!(await waitFor(() => boxOf(hostOf(id)), 15000))) {
      return done(false, "視窗裡找不到剛上傳的檔案 " + id);
    }
  }
  // 實機（12-17）：上傳一完成就勾，視窗還在重畫，勾選會被蓋掉；先等畫面穩定，勾不上就重試
  await sleep(1500);
  const checkedHosts = () =>
    [...currentGrid().querySelectorAll("s-internal-checkbox")].filter(
      (h) => boxOf(h) && boxOf(h).checked,
    );
  for (let round = 0; round < 3 && checkedHosts().length > 0; round++) {
    for (const host of checkedHosts()) {
      boxOf(host).click();
      await sleep(150);
    }
    await sleep(500);
  }
  if (checkedHosts().length > 0)
    return done(false, "無法取消視窗裡自動勾選的檔案");
  for (const id of ids) {
    let ok = false;
    for (let attempt = 0; attempt < 3 && !ok; attempt++) {
      if (!boxOf(hostOf(id)).checked) boxOf(hostOf(id)).click();
      ok = await waitFor(
        () => boxOf(hostOf(id)) && boxOf(hostOf(id)).checked,
        2000,
      );
    }
    if (!ok) return done(false, "勾選檔案 " + id + " 沒有成功（試了 3 次）");
  }
  await sleep(500);
  const checked = checkedHosts().length;
  if (checked !== ids.length)
    return done(false, "勾選了 " + checked + " 個，預期 " + ids.length + " 個");
  // 「完成」在視窗外框的頁尾，不在「檔案選擇器互動視窗」內容區裡
  const frame =
    dialog().closest(".Polaris-Modal-Dialog__Modal") ||
    dialog().closest('[role="dialog"]') ||
    document;
  const ok = [...frame.querySelectorAll("button")].find(
    (b) => (b.textContent || "").trim() === "完成" && !b.disabled,
  );
  if (!ok) return done(false, "找不到可按的「完成」按鈕");
  ok.click();
  return (await waitFor(() => !dialog(), 10000))
    ? done(true, "已依順序勾選 " + ids.length + " 張並按完成")
    : done(false, "按了「完成」但視窗沒有關閉");
};
