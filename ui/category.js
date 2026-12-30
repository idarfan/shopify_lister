"use strict";
/* P2：61 欄 #05 類別選擇器（上架欄位修正規格 P2）。
   - 類別一律從 Shopify 標準分類查（後端帶 zh-TW，名稱照 Shopify 原樣顯示），顯示完整路徑避免同名誤選；
   - 「建議」依 #02 標題切詞查，最多 3 個，必須由使用者點選才套用；
   - 只能選最末端類別；查詢失敗只顯示錯誤，其他已填的欄位不動。
   與 app.js 共用 $、esc、invoke、S、refreshFields61（同一個全域範圍）。 */

const CATEGORY_INDEX = 5;
const TITLE_INDEX = 2;
/* 查詢結果跨重繪保留；換商品（網址不同）就清掉 */
const CAT = {
  url: null,
  term: "",
  items: [],
  heading: "",
  note: "",
  error: "",
  busy: false,
};

function catResetIfOtherProduct() {
  if (CAT.url === S.url) return;
  Object.assign(CAT, {
    url: S.url,
    term: "",
    items: [],
    heading: "",
    note: "",
    error: "",
    busy: false,
  });
}

function categoryExtras(data) {
  catResetIfOtherProduct();
  const info = data.category || {};
  const chosen = info.chosen;
  const noProduct = !S.url;
  // 輸入框照舊 disabled；按鈕改成點了在狀態列說明（P7k）
  const dis = noProduct || CAT.busy ? "disabled" : "";
  const btnDis = blockAttr(noProduct ? "先抓取商品才能選類別" : CAT.busy ? "類別查詢中，完成後再按" : null);
  const parts = [];
  if (chosen) {
    parts.push(`<div class="cat-chosen">已選：<b>${esc(chosen.full_name)}</b>（${esc(chosen.short_id)}）
      <button type="button" class="btn btn-ghost btn-sm" data-cat-clear ${btnDis}>清除</button></div>`);
  } else {
    parts.push(
      `<div class="vendor-note">尚未選類別：建立時不會寫入類別，CSV 也留空</div>`,
    );
  }
  if (info.error)
    parts.push(`<div class="vendor-warn">⚠ ${esc(info.error)}</div>`);
  parts.push(`<div class="cat-search">
    <input type="text" class="input cat-term" placeholder="輸入中文關鍵字，例如：露營燈" value="${esc(CAT.term)}" ${dis}>
    <button type="button" class="btn btn-sm btn-ghost" data-cat-search ${btnDis}>🔍 搜尋類別</button>
    <button type="button" class="btn btn-sm btn-ghost" data-cat-suggest ${btnDis}>💡 依標題建議</button>
    ${CAT.busy ? `<span class="vendor-note">查詢中…</span>` : ""}
  </div>`);
  if (noProduct)
    parts.push(`<div class="vendor-note">先載入商品才能選類別</div>`);
  if (CAT.error)
    parts.push(`<div class="vendor-warn">⚠ ${esc(CAT.error)}</div>`);
  if (CAT.heading)
    parts.push(`<div class="vendor-note">${esc(CAT.heading)}</div>`);
  if (CAT.note) parts.push(`<div class="vendor-note">⚠ ${esc(CAT.note)}</div>`);
  if (CAT.items.length) {
    const rows = CAT.items.map((c, i) => {
      const on = chosen && chosen.id === c.id;
      if (!c.is_leaf) {
        return `<div class="cat-item cat-parent">${esc(c.full_name)}（底下還有更細的類別，不能選）</div>`;
      }
      return `<div class="cat-item"><button type="button" class="btn btn-sm ${on ? "btn-primary" : "btn-ghost"}" data-cat-pick="${i}" ${btnDis}>選這個</button> ${esc(c.full_name)}</div>`;
    });
    parts.push(`<div class="cat-list">${rows.join("")}</div>`);
  }
  return parts.join("");
}

async function catQuery(cmd, args, heading) {
  CAT.busy = true;
  CAT.error = "";
  CAT.note = "";
  renderFields61();
  let v;
  try {
    v = await invoke(cmd, args);
  } catch (e) {
    v = { ok: false, error: String(e) };
  }
  CAT.busy = false;
  if (v && v.ok) {
    CAT.items = v.items || [];
    CAT.note = v.note || "";
    CAT.heading = CAT.items.length
      ? heading + (v.cached ? "（本機快取）" : "")
      : "查不到符合的類別，請換個關鍵字";
  } else {
    // 失敗只顯示錯誤，保留上一次的結果與已填資料
    CAT.error = (v && v.error) || "查詢類別失敗";
  }
  renderFields61();
}

async function catChoose(category) {
  let v;
  try {
    v = await invoke("category_set", { amazonUrl: S.url, category });
  } catch (e) {
    v = { ok: false, error: String(e) };
  }
  CAT.error = v && v.ok ? "" : (v && v.error) || "類別存檔失敗";
  refreshFields61();
}

function bindCategory(root) {
  const term = root.querySelector(".cat-term");
  if (!term) return;
  term.addEventListener("input", () => {
    CAT.term = term.value;
  });
  const search = () =>
    catQuery(
      "category_search",
      { term: CAT.term },
      `「${CAT.term.trim()}」的搜尋結果：`,
    );
  term.addEventListener("keydown", (e) => {
    if (e.key === "Enter") search();
  });
  root.querySelector("[data-cat-search]").addEventListener("click", search);
  root.querySelector("[data-cat-suggest]").addEventListener("click", () => {
    const row =
      S.fields61 && S.fields61.rows.find((r) => r.index === TITLE_INDEX);
    catQuery(
      "category_suggest",
      { title: row ? row.value : S.title },
      "依標題建議（請自己確認後再選）：",
    );
  });
  root
    .querySelectorAll("[data-cat-pick]")
    .forEach((b) =>
      b.addEventListener("click", () =>
        catChoose(CAT.items[Number(b.dataset.catPick)]),
      ),
    );
  const clear = root.querySelector("[data-cat-clear]");
  if (clear) clear.addEventListener("click", () => catChoose(null));
}
