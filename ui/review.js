"use strict";
/* 「🌐 翻譯審閱」分頁 — 對照舊 egui 審閱頁（src/ui/review.rs、review_images.rs）：
   修改隨時存回 DB；有 error 不能送出並逐條列出；送出後譯文帶入產品描述。 */

(function () {
  const { S, $, esc, invoke, convertFileSrc, askConfirm, setStatus } = window.App;

  const R = {
    url: null,
    urls: [],
    data: null,          // review DTO
    error: null,
    textBuf: [],
    blockBuf: {},
    selectedImage: null,
    note: null,
    view: "text",        // text | images | problems
    focus: null,         // {kind:"text",index} | {kind:"block",id}
    imageNote: null,     // {id, note}
    rerendering: null,   // {imageId, idx, started}
    rerenderTimer: null,
    saveTimers: {},
  };

  const busy = () => S.isTranslating || !!R.rerendering;
  const root = () => $("review-root");

  function reset() {
    R.url = null;
    R.urls = [];
    R.data = null;
    R.error = null;
    R.textBuf = [];
    R.blockBuf = {};
    R.selectedImage = null;
    R.note = null;
    R.view = "text";
    R.focus = null;
    R.imageNote = null;
  }

  function setData(dto) {
    R.data = dto;
    R.error = null;
    R.textBuf = dto.sections.map((s) => s.effective);
    R.blockBuf = {};
    for (const img of dto.images) for (const b of img.blocks) R.blockBuf[b.id] = b.zh;
  }

  async function loadFresh() {
    R.url = S.url.trim();
    R.urls = [...S.imageUrls];
    R.view = "text";
    R.selectedImage = null;
    R.note = null;
    R.focus = null;
    R.imageNote = null;
    const v = await invoke("review_load", { url: R.url, imageUrls: R.urls });
    if (v.ok) setData(v.review);
    else { R.data = null; R.error = v.error; }
    render();
  }

  /* 重讀資料，保留目前的子分頁與選取（與舊版 reload 相同） */
  async function reload(note) {
    const v = await invoke("review_load", { url: R.url, imageUrls: R.urls });
    if (v.ok) setData(v.review);
    else { R.data = null; R.error = v.error; }
    notify(note);
    render();
    window.App.refreshTranslateButtons();
  }

  function enter() {
    if (window.App.urlChanged()) {
      root().innerHTML = `<div class="card"><span class="note-warn">⚠ 網址已改，畫面上還是原本那件商品：按 Enter 抓新網址，或把網址改回去</span></div>`;
      return;
    }
    if (!S.url.trim()) {
      root().innerHTML = `<div class="card">請先在「📦 新增 / 編輯上架」貼上網址抓取商品；抓取後會自動翻譯文字。</div>`;
      return;
    }
    const stale = R.url !== S.url.trim() ||
      R.urls.length !== S.imageUrls.length ||
      R.urls.some((u, i) => u !== S.imageUrls[i]) ||
      (!R.data && !R.error);
    if (stale) loadFresh();
    else render();
  }

  /* P7c 裁示 10：頁內提示同時寫到狀態列（頁面捲走時也看得到） */
  function notify(msg) {
    R.note = msg ?? null;
    if (msg) setStatus(msg);
  }

  /* P7c 裁示 10：重畫中被後端略過的操作，不再無聲略過 */
  function ignoredNote() {
    const which = R.rerendering && R.rerendering.idx != null ? `圖 ${R.rerendering.idx} ` : "圖片";
    setStatus(`⏳ ${which}正在重畫，這次的操作沒有執行；重畫完成後再按一次。`);
  }

  /* 修改後套用回傳的新資料；保留正在輸入的欄位內容與游標 */
  function applyEditResponse(v) {
    if (v.ignored) { ignoredNote(); return; }
    const active = document.activeElement;
    const activeId = active && active.id ? active.id : null;
    const activeValue = activeId ? active.value : null;
    const selStart = activeId ? active.selectionStart : null;
    const selEnd = activeId ? active.selectionEnd : null;
    if (v.review) setData(v.review);
    if (v.error) { R.data = null; R.error = v.error; }
    notify(v.note);
    // 正在打字的欄位不要被 DB 回讀蓋掉
    if (activeId && activeId.startsWith("review-text-")) {
      R.textBuf[Number(activeId.slice("review-text-".length))] = activeValue;
    }
    if (activeId && activeId.startsWith("review-block-")) {
      R.blockBuf[Number(activeId.slice("review-block-".length))] = activeValue;
    }
    render();
    if (activeId) {
      const el = document.getElementById(activeId);
      if (el) {
        el.focus();
        try { el.setSelectionRange(selStart, selEnd); } catch (_) { /* 忽略 */ }
      }
    }
    window.App.refreshTranslateButtons();
  }

  async function edit(command, args) {
    const v = await invoke(command, { url: R.url, imageUrls: R.urls, ...args });
    applyEditResponse(v);
    return v;
  }

  function debounceSave(key, fn) {
    clearTimeout(R.saveTimers[key]);
    R.saveTimers[key] = setTimeout(fn, 500);
  }

  /* ── 標題列 ───────────────────────────────────────── */
  function badgeClass(status) {
    return status === "approved" ? "badge-approved"
      : status === "failed" ? "badge-failed"
      : status === "pending" ? ""
      : "badge-draft";
  }

  function renderHeader() {
    const title = `審閱：${S.title}`;
    let html = `<div class="card">
      <div class="review-head">
        <button type="button" class="btn" id="review-reload">🔄 重新載入</button>
        <span class="review-title" title="${esc(title)}">${esc(title)}</span>
      </div>`;
    if (S.isTranslating) {
      html += `<div class="review-note note-warn">⏳ 翻譯中：完成後自動重新載入，期間不能修改。</div>`;
    }
    if (R.rerendering) {
      const secs = (Date.now() - R.rerendering.started) / 1000;
      const which = R.rerendering.idx != null ? `圖 ${R.rerendering.idx}` : "圖片";
      html += `<div class="review-note note-warn" id="rerender-note">⏳ 正在重畫${which}（已 ${secs.toFixed(0)} 秒）：完成後自動重新載入，期間不能重畫其他圖、送出或修改。</div>`;
    }
    if (R.error) {
      html += `<div class="review-note note-error">${esc(R.error)}</div></div>`;
      return html;
    }
    const d = R.data;
    const canSubmit = d.can_submit && d.issues.length === 0 && !busy();
    // P7e：按鈕不用 disabled（停用的按鈕點了完全沒反應），改成看起來停用、點了在狀態列說明原因
    R.submitBlock = canSubmit ? null
      : d.issues.length > 0 ? `⚠️ 還不能送出：還有 ${d.issues.length} 個問題，已切到「❌ 問題」分頁；逐一修正、按「✔ 確認」或「✖ 取消（用原圖）」後再送出。`
      : busy() ? "⏳ 翻譯或重畫中，完成後再按送出。"
      : `⚠️ 還不能送出：${d.submit_error || "原因不明"}`;
    let hint;
    if (!d.can_submit && d.issues.length === 0) {
      hint = `<span class="submit-hint bad">不能送出：${esc(d.submit_error || "")}</span>`;
    } else if (d.can_submit && d.issues.length === 0) {
      hint = `<span class="submit-hint">送出後狀態改為 approved；再修改會回到待審，要再送出。</span>`;
    } else {
      hint = `<span class="submit-hint bad">❌ 還有 ${d.issues.length} 個問題，見「❌ 問題」分頁</span>`;
    }
    html += `<div class="submit-line">
        <button type="button" class="btn btn-primary" id="review-submit" ${canSubmit ? "" : `aria-disabled="true"`}>✅ 送出（譯文帶入產品描述）</button>
        ${hint}
        ${d.reminder_note ? `<span class="submit-hint reminder">${esc(d.reminder_note)}</span>` : ""}
      </div>`;
    if (R.note) html += `<div class="review-note">${esc(R.note)}</div>`;
    html += `<nav class="subtabs">
        <button type="button" class="tab${R.view === "text" ? " active" : ""}" data-view="text">${esc(d.text_tab)}</button>
        <button type="button" class="tab${R.view === "images" ? " active" : ""}" data-view="images">${esc(d.image_tab)}</button>
        <button type="button" class="tab${R.view === "problems" ? " active" : ""}" data-view="problems">${esc(d.problems_tab)}</button>
      </nav></div>`;
    return html;
  }

  /* ── 文字子分頁 ───────────────────────────────────── */
  function renderText() {
    const d = R.data;
    let html = `<h2 class="card-title">文字（左：日文原文　右：繁中譯文，可直接修改，自動存檔）</h2>`;
    if (d.sections.length === 0) {
      html += `<div class="card">還沒有文字譯文。抓取商品後會自動翻譯；也可以在「新增 / 編輯上架」按「🌐 翻譯文字」。</div>`;
    }
    d.sections.forEach((row, i) => {
      const rows = Math.min(30, Math.max(3, (R.textBuf[i] || "").split("\n").length));
      html += `<div class="card section-card" id="review-section-${i}">
        <div class="section-head">
          ${R.focus && R.focus.kind === "text" && R.focus.index === i ? `<span class="jump-mark">👉</span>` : ""}
          <h3>${esc(row.title)}</h3>
          <span class="badge ${badgeClass(row.status)}">${esc(row.badge)}</span>
          ${row.edited ? `<span class="note-warn">（已修改）</span>
            <button type="button" class="btn btn-ghost btn-sm" data-restore-text="${i}">↩ 還原機器譯文</button>` : ""}
        </div>
        <div class="source-translation">
          <div><div class="col-label">日文原文</div><div class="source-box">${esc(row.source_text)}</div></div>
          <div><div class="col-label">繁中譯文</div>
            <textarea class="input textarea" id="review-text-${i}" rows="${rows}">${esc(R.textBuf[i] ?? "")}</textarea></div>
        </div>
        <details open>
          <summary class="preview-label">👁 排版預覽（上架到 Shopify 的樣子）</summary>
          <div class="md-preview">${window.App.renderMarkdown(row.preview_md)}</div>
        </details>
        ${row.check_errors.map((m) => `<div class="finding-error">❌ ${esc(m)}　→ 直接修改右邊的譯文，改正後自動解除。</div>`).join("")}
        ${row.warnings.map((w) => `<div class="finding-warn">⚠️ ${esc(w)}</div>`).join("")}
      </div>`;
    });
    return html;
  }

  /* ── 圖片子分頁 ───────────────────────────────────── */
  function noteClass(note) {
    if (note.startsWith("❌")) return "note-error";
    if (note.includes("⚠️")) return "note-warn";
    return "note-ok";
  }

  function pictureImg(absPath, relPath, image, openable) {
    return `<div class="picture-frame${openable ? " clickable" : ""}"
      ${openable ? `data-open-image="${image.id}" title="點一下開大圖視窗"` : ""}
      data-copy-path="${esc(relPath)}">
      <img src="${esc(convertFileSrc(absPath))}" alt="圖 ${image.idx}" loading="lazy" draggable="false">
    </div>`;
  }

  function renderLeft(img) {
    if (img.use_original) {
      const back = img.replacement_path ? "↩ 改回上傳的圖" : "↩ 改回換字圖";
      return `<div class="picture-col">
        <div class="picture-label"><span class="note-ok">↩ 採用原圖（上架用原圖）</span>
          <button type="button" class="btn btn-ghost btn-sm" data-use-original-off="${img.id}">${back}</button></div>
        <div data-drop-original="${img.id}">${pictureImg(img.local_path_abs, img.local_path, img, true)}</div>
      </div>`;
    }
    if (img.replacement_path) {
      return `<div class="picture-col">
        <div class="picture-label"><span class="note-ok">✅ 上傳的翻譯圖（上架用這張）</span></div>
        <div data-drop-original="${img.id}">${pictureImg(img.replacement_path_abs, img.replacement_path, img, true)}</div>
        <div class="picture-actions">
          <button type="button" class="btn btn-ghost btn-sm" data-cancel-upload="${img.id}">取消上傳</button>
        </div>
      </div>`;
    }
    if (img.retext_path) {
      const label = img.stale ? "🖼 重畫這張圖（譯文已改）" : "🖼 重畫這張圖";
      return `<div class="picture-col">
        <div class="picture-label"><span class="note-ok">🖼 換字後（上架用這張）</span>
          <button type="button" class="btn btn-sm${img.stale ? " btn-accent" : " btn-ghost"}" data-rerender="${img.id}">${label}</button></div>
        <div data-drop-original="${img.id}">${pictureImg(img.retext_path_abs, img.retext_path, img, true)}</div>
      </div>`;
    }
    return `<div class="picture-col">
      <div class="picture-label">原圖</div>
      <div data-drop-original="${img.id}">${pictureImg(img.local_path_abs, img.local_path, img, true)}</div>
    </div>`;
  }

  function renderRight(img) {
    const translated = img.replacement_path || img.retext_path;
    if (!translated) return `<div class="picture-col"></div>`;
    const translatedAbs = img.replacement_path_abs || img.retext_path_abs;
    if (img.use_original) {
      return `<div class="picture-col">
        <div class="picture-label"><span class="muted">翻譯好的圖（目前沒採用）</span></div>
        ${pictureImg(translatedAbs, translated, img, false)}
      </div>`;
    }
    return `<div class="picture-col">
      <div class="picture-label">原圖（翻得太差就把這張拖到左邊＝整張改用原圖）</div>
      <div class="picture-frame" draggable="true" data-drag-original="${img.id}" data-copy-path="${esc(img.local_path)}" title="拖到左邊＝整張改用原圖">
        <img src="${esc(convertFileSrc(img.local_path_abs))}" alt="圖 ${img.idx} 原圖" loading="lazy" draggable="false">
      </div>
    </div>`;
  }

  function retextBadge(block) {
    switch (block.retext_badge) {
      case "none": return `<span class="retext-badge retext-stale">⚠️ 未換字（沒找到位置）</span>`;
      case "stale": return `<span class="retext-badge retext-stale">⚠️ 圖上還是舊譯文，請按「重畫」</span>`;
      case "overflow": return `<span class="retext-badge retext-overflow">❌ 太長，沒畫上去</span>`;
      default: return `<span class="retext-badge retext-ok">✅ 已換到圖上</span>`;
    }
  }

  function renderBlocks(img) {
    if (img.blocks.length === 0) {
      return `<div class="empty-blocks">${esc(img.empty_message || "")}</div>`;
    }
    const jumpingHere = R.focus && R.focus.kind === "block" &&
      img.blocks.some((b) => b.id === R.focus.id);
    const open = img.problem_count > 0 || jumpingHere;
    const rows = img.blocks.map((block) => {
      const focused = R.focus && R.focus.kind === "block" && R.focus.id === block.id;
      let head = `${focused ? `<span class="jump-mark">👉</span>` : ""}<strong>[${esc(block.role)}]</strong>`;
      if (block.keep_original) {
        head += `<span class="note-ok">↩ 已取消：圖上保留原本的字</span>
          <button type="button" class="btn btn-ghost btn-sm" data-keep-original-off="${block.id}">恢復</button>`;
      } else {
        if (img.retexted) head += retextBadge(block);
        if (block.accepted) {
          head += `<span class="note-ok">✔ 已確認</span>
            <button type="button" class="btn btn-ghost btn-sm" data-accept-off="${block.id}">取消確認</button>`;
        } else {
          head += `<button type="button" class="btn btn-ghost btn-sm" data-accept="${block.id}"
            title="接受這段譯文；驗證提出的問題不再擋送出（改了譯文要再確認）">✔ 確認</button>`;
        }
        head += `<button type="button" class="btn btn-ghost btn-sm" data-keep-original="${block.id}">✖ 取消（用原圖）</button>`;
      }
      let body = `<div class="block-ja"><span class="muted">原文</span>　${esc(block.ja)}</div>`;
      if (block.keep_original) {
        body += `<div><span class="muted">譯文</span>　<span class="muted">${esc(block.zh)}</span></div>`;
      } else {
        body += `<div class="inline-row" style="align-items:flex-start">
            <span class="muted" style="flex:none;padding-top:9px">譯文</span>
            <textarea class="input textarea" id="review-block-${block.id}" rows="2">${esc(R.blockBuf[block.id] ?? "")}</textarea>
          </div>
          <div class="block-actions">
            ${!img.replaced ? `<label class="check-label">
              <input type="checkbox" data-include="${block.id}" ${block.included ? "checked" : ""}>
              ${block.duplicate_of_text ? "併入說明（與文字說明重複）" : "併入說明"}</label>` : ""}
            ${block.edited ? `<span class="note-warn">（已修改）</span>
              <button type="button" class="btn btn-ghost btn-sm" data-restore-block="${block.id}">↩ 還原</button>` : ""}
          </div>
          ${block.errors.map((m) => `<div class="finding-error">❌ ${esc(m)}　→ 修改上面的譯文；或按「✔ 確認」接受；或對這段按「✖ 取消（用原圖）」；或上傳翻譯圖。</div>`).join("")}`;
      }
      return `<div class="block-row${block.errors.length ? " has-error" : ""}" id="review-block-row-${block.id}">
        <div class="block-head">${head}</div>${body}</div>`;
    }).join("");
    return `<details class="blocks" ${open ? "open" : ""}>
      <summary>${esc(img.blocks_title)}</summary>${rows}</details>`;
  }

  function renderImages() {
    const d = R.data;
    let html = `<h2 class="card-title">圖片（左：上架用的圖　右：原圖；原文 ↔ 譯文對照在兩張圖下方，可直接修改）</h2>`;
    if (d.image_section) {
      html += `<div class="card">
        <div>圖片說明整體：<span class="badge ${badgeClass(d.image_section.status)}">${esc(d.image_section.badge)}</span></div>
        ${d.image_section.warnings.map((w) => `<div class="finding-warn">⚠️ ${esc(w)}</div>`).join("")}
      </div>`;
    }
    if (d.images.length === 0) {
      return html + `<div class="card">沒有已存到本機的商品圖。</div>`;
    }
    html += `<div class="card">圖片下方的原文 ↔ 譯文對照，哪一段處理得不好或不需要翻譯，就對那段按「✖ 取消（用原圖）」：圖上那段保留原本的字，其他段照常換字。整張翻得太差就把右邊的原圖拖到左邊＝整張改用原圖。也可以上傳自己翻譯好的圖（按「📤 上傳翻譯圖…」，或先點選那張圖再把檔案拖進視窗；JPG／PNG／WebP，20MB 以內）。</div>`;
    for (const img of d.images) {
      const selected = R.selectedImage === img.id;
      const note = R.imageNote && R.imageNote.id === img.id ? R.imageNote.note : null;
      html += `<div class="card review-image${selected ? " selected" : ""}" id="review-image-${img.id}"
          style="${img.has_problem ? "border-color:#e57373;box-shadow:0 0 0 2px rgba(200,30,30,.25)" : ""}">
        <div class="review-image-head">
          <span class="img-title">圖 ${img.idx}</span>
          ${img.has_problem ? `<span class="problem-label">❌ 有問題（見圖片下方紅字）</span>` : ""}
          <button type="button" class="btn btn-sm" data-select="${img.id}"
            style="background:${selected ? "#16823c" : "#8c8c8c"};border-color:transparent;color:#fff;font-weight:700">
            ${selected ? "✔ 已選取" : "選取"}</button>
          ${selected ? `<span class="selected-hint">拖放的檔案會套用到這張</span>` : ""}
          <button type="button" class="btn btn-ghost btn-sm" data-pick-upload="${img.id}">📤 上傳翻譯圖…</button>
          ${!S.platformWindows ? `<span class="muted">（此版本只能拖放）</span>` : ""}
          <button type="button" class="btn btn-ghost btn-sm" data-retranslate="${img.id}" ${busy() ? "disabled" : ""}
            title="${busy() ? "翻譯或重畫中，完成後才能重翻" : "只重翻這一張圖（呼叫 Claude 一次）；這張的譯文修改與勾選會被覆蓋，其他圖不動"}">🔁 重翻這張</button>
        </div>
        ${note ? `<div class="image-note ${noteClass(note)}">${esc(note)}</div>` : ""}
        ${img.text_judgement ? `<div class="judgement">🤖 Claude 判斷：${esc(img.text_judgement)}</div>` : ""}
        <div class="pictures">${renderLeft(img)}${renderRight(img)}</div>
        ${renderBlocks(img)}
      </div>`;
    }
    return html;
  }

  /* ── 問題子分頁 ───────────────────────────────────── */
  function issueList(title, items, cls) {
    if (items.length === 0) return "";
    return `<div class="card">
      <h3 class="${cls}">${esc(title)}</h3>
      <div class="issue-list">${items.map((issue, n) => `
        <div class="issue-row${cls === "note-warn" ? " reminder" : ""}">
          ${issue.jump ? `<button type="button" class="btn btn-ghost btn-sm" data-jump='${esc(JSON.stringify(issue.jump))}' title="捲到這段，方便查看">👉 跳到</button>` : ""}
          <div class="issue-detail">
            <span class="issue-place">${n + 1}. ${esc(issue.place)}</span>　${esc(issue.detail)}
            <div class="issue-fix">怎麼修：${esc(issue.fix)}</div>
          </div>
        </div>`).join("")}
      </div></div>`;
  }

  function renderProblems() {
    const d = R.data;
    let html = issueList(
      `❌ 還不能送出：共 ${d.issues.length} 個問題，逐一修正（或對那段按「✔ 確認」接受譯文、「✖ 取消（用原圖）」）後就能送出`,
      d.issues, "note-error");
    html += issueList(
      `⚠️ 提醒：${d.reminders.length} 段圖中文字沒找到位置，沒換成中文（可以送出；要處理就上傳自己修好的圖）`,
      d.reminders, "note-warn");
    if (d.issues.length === 0 && d.reminders.length === 0) {
      html += `<div class="card"><span class="note-ok">✅ 沒有問題，也沒有提醒</span></div>`;
    }
    return html;
  }

  /* ── 整體渲染與事件 ───────────────────────────────── */
  function render() {
    if (!R.data && !R.error) return;
    let body = "";
    if (R.data) {
      body = R.view === "text" ? renderText()
        : R.view === "images" ? renderImages()
        : renderProblems();
    }
    root().innerHTML = renderHeader() +
      `<fieldset class="plain-fieldset" ${busy() ? "disabled" : ""}>${body}</fieldset>`;
    bind();
  }

  function bind() {
    const reloadBtn = $("review-reload");
    if (reloadBtn) reloadBtn.addEventListener("click", () => reload(null));
    const submitBtn = $("review-submit");
    if (submitBtn) submitBtn.addEventListener("click", submit);
    root().querySelectorAll("[data-view]").forEach((b) =>
      b.addEventListener("click", () => { R.view = b.dataset.view; render(); }));

    root().querySelectorAll("[id^='review-text-']").forEach((el) => {
      const i = Number(el.id.slice("review-text-".length));
      el.addEventListener("input", () => {
        R.textBuf[i] = el.value;
        debounceSave(`text-${i}`, () => edit("review_edit_text", { index: i, text: R.textBuf[i] }));
      });
    });
    root().querySelectorAll("[data-restore-text]").forEach((b) =>
      b.addEventListener("click", () => {
        const i = Number(b.dataset.restoreText);
        edit("review_edit_text", { index: i, text: R.data.sections[i].raw_translation });
      }));
    root().querySelectorAll("[id^='review-block-']").forEach((el) => {
      if (!el.id.startsWith("review-block-") || el.id.startsWith("review-block-row-")) return;
      const id = Number(el.id.slice("review-block-".length));
      el.addEventListener("input", () => {
        R.blockBuf[id] = el.value;
        debounceSave(`block-${id}`, () => edit("review_edit_block", { blockId: id, zh: R.blockBuf[id] }));
      });
    });
    root().querySelectorAll("[data-restore-block]").forEach((b) =>
      b.addEventListener("click", () => {
        const id = Number(b.dataset.restoreBlock);
        const block = R.data.images.flatMap((i) => i.blocks).find((x) => x.id === id);
        if (block) edit("review_edit_block", { blockId: id, zh: block.zh_raw });
      }));
    root().querySelectorAll("[data-include]").forEach((el) =>
      el.addEventListener("change", () =>
        edit("review_include", { blockId: Number(el.dataset.include), include: el.checked })));
    root().querySelectorAll("[data-accept]").forEach((b) =>
      b.addEventListener("click", () => edit("review_accept", { blockId: Number(b.dataset.accept), accept: true })));
    root().querySelectorAll("[data-accept-off]").forEach((b) =>
      b.addEventListener("click", () => edit("review_accept", { blockId: Number(b.dataset.acceptOff), accept: false })));
    root().querySelectorAll("[data-keep-original]").forEach((b) =>
      b.addEventListener("click", () => edit("review_keep_original", { blockId: Number(b.dataset.keepOriginal), keep: true })));
    root().querySelectorAll("[data-keep-original-off]").forEach((b) =>
      b.addEventListener("click", () => edit("review_keep_original", { blockId: Number(b.dataset.keepOriginalOff), keep: false })));
    root().querySelectorAll("[data-use-original-off]").forEach((b) =>
      b.addEventListener("click", () => edit("review_use_original", { imageId: Number(b.dataset.useOriginalOff), on: false })));
    root().querySelectorAll("[data-cancel-upload]").forEach((b) =>
      b.addEventListener("click", () => edit("review_cancel_upload", { imageId: Number(b.dataset.cancelUpload) })));
    root().querySelectorAll("[data-select]").forEach((b) =>
      b.addEventListener("click", () => {
        const id = Number(b.dataset.select);
        R.selectedImage = R.selectedImage === id ? null : id;
        render();
      }));
    root().querySelectorAll("[data-pick-upload]").forEach((b) =>
      b.addEventListener("click", async () => {
        const id = Number(b.dataset.pickUpload);
        R.selectedImage = id;
        render();
        const v = await invoke("review_pick_upload", { url: R.url, imageUrls: R.urls, imageId: id });
        if (!v.cancelled) applyEditResponse(v);
      }));
    root().querySelectorAll("[data-rerender]").forEach((b) =>
      b.addEventListener("click", () => rerender(Number(b.dataset.rerender))));
    root().querySelectorAll("[data-retranslate]").forEach((b) =>
      b.addEventListener("click", () => retranslateOne(Number(b.dataset.retranslate))));
    root().querySelectorAll("[data-open-image]").forEach((el) =>
      el.addEventListener("click", () => {
        const img = R.data.images.find((i) => i.id === Number(el.dataset.openImage));
        if (!img) return;
        const path = img.use_original ? img.local_path_abs
          : (img.replacement_path_abs || img.retext_path_abs || img.local_path_abs);
        invoke("open_image_viewer", { path, title: `圖 ${img.idx}（上架用的圖）` });
      }));
    root().querySelectorAll("[data-copy-path]").forEach((el) =>
      el.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        showCopyMenu(e.clientX, e.clientY, el.dataset.copyPath);
      }));
    // 原圖拖到左邊＝整張改用原圖
    root().querySelectorAll("[data-drag-original]").forEach((el) => {
      el.addEventListener("dragstart", (e) => {
        e.dataTransfer.setData("text/plain", el.dataset.dragOriginal);
        e.dataTransfer.effectAllowed = "move";
      });
    });
    root().querySelectorAll("[data-drop-original]").forEach((el) => {
      const id = Number(el.dataset.dropOriginal);
      el.addEventListener("dragover", (e) => {
        if (e.dataTransfer.types.includes("text/plain")) {
          e.preventDefault();
          el.firstElementChild?.classList.add("drag-over");
        }
      });
      el.addEventListener("dragleave", () => el.firstElementChild?.classList.remove("drag-over"));
      el.addEventListener("drop", (e) => {
        e.preventDefault();
        el.firstElementChild?.classList.remove("drag-over");
        const dragged = Number(e.dataTransfer.getData("text/plain"));
        const img = R.data.images.find((i) => i.id === id);
        if (dragged === id && img && img.can_use_original) {
          edit("review_use_original", { imageId: id, on: true });
        }
      });
    });
    root().querySelectorAll("[data-jump]").forEach((b) =>
      b.addEventListener("click", () => jump(JSON.parse(b.dataset.jump))));
  }

  function showCopyMenu(x, y, path) {
    const menu = $("context-menu");
    menu.innerHTML = `<button type="button">📋 複製圖片</button>`;
    menu.hidden = false;
    menu.style.left = `${x}px`;
    menu.style.top = `${y}px`;
    menu.querySelector("button").addEventListener("click", async () => {
      menu.hidden = true;
      const v = await invoke("copy_image", { path });
      notify(v.note);
      render();
    });
    const close = (e) => {
      if (!menu.contains(e.target)) { menu.hidden = true; document.removeEventListener("click", close); }
    };
    document.addEventListener("click", close);
  }

  function jump(target) {
    R.focus = target;
    R.view = target.kind === "text" ? "text" : "images";
    render();
    requestAnimationFrame(() => {
      let el = null;
      if (target.kind === "text") {
        el = document.getElementById(`review-section-${target.index}`);
      } else {
        const img = R.data.images.find((i) => i.blocks.some((b) => b.id === target.id));
        if (img) el = document.getElementById(`review-image-${img.id}`);
      }
      if (el) el.scrollIntoView({ block: "start", behavior: "smooth" });
    });
  }

  async function submit() {
    if (R.submitBlock) {
      setStatus(R.submitBlock);
      if (R.data && R.data.issues.length > 0) { R.view = "problems"; render(); }
      return;
    }
    const v = await invoke("review_submit", {
      url: R.url, imageUrls: R.urls,
      hasOverrideBody: Object.prototype.hasOwnProperty.call(S.overrides, "3") ||
        Object.prototype.hasOwnProperty.call(S.overrides, 3),
    });
    if (v.ignored) { ignoredNote(); return; }
    if (v.ok) {
      S.description = v.markdown;
      window.App.syncEditorInputs();
      window.App.refreshPricing();
      window.App.markDescriptionSaved();
      if (v.review) setData(v.review);
      notify(v.status);
      render();
      window.App.refreshTranslateButtons();
    } else {
      setStatus(v.status);
    }
  }

  async function rerender(imageId) {
    const v = await invoke("review_rerender", { url: R.url, imageUrls: R.urls, imageId });
    if (v.ignored) { ignoredNote(); return; }
    if (!v.ok) { notify(v.note); render(); return; }
    R.rerendering = { imageId, idx: v.idx, started: Date.now() };
    setStatus(`⏳ 正在重畫${v.idx != null ? `圖 ${v.idx}` : "圖片"}：完成後自動重新載入`);
    clearInterval(R.rerenderTimer);
    R.rerenderTimer = setInterval(() => {
      const el = document.getElementById("rerender-note");
      if (!el || !R.rerendering) return;
      const secs = (Date.now() - R.rerendering.started) / 1000;
      const which = R.rerendering.idx != null ? `圖 ${R.rerendering.idx}` : "圖片";
      el.textContent = `⏳ 正在重畫${which}（已 ${secs.toFixed(0)} 秒）：完成後自動重新載入，期間不能重畫其他圖、送出或修改。`;
    }, 500);
    render();
    window.App.renderButtons();
  }

  function onRerenderDone(p) {
    clearInterval(R.rerenderTimer);
    R.rerendering = null;
    setStatus(p.note);
    R.imageNote = { id: p.image_id, note: p.note };
    if (R.data || R.error) reload(p.note);
    window.App.renderButtons();
  }

  async function retranslateOne(imageId) {
    const img = R.data.images.find((i) => i.id === imageId);
    if (!img) return;
    const yes = await askConfirm(`確認重翻圖 ${img.idx}`, [
      `只重翻圖 ${img.idx}（呼叫 Claude 一次，約 12 秒，會用到 Claude 額度）；其他圖不動。`,
      "這張圖的譯文修改、確認、取消（用原圖）與「併入說明」勾選會被新的翻譯覆蓋；已上傳的翻譯圖保留。",
    ], "重翻這張", "取消");
    if (!yes) { setStatus(`已取消重翻圖 ${img.idx}。`); return; }
    S.isTranslating = true;
    S.translatingJob = "images";
    S.retranslatingImage = imageId;
    setStatus(`⏳ 正在重翻圖 ${img.idx}...`);
    await invoke("start_image_translate", {
      url: R.url, imageUrls: R.urls, force: true, only: img.url,
    });
    render();
    window.App.refreshTranslateButtons();
    window.App.renderButtons();
  }

  function onTranslated(status) {
    const imageId = S.retranslatingImage;
    S.retranslatingImage = null;
    if (imageId != null && (R.data || R.error)) {
      // 單張重翻：留在圖片分頁，結果標在那張圖上方（裁示 55）
      R.view = "images";
      R.imageNote = { id: imageId, note: status };
      reload(status);
    } else {
      reset();
      if (S.tab === "review") enter();
    }
  }

  async function onDropFile(path) {
    if (R.selectedImage == null) {
      notify("⚠️ 請先點選要換的那張圖，再把檔案拖進來。");
      render();
      return;
    }
    await edit("review_upload", { imageId: R.selectedImage, path });
  }

  window.Review = {
    enter, reset, onTranslated, onRerenderDone, onDropFile,
    isRerendering: () => !!R.rerendering,
  };
})();
