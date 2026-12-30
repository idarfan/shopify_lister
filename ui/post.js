"use strict";
/* 「填入 X 發文」／「填入 Threads 發文」預覽 — 對照舊 egui 預覽視窗
   （src/ui/xpost_panel.rs、threads_panel.rs、xpost_options.rs）。
   只填不發佈；確認框送出的是按下填入鍵當下的快照。 */

(function () {
  const { S, $, esc, invoke, convertFileSrc, askConfirm, setStatus, normalizeAmazonUrl } = window.App;

  const X = { open: false, state: null, filling: false };
  const T = { open: false, state: null, filling: false };

  /* 開場白（裁示 72）：X 與 Threads 共用同一筆；按鈕名稱、提醒由 refreshOpenerUi 依狀態填 */
  function openerHtml(prefix, input) {
    return `<div class="field opener-field">
      <span class="field-label">開場白（放在貼文最上面；清空＝這篇不要開場白）</span>
      <textarea class="input textarea" id="${prefix}-opener" rows="3" placeholder="還沒有開場白：按右邊按鈕請 Claude 寫，或自己打">${esc(input.opener || "")}</textarea>
      <div class="opener-actions">
        <button type="button" class="btn btn-ghost btn-sm" id="${prefix}-opener-btn"></button>
        <span class="muted" id="${prefix}-opener-hint"></span>
      </div>
    </div>`;
  }

  /* 正在寫開場白的商品（關掉預覽再開也要維持停用，P51 r1 問題 1） */
  const openerPending = new Set();

  function refreshOpenerUi(prefix, state) {
    const btn = $(`${prefix}-opener-btn`);
    if (!btn) return;
    const meta = state.opener || {};
    const busy = openerPending.has(state.product_key);
    const hasText = (state.input.opener || "").trim() !== "";
    btn.textContent = busy ? "⏳ 寫開場白中…" : hasText ? "🔄 重寫開場白" : "✍️ 產生開場白";
    setBlocked(btn, busy ? "開場白寫作中，完成後再按" : null);
    // 寫的過程中欄位也停用：避免結果回來時把這段時間打的字蓋掉
    $(`${prefix}-opener`).disabled = busy;
    const hint = meta.error ? `⚠ ${meta.error}`
      : meta.stale ? "⚠ 特色或規格在開場白寫好後改過，要更新請按『🔄 重寫開場白』" : "";
    $(`${prefix}-opener-hint`).textContent = hint;
  }

  /* 存使用者改的開場白；存完才把 edited 設好 */
  async function saveOpener(prefix, state) {
    const text = state.input.opener || "";
    const v = await invoke("opener_save", { productKey: state.product_key, text });
    state.opener = { ...(state.opener || {}), edited: text.trim() !== "", stale: false, error: v.ok ? null : v.error };
    refreshOpenerUi(prefix, state);
    window.App.refreshShopOpener();
    return v.ok;
  }

  function bindOpener(prefix, state, onChange) {
    let timer = null;
    let dirty = false; // 打了字、1 秒存檔還沒送出
    $(`${prefix}-opener`).addEventListener("input", (e) => {
      state.input.opener = e.target.value;
      dirty = true;
      onChange();
      refreshOpenerUi(prefix, state);
      clearTimeout(timer);
      timer = setTimeout(() => { dirty = false; saveOpener(prefix, state); }, 1000);
    });
    $(`${prefix}-opener-btn`).addEventListener("click", async () => {
      if (openerPending.has(state.product_key)) return;
      // 還沒存的修改先存，並當成「改過」：欄位有字就要確認（P51 r1 問題 1）
      clearTimeout(timer);
      const typed = dirty;
      dirty = false;
      if (typed) await saveOpener(prefix, state);
      const edited = typed || !!(state.opener && state.opener.edited);
      if (edited && (state.input.opener || "").trim() !== "") {
        const yes = await askConfirm("確認重寫開場白", ["會蓋掉你改過的開場白。", "確定要請 Claude 重寫嗎？"], "🔄 重寫", "取消（保留我的）");
        if (!yes) return;
      }
      openerPending.add(state.product_key);
      refreshOpenerUi(prefix, state);
      const v = await invoke("opener_generate", { productKey: state.product_key });
      if (!v.ok) {
        openerPending.delete(state.product_key);
        refreshOpenerUi(prefix, state);
        setStatus(`❌ ${v.error}`);
      }
    });
    state.onOpenerChange = onChange;
    refreshOpenerUi(prefix, state);
  }

  /* 背景寫完開場白：預覽還開著同一件商品就換掉欄位並重新產生貼文 */
  function onOpenerGenerated(p) {
    setStatus(p.status);
    openerPending.delete(p.product_key);
    window.App.refreshShopOpener();
    for (const [box, prefix] of [[X, "x"], [T, "t"]]) {
      const s = box.state;
      if (!box.open || !s || s.product_key !== p.product_key) continue;
      if (p.ok) {
        s.input.opener = p.text;
        s.opener = { edited: false, stale: false, error: null };
        const el = $(`${prefix}-opener`);
        if (el) el.value = p.text;
        if (s.onOpenerChange) s.onOpenerChange();
      }
      refreshOpenerUi(prefix, s);
    }
  }

  function fieldsHtml(prefix, input, priceHint) {
    return `${openerHtml(prefix, input)}<div class="post-fields">
      <label class="field"><span class="field-label">emoji</span>
        <input type="text" class="input" id="${prefix}-emoji" value="${esc(input.emoji)}" placeholder="🎉"></label>
      <label class="field"><span class="field-label">品名規格（標題行）</span>
        <input type="text" class="input" id="${prefix}-title-spec" value="${esc(input.title_spec)}" placeholder="例：可果美 蔬菜湯 160g×16袋（必填）"></label>
      <label class="field"><span class="field-label">品名</span>
        <input type="text" class="input" id="${prefix}-name" value="${esc(input.name)}" placeholder="例：可果美 蔬菜湯（必填）"></label>
      <label class="field"><span class="field-label">台幣售價</span>
        <input type="text" class="input" id="${prefix}-price" value="${esc(input.price_twd)}" placeholder="${priceHint}"></label>
      <label class="field"><span class="field-label">適用情境</span>
        <input type="text" class="input" id="${prefix}-scenario" value="${esc(input.scenario)}" placeholder="選填；沒填就不會出現這一行"></label>
    </div>`;
  }

  function bindFields(prefix, state, onChange) {
    const map = [
      [`${prefix}-emoji`, "emoji"],
      [`${prefix}-title-spec`, "title_spec"],
      [`${prefix}-name`, "name"],
      [`${prefix}-price`, "price_twd"],
      [`${prefix}-scenario`, "scenario"],
    ];
    for (const [id, key] of map) {
      $(id).addEventListener("input", (e) => { state.input[key] = e.target.value; onChange(); });
    }
    bindOpener(prefix, state, onChange);
  }

  /* ── X ────────────────────────────────────────────── */
  async function openX() {
    const v = await invoke("xpost_open", {
      url: S.url.trim(), imageUrls: S.imageUrls, title: S.title, totalTwd: S.totalTwd,
    });
    if (!v.ok) { setStatus(`❌ ${v.error}`); return; }
    X.state = { ...v.data, previewEdited: false, notice: null, optionsPending: false, eval: null };
    X.open = true;
    $("xpost-modal").hidden = false;
    renderXShell();
    await evaluateX();
  }

  function closeX() {
    X.open = false;
    X.state = null;
    $("xpost-modal").hidden = true;
  }
  $("xpost-close").addEventListener("click", closeX);

  function renderXShell() {
    const s = X.state;
    $("xpost-root").innerHTML = `
      <div id="x-prior"></div>
      ${fieldsHtml("x", s.input, "選填；只填數字，例：2397。私訊告知價格的商品留空")}
      <div id="x-regen"></div>
      <div class="field-label">預覽（可直接修改；送出時沒填的適用情境提示行會自動刪掉）</div>
      <textarea class="input textarea post-preview" id="x-preview" rows="14">${esc(s.preview)}</textarea>
      <div id="x-eval"></div>
      <div id="x-images"></div>`;
    bindFields("x", s, async () => {
      if (!s.previewEdited) await regenerateX();
      else evaluateX();
    });
    $("x-preview").addEventListener("input", (e) => {
      s.preview = e.target.value;
      s.previewEdited = true;
      renderXRegen();
      evaluateX();
    });
    renderXPrior();
    renderXRegen();
    renderXImages();
  }

  function renderXPrior() {
    const s = X.state;
    $("x-prior").innerHTML = s.prior_notice
      ? `<div class="prior-notice">⚠ ${esc(s.prior_notice)}</div><hr>` : "";
  }

  function renderXRegen() {
    const s = X.state;
    $("x-regen").innerHTML = s.previewEdited
      ? `<button type="button" class="btn btn-ghost" id="x-regen-btn">🔄 依上方欄位重新產生預覽（會蓋掉你在預覽裡的修改）</button>` : "";
    const btn = $("x-regen-btn");
    if (btn) btn.addEventListener("click", regenerateX);
  }

  async function regenerateX() {
    const s = X.state;
    const v = await invoke("xpost_render", { input: s.input });
    s.preview = v.preview;
    s.previewEdited = false;
    s.optionsPending = false;
    $("x-preview").value = s.preview;
    renderXRegen();
    evaluateX();
  }

  let evalSeq = 0;
  async function evaluateX() {
    const s = X.state;
    if (!s) return;
    const seq = ++evalSeq;
    const selectedCount = s.selected.filter(Boolean).length;
    const v = await invoke("xpost_evaluate", {
      input: s.input, preview: s.preview, selectedCount,
    });
    if (seq !== evalSeq || !X.open) return;
    s.eval = v;
    renderXEval();
  }

  /* 價格說明 4 鍵＋寄送方式 3 鍵（X 與 Threads 共用；Threads 規格 T2） */
  function optionRowsHtml(priceOptions, shippingOptions) {
    const priceChips = priceOptions.map((o, i) =>
      `<button type="button" class="chip-btn${o.state === 1 ? " chip-include" : o.state === 2 ? " chip-exclude" : ""}" data-price="${i}">${esc(o.label)}</button>`).join("");
    const shipChips = shippingOptions.map((o, i) =>
      `<button type="button" class="chip-btn${o.on ? " chip-on" : ""}" data-ship="${i}" ${o.enabled ? "" : blockAttr(o.reason || "這個選項目前不能選")} title="${o.enabled ? "" : esc(o.reason)}">${esc(o.label)}</button>`).join("");
    return `<div class="option-row"><span class="option-label">價格說明（按一下切換：未選 → 含 → 不含）：</span>${priceChips}</div>
      <div class="option-row"><span class="option-label">寄送方式（按一下加入，再按移除）：</span>${shipChips}</div>`;
  }

  /* 按鍵點擊：後端回傳切換後的 input，交給 onInput 重新產生 */
  function bindOptionRows(root, state, onInput) {
    root.querySelectorAll("[data-price]").forEach((b) =>
      b.addEventListener("click", async () => {
        const r = await invoke("xpost_cycle_price", { input: state.input, idx: Number(b.dataset.price) });
        state.input = r.input;
        await onInput();
      }));
    root.querySelectorAll("[data-ship]").forEach((b) =>
      b.addEventListener("click", async () => {
        const r = await invoke("xpost_toggle_shipping", { input: state.input, idx: Number(b.dataset.ship) });
        state.input = r.input;
        await onInput();
      }));
  }

  function renderXEval() {
    const s = X.state;
    const v = s.eval;
    if (!v) return;
    $("x-eval").innerHTML = `
      <div class="count-line${v.over_limit ? " count-over" : ""}" style="color:${v.over_limit ? "" : "#15803d"}">
        加權字數 ${v.weighted} / ${v.limit}（中文、emoji 算 2，網址算 23；以 X 發文框為準）</div>
      ${optionRowsHtml(v.price_options, v.shipping_options)}
      ${s.optionsPending ? `<div class="post-notes">⚠ 你改過預覽，按鍵的選擇還沒套用：請按上方「🔄 依上方欄位重新產生預覽」</div>` : ""}
      ${v.notes.map((n) => `<div class="post-notes">⚠ ${esc(n)}</div>`).join("")}
      ${v.blockers.map((b) => `<div class="post-blockers">❌ ${esc(b)}</div>`).join("")}
      <div style="margin-top:14px">
        <button type="button" class="btn btn-post-x btn-big" id="x-fill" ${blockAttr(v.blockers.length > 0 ? v.blockers.join("；") : X.filling ? "正在填入 X，完成後再按" : null)}>
          🐦 填入 X 分頁（開新分頁填好就停，發佈請自己按）</button>
      </div>`;
    bindOptionRows($("x-eval"), s, afterOptions);
    $("x-fill").addEventListener("click", confirmFillX);
  }

  async function afterOptions() {
    const s = X.state;
    if (s.previewEdited) {
      s.optionsPending = true;
      evaluateX();
    } else {
      await regenerateX();
    }
  }

  function renderXImages() {
    const s = X.state;
    const count = s.selected.filter(Boolean).length;
    $("x-images").innerHTML = `
      <hr>
      <div class="field-label">附圖（只列翻譯好的圖與以圖為主的原圖；已勾 ${count} / 最多 ${s.x_max_images} 張）</div>
      ${s.images.some((img) => img.photo) ? `<div class="muted">原圖預設不勾，要附請自己勾。</div>` : ""}
      ${s.stale_notes.map((n) => `<div class="post-notes">⚠ ${esc(n)}</div>`).join("")}
      ${s.notice ? `<div class="post-blockers">⚠ ${esc(s.notice)}</div>` : ""}
      <div class="post-images">${s.images.map((img, i) => `
        <div class="post-image">
          <img src="${esc(convertFileSrc(img.abs_path))}" alt="圖 ${img.idx}" loading="lazy">
          <label class="check-label" style="justify-content:center">
            <input type="checkbox" data-x-img="${i}" ${s.selected[i] ? "checked" : ""}>
            圖 ${img.idx}（${esc(img.source_label)}）
          </label>
        </div>`).join("")}
      </div>`;
    $("x-images").querySelectorAll("[data-x-img]").forEach((el) =>
      el.addEventListener("change", async () => {
        const v = await invoke("xpost_toggle_image", {
          selected: s.selected, idx: Number(el.dataset.xImg), max: s.x_max_images,
        });
        if (v.ok) { s.selected = v.selected; s.notice = null; }
        else s.notice = v.error;
        renderXImages();
        evaluateX();
      }));
  }

  async function confirmFillX() {
    const s = X.state;
    const images = s.images.filter((_, i) => s.selected[i]).map((i) => i.path);
    const snap = await invoke("xpost_confirm", {
      productKey: s.product_key, preview: s.preview, images,
    });
    $("xpost-fieldset").disabled = true;
    const yes = await askConfirm("確認填入 X", snap.message.split("\n"), "✅ 確定填入", "取消");
    $("xpost-fieldset").disabled = false;
    if (!yes || X.filling) return;
    const v = await invoke("fill_x", {
      productKey: s.product_key, text: snap.text, images: snap.images,
      maxImageBytes: s.x_image_max_bytes,
    });
    X.filling = v.filling;
    setStatus(v.status);
    renderXEval();
  }

  async function onXFilled(p) {
    X.filling = false;
    if (p.ok && X.open && X.state && X.state.product_key === p.product_key) {
      const v = await invoke("xpost_prior", { productKey: p.product_key });
      if (v.ok) { X.state.prior_notice = v.prior_notice; renderXPrior(); }
      else { X.state.notice = v.error; renderXImages(); }
    }
    const v = await invoke("post_filled_status", {
      productKey: p.product_key, ok: p.ok, text: p.text, currentUrl: S.url.trim(),
    });
    setStatus(v.status);
    if (X.open) renderXEval();
  }

  /* ── Threads ──────────────────────────────────────── */
  async function openThreads() {
    const v = await invoke("threads_open", {
      url: S.url.trim(), imageUrls: S.imageUrls, title: S.title, totalTwd: S.totalTwd,
    });
    if (!v.ok) { setStatus(`❌ ${v.error}`); return; }
    T.state = { ...v.data, copied: null, overIndex: null, linksOverIndex: v.data.links_over_index ?? null };
    T.open = true;
    $("threads-modal").hidden = false;
    renderThreadsShell();
  }

  function closeThreads() {
    T.open = false;
    T.state = null;
    $("threads-modal").hidden = true;
  }
  $("threads-close").addEventListener("click", closeThreads);

  function renderThreadsShell() {
    const s = T.state;
    const lim = s.limits;
    $("threads-root").innerHTML = `
      <p class="threads-limits">Threads 限制：每則 ${lim.limit} 字，emoji 按 UTF-8 位元組計（常見 emoji 佔 4）；一則最多 ${lim.max_images} 張圖／影片，圖片 JPEG/PNG 上限 8MB；一則最多 ${lim.max_links} 個連結、1 個主題標籤。</p>
      <div class="amber-note">按下方「🧵 填入 Threads 分頁」會開新分頁逐則填入、第一則附圖，填完就停，發佈請自己按。附圖已實際發文驗證（2026-12-18）；萬一附不上圖，程式會停下回報，文字已填好、圖片請手動附上。每則也可按「📋 複製這則」改走手動發佈。</div>
      <p class="threads-limits">團購帳號請設公開，否則陌生人看不到團購文；不公開也能發，但觸及不到新客人。</p>
      ${s.product_link
        ? `<p class="threads-limits">🛒 第 2 則最後附商品連結：${esc(s.product_link)}</p>`
        : `<div class="post-blockers">⚠ ${esc(s.link_notice || "")}</div>`}
      <hr>
      ${fieldsHtml("t", s.input, "選填；只填數字，例：2397")}
      <div id="t-options"></div>
      <div id="t-images"></div>
      <hr>
      <div id="t-chunks"></div>`;
    bindFields("t", s, rerenderThreads);
    renderThreadsOptions();
    renderThreadsImages();
    renderChunks();
  }

  /* P40：Threads 附圖勾選（跟 X 一樣；原圖預設不勾，最多 limits.max_images 張） */
  function selectedThreadsImages(s) {
    return s.images.filter((_, i) => s.selected[i]);
  }

  function renderThreadsImages() {
    const s = T.state;
    const max = s.limits.max_images;
    const count = s.selected.filter(Boolean).length;
    $("t-images").innerHTML = `
      <hr>
      <div class="field-label">附圖（只放第 1 則；已勾 ${count} / 最多 ${max} 張）</div>
      ${s.images.some((img) => img.photo) ? `<div class="muted">原圖預設不勾，要附請自己勾。</div>` : ""}
      ${s.imageNotice ? `<div class="post-blockers">⚠ ${esc(s.imageNotice)}</div>` : ""}
      <div class="post-images">${s.images.map((img, i) => `
        <div class="post-image">
          <img src="${esc(convertFileSrc(img.abs_path))}" alt="圖 ${img.idx}" loading="lazy">
          <label class="check-label" style="justify-content:center">
            <input type="checkbox" data-t-img="${i}" ${s.selected[i] ? "checked" : ""}>
            圖 ${img.idx}（${esc(img.source_label)}）
          </label>
        </div>`).join("")}
      </div>`;
    $("t-images").querySelectorAll("[data-t-img]").forEach((el) =>
      el.addEventListener("change", async () => {
        const v = await invoke("xpost_toggle_image", {
          selected: s.selected, idx: Number(el.dataset.tImg), max,
        });
        if (v.ok) { s.selected = v.selected; s.imageNotice = null; }
        else s.imageNotice = v.error;
        renderThreadsImages();
        renderChunks();
      }));
  }

  /* 欄位或按鍵變動：重新產生串文（會蓋掉手改的串文，與欄位變動相同） */
  async function rerenderThreads() {
    const s = T.state;
    const v = await invoke("threads_render", { input: s.input, productLink: s.product_link });
    if (!T.open || T.state !== s) return;
    s.chunks = v.chunks;
    s.overIndex = v.over_index;
    s.linksOverIndex = v.links_over_index ?? null;
    s.price_options = v.price_options;
    s.shipping_options = v.shipping_options;
    s.copied = null;
    renderThreadsOptions();
    renderChunks();
  }

  function renderThreadsOptions() {
    const s = T.state;
    const root = $("t-options");
    root.innerHTML = optionRowsHtml(s.price_options, s.shipping_options);
    bindOptionRows(root, s, rerenderThreads);
  }

  // Threads「填入」不能按的原因（與下方 ❌ 清單同一套條件）
  function threadsFillBlock(s, total, picked) {
    if (total === 0) return "沒有可發的內容：請先確認譯文已送出、品名規格已填";
    if (s.overIndex != null) return `第 ${s.overIndex + 1} 則超過 500 字，請縮短後再填入`;
    if (s.linksOverIndex != null) return `第 ${s.linksOverIndex + 1} 則超過 ${s.limits.max_links} 個連結，請刪減後再填入`;
    if (picked === 0) return "至少要勾 1 張圖";
    if (T.filling) return "正在填入 Threads，完成後再按";
    return null;
  }

  function renderChunks() {
    const s = T.state;
    const total = s.chunks.length;
    const picked = selectedThreadsImages(s).length;
    let html = `<div class="field-label">串文共 ${total} 則（圖片只放第 1 則，已勾 ${picked} 張，上限 ${s.limits.max_images} 張）</div>`;
    s.chunks.forEach((chunk, i) => {
      const over = chunk.len > s.limits.limit;
      const linksOver = chunk.links > s.limits.max_links;
      html += `<div class="chunk-card">
        <div class="chunk-head">
          <strong>第 ${i + 1} 則（共 ${total} 則）</strong>
          <span style="color:${over ? "#b91c1c" : "#15803d"};font-weight:700">Threads 計數 ${chunk.len} / ${s.limits.limit}</span>
          ${i === 0 && picked > 0 ? `<span class="muted">📷 附圖 ${picked} 張（第一則）</span>` : ""}
          ${chunk.links > 0 ? `<span style="color:${linksOver ? "#b91c1c" : "#15803d"};font-weight:700">🔗 連結 ${chunk.links} / ${s.limits.max_links}</span>` : ""}
          ${over ? `<span class="post-blockers">❌ 超過 500 字，請縮短後再複製</span>` : ""}
          ${linksOver ? `<span class="post-blockers">❌ 超過 ${s.limits.max_links} 個連結，請刪減後再複製</span>` : ""}
          <button type="button" class="btn btn-ghost btn-sm" data-copy-chunk="${i}">📋 複製這則</button>
          ${s.copied === i ? `<span class="note-ok">已複製</span>` : ""}
        </div>
        <textarea class="input textarea" id="t-chunk-${i}" rows="6">${esc(chunk.text)}</textarea>
      </div>`;
    });
    if (total === 0) {
      html += `<div class="post-blockers">沒有可發的內容：請先確認譯文已送出、品名規格已填。</div>`;
    }
    if (s.overIndex != null) {
      html += `<div class="post-blockers" style="margin-top:12px">❌ 第 ${s.overIndex + 1} 則超過 500 字，請縮短後再填入</div>`;
    }
    if (s.linksOverIndex != null) {
      html += `<div class="post-blockers" style="margin-top:12px">❌ 第 ${s.linksOverIndex + 1} 則超過 ${s.limits.max_links} 個連結，請刪減後再填入</div>`;
    }
    if (picked === 0) {
      html += `<div class="post-blockers" style="margin-top:12px">❌ 至少要勾 1 張圖</div>`;
    }
    html += `<div style="margin-top:16px">
      <button type="button" class="btn btn-post-threads btn-big" id="t-fill"
        ${blockAttr(threadsFillBlock(s, total, picked))}>
        🧵 填入 Threads 分頁（開新分頁逐則填好就停，發佈請自己按）</button>
    </div>`;
    $("t-chunks").innerHTML = html;
    s.chunks.forEach((chunk, i) => {
      const el = $(`t-chunk-${i}`);
      let timer = null;
      el.addEventListener("input", () => {
        chunk.text = el.value;
        clearTimeout(timer);
        timer = setTimeout(async () => {
          const v = await invoke("threads_check", { chunks: s.chunks.map((c) => c.text) });
          s.chunks = v.chunks;
          s.overIndex = v.over_index;
          s.linksOverIndex = v.links_over_index ?? null;
          const active = document.activeElement;
          renderChunks();
          if (active && active.id) {
            const again = document.getElementById(active.id);
            if (again) { again.focus(); again.setSelectionRange(again.value.length, again.value.length); }
          }
        }, 400);
      });
    });
    $("t-chunks").querySelectorAll("[data-copy-chunk]").forEach((b) =>
      b.addEventListener("click", async () => {
        const i = Number(b.dataset.copyChunk);
        try { await navigator.clipboard.writeText(s.chunks[i].text); } catch (_) { /* 剪貼簿不可用時不標示 */ return; }
        s.copied = i;
        renderChunks();
      }));
    $("t-fill").addEventListener("click", confirmFillThreads);
  }

  async function confirmFillThreads() {
    const s = T.state;
    const chunks = s.chunks.map((c) => c.text);
    const images = selectedThreadsImages(s).map((i) => i.path);
    const snap = await invoke("threads_confirm", { chunks, images });
    $("threads-fieldset").disabled = true;
    const yes = await askConfirm("確認填入 Threads", snap.message.split("\n"), "✅ 確定填入", "取消");
    $("threads-fieldset").disabled = false;
    if (!yes || T.filling) return;
    const v = await invoke("fill_threads", {
      productKey: s.product_key, chunks, images, maxImageBytes: s.x_image_max_bytes,
    });
    T.filling = v.filling;
    setStatus(v.status);
    renderChunks();
  }

  async function onThreadsFilled(p) {
    T.filling = false;
    const v = await invoke("post_filled_status", {
      productKey: p.product_key, ok: p.ok, text: p.text, currentUrl: S.url.trim(),
    });
    setStatus(v.status);
    if (T.open) renderChunks();
  }

  /* 換了商品：關閉預覽，避免把舊商品的貼文填出去 */
  function onUrlChanged() {
    const key = normalizeAmazonUrl(S.url.trim());
    if (X.open && X.state && key !== X.state.product_key) {
      closeX();
      setStatus("ℹ️ 已換商品，關閉了上一件商品的 X 發文預覽");
    }
    if (T.open && T.state && key !== T.state.product_key) {
      closeThreads();
      setStatus("ℹ️ 已換商品，關閉了上一件商品的 Threads 發文預覽");
    }
  }

  window.Post = { openX, openThreads, onXFilled, onThreadsFilled, onUrlChanged, onOpenerGenerated };
})();
