// web-fill S1／S3／SEO-1／SEO-3：在 Shopify 新增商品頁填入標題、描述、售價、重量、
// 庫存、SEO 三欄、廠商／類型／標籤。
// 呼叫方式：`(<本檔內容>)(payload)`；payload = { title, html, price, weight, inventory,
// seo_title, seo_description, handle, vendor, product_type, tags, status }，
// 欄位值為 null（tags 為空陣列）表示該欄不填。
// 回傳 JSON 字串：[{ field, ok, detail }]。
// 只填不存：不點儲存／發佈（使用者裁示 1）；例外是點開「搜尋引擎產品資訊」
// 編輯區（SEO-1）與廠商／類型／標籤 popover 的選取／「新增」
// （SEO-3，皆 2026-12-13 裁示）。
// 定位方式依 docs/shopify-new-product-dom.md 與 SEO-0 探勘；任一欄失敗不影響其餘欄位。
async (payload) => {
  const results = [];
  const record = async (field, fn) => {
    try {
      const r = await fn();
      const row = { field, ok: r.ok, detail: r.detail };
      // 標籤：頁面加不進去的既有標籤，交給 Rust 等使用者存好後用 Admin API 補（使用者裁示 12-17）
      if (Array.isArray(r.manual_tags) && r.manual_tags.length > 0) row.manual_tags = r.manual_tags;
      results.push(row);
    } catch (e) {
      results.push({ field, ok: false, detail: "例外：" + e.message });
    }
  };
  const shadowQuery = (hostSel, innerSel) => {
    const host = document.querySelector(hostSel);
    if (!host) return null;
    return host.shadowRoot ? host.shadowRoot.querySelector(innerSel) : null;
  };
  // React／Polaris 受控元件：用原生 setter 設值，再派送事件（composed 才能穿出 shadow root）
  const setInputValue = (el, value) => {
    const proto =
      el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, "value").set;
    el.focus();
    setter.call(el, value);
    for (const type of ["input", "change"]) {
      el.dispatchEvent(new Event(type, { bubbles: true, composed: true }));
    }
    el.dispatchEvent(
      new FocusEvent("blur", { bubbles: false, composed: true }),
    );
    el.dispatchEvent(
      new FocusEvent("focusout", { bubbles: true, composed: true }),
    );
    return el.value === value
      ? { ok: true, detail: "讀回值：" + el.value }
      : { ok: false, detail: "讀回值不符：" + el.value };
  };

  if (payload.title !== null) {
    await record("標題", () => {
      // 兩種版面（同 probe）：shadow root 裡的，或一般 input
      const el =
        shadowQuery('s-internal-text-field[name="title"]', 'input[name="title"]') ||
        document.querySelector('input[name="title"]');
      if (!el) return { ok: false, detail: "找不到標題欄位" };
      return setInputValue(el, payload.title);
    });
  }

  // 描述的兩種版面（同 probe）：TinyMCE（2026-12-17 實測）或 contenteditable DIV（2026-12-11 實測）。
  // TinyMCE：編輯器 ID 由 React 動態產生，從固定 name 的 textarea 讀當下 ID；沒有或未初始化回 null
  const tinyEditor = () => {
    const ta = document.querySelector('textarea[name="descriptionHtml"]');
    const tm = window.tinymce;
    const ed = ta && ta.id && tm && typeof tm.get === "function" ? tm.get(ta.id) : null;
    return ed && ed.initialized ? { ed, ta } : null;
  };
  // 成功判定（S1 質詢 1）：編輯器讀回的純文字與要填的一致（忽略空白），且表單用的 textarea 值等於編輯器內容
  const fillTiny = ({ ed, ta }, html, want, plain) => {
    ed.setContent(html);
    ed.undoManager.add();
    ed.setDirty(true);
    ed.fire("input");
    ed.fire("change");
    ed.save();
    const got = ed.getContent();
    if (got.trim() === "") return { ok: false, detail: "讀回內容為空（TinyMCE）" };
    if (plain(got) !== want) {
      return { ok: false, detail: "讀回純文字不符（TinyMCE；預期 " + want.length + " 字，讀回 " + plain(got).length + " 字）" };
    }
    if (ta.value !== got) {
      return { ok: false, detail: "textarea 與編輯器內容不同（TinyMCE；textarea " + ta.value.length + " 字元，編輯器 " + got.length + " 字元）" };
    }
    return { ok: true, detail: "純文字 " + want.length + " 字一致（TinyMCE）；textarea 與編輯器皆 " + got.length + " 字元" };
  };

  if (payload.html !== null) {
    await record("描述", () => {
      const plain = (html) => {
        const tpl = document.createElement("template");
        tpl.innerHTML = html;
        return (tpl.content.textContent || "").replace(/\s+/g, "");
      };
      const want = plain(payload.html);
      if (want === "") return { ok: false, detail: "要填的描述為空" };
      const tiny = tinyEditor();
      if (tiny) return fillTiny(tiny, payload.html, want, plain);
      // contenteditable 版面：ID 後綴由 React 動態產生（實測 -rn），只用前綴找；雜湊 class 不得用來定位。
      const ed =
        document.querySelector(
          'div[id^="product-description-"][contenteditable="true"]',
        ) ||
        document.querySelector('div[role="textbox"][contenteditable="true"]');
      if (!ed || !ed.isContentEditable) {
        return { ok: false, detail: "描述編輯器（contenteditable）未就緒" };
      }
      // 成功判定（沿用 S1 質詢 1 的精神）：編輯器讀回的純文字與要填的 HTML 純文字一致（忽略空白）。
      // 這個版面沒有 textarea，改為比對編輯器 innerHTML。
      // 方法 A：全選後用 insertHTML 取代（會觸發 React 監聽的 input 事件）。
      // 方法 B：直接設 innerHTML 再派送 input 事件（insertHTML 失敗或讀回不符時的備援）。
      // 兩種方法都要經過讀回比對，不符就回失敗，不假裝成功。
      let method = "";
      ed.focus();
      const sel = window.getSelection();
      const range = document.createRange();
      range.selectNodeContents(ed);
      sel.removeAllRanges();
      sel.addRange(range);
      let inserted = false;
      try {
        inserted = document.execCommand("insertHTML", false, payload.html);
      } catch (e) {
        inserted = false;
      }
      if (inserted) method = "insertHTML";
      if (!inserted || plain(ed.innerHTML) !== want) {
        ed.innerHTML = payload.html;
        ed.dispatchEvent(
          new InputEvent("input", { bubbles: true, cancelable: true, composed: true }),
        );
        ed.dispatchEvent(new Event("change", { bubbles: true, composed: true }));
        method = inserted ? "insertHTML+innerHTML" : "innerHTML";
      }
      const got = ed.innerHTML;
      if (got.trim() === "") return { ok: false, detail: "讀回內容為空" };
      if (plain(got) !== want) {
        return {
          ok: false,
          detail:
            "讀回純文字不符（方法 " +
            method +
            "；預期 " +
            want.length +
            " 字，讀回 " +
            plain(got).length +
            " 字）",
        };
      }
      return {
        ok: true,
        detail:
          "純文字 " +
          want.length +
          " 字一致（方法 " +
          method +
          "）；編輯器 " +
          got.length +
          " 字元",
      };
    });
  }

  if (payload.price !== null) {
    await record("售價", () => {
      const el = document.querySelector('input[name="price"]');
      if (!el) return { ok: false, detail: "找不到售價欄位" };
      return setInputValue(el, payload.price);
    });
  }

  if (payload.weight !== null) {
    await record("重量", () => {
      // 兩種版面：shadow root 裡的 select，或 2026-12-17 實測的隱藏 input[name="weightUnit"]（值 KILOGRAMS）
      const unit =
        shadowQuery(
          's-internal-select#ShippingCardWeightUnit[name="weightUnit"]',
          "select",
        ) || document.querySelector('input[name="weightUnit"]');
      if (!unit) return { ok: false, detail: "找不到重量單位欄位" };
      if (unit.value !== "KILOGRAMS") {
        return {
          ok: false,
          detail: "重量單位不是公斤（目前 " + unit.value + "），未填寫",
        };
      }
      const el = document.querySelector('input[name="weight"]');
      if (!el) return { ok: false, detail: "找不到重量欄位" };
      return setInputValue(el, payload.weight);
    });
  }

  // S3（2026-12-03 使用者裁示）：庫存數量直接帶進去（61 欄 #31，預設 5）
  if (payload.inventory !== null) {
    await record("庫存", () => {
      // 兩種版面：開關標籤「已追蹤庫存」或「追蹤數量」（2026-12-17）；數量欄 name 是
      // inventoryLevels[0]（shadow root 裡）或 inventoryLevels[gid://shopify/Location/<id>]（一般 input）
      const track =
        shadowQuery('s-internal-switch[label="已追蹤庫存"]', "input") ||
        shadowQuery('s-internal-switch[label="追蹤數量"]', "input");
      if (track && !track.checked) {
        return { ok: false, detail: "「追蹤庫存數量」未開啟，未填寫數量" };
      }
      const el =
        shadowQuery(
          's-internal-number-field[name="inventoryLevels[0]"]',
          'input[type="number"]',
        ) ||
        document.querySelector('input[type="number"][name^="inventoryLevels["]');
      if (!el) return { ok: false, detail: "找不到庫存數量欄位" };
      return setInputValue(el, payload.inventory);
    });
  }

  // P2（P0 決定）：狀態改「草稿」。右側欄 s-internal-quick-activator（accessibilitylabel「狀態：啟用」），
  // 點 shadow root 的按鈕打開選單，再點 value=DRAFT 選項 shadow root 裡的列；讀回標籤確認（2026-12-24 實測）
  if (payload.status) {
    await record("狀態", async () => {
      const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
      const qa = document.querySelector('s-internal-quick-activator[accessibilitylabel^="狀態"]');
      if (!qa) return { ok: false, detail: "找不到狀態欄位" };
      const picker = qa.querySelector("s-internal-single-picker");
      const opt = picker && picker.querySelector('s-internal-picker-option[value="' + payload.status + '"]');
      if (!opt) return { ok: false, detail: "狀態選單沒有 " + payload.status + " 選項" };
      const want = (opt.lastChild && opt.lastChild.textContent || "").trim();
      if (picker.value !== payload.status) {
        const btn = qa.shadowRoot && qa.shadowRoot.querySelector("button");
        if (!btn) return { ok: false, detail: "找不到狀態按鈕" };
        btn.click();
        await sleep(800);
        const row = opt.shadowRoot && opt.shadowRoot.querySelector("[role=row],div");
        (row || opt).click();
        await sleep(800);
      }
      const label = qa.getAttribute("accessibilitylabel") || "";
      if (picker.value === payload.status && label.endsWith(want)) {
        return { ok: true, detail: label };
      }
      return { ok: false, detail: "改成「" + want + "」沒有成功（目前：" + label + "），請手動改成草稿再儲存" };
    });
  }

  // SEO-1：「搜尋引擎產品資訊」區塊。先限定在該 region 內點鉛筆「編輯」展開，
  // 再以標籤文字（頁面標題／Meta 描述／網址控制代碼）定位欄位（SEO-0 探勘）。
  const deepAll = (root, out) => {
    for (const el of root.querySelectorAll("*")) {
      out.push(el);
      if (el.shadowRoot) deepAll(el.shadowRoot, out);
    }
    return out;
  };
  const labelOf = (el) =>
    (el.getAttribute && (el.getAttribute("aria-label") || "")) || "";
  // 2026-12-17 版面：三欄在 s-internal-text-field／text-area 的 shadow root 裡，label 的 for 都是 P0-0
  // （每個 shadow root 各自編號），照 for 找會拿錯欄；欄位 name 固定，先照 name 找
  const SEO_NAMES = { 頁面標題: "seoTitle", "Meta 描述": "seoDescription", 網址控制代碼: "handle" };
  const findByLabel = (label) => {
    const els = deepAll(document, []);
    const name = SEO_NAMES[label];
    const byName =
      name &&
      els.find(
        (el) =>
          (el.tagName === "INPUT" || el.tagName === "TEXTAREA") &&
          el.getAttribute("name") === name,
      );
    if (byName) return byName;
    const direct = els.find(
      (el) =>
        (el.tagName === "INPUT" || el.tagName === "TEXTAREA") &&
        labelOf(el) === label,
    );
    if (direct) return direct;
    for (const lab of els.filter((el) => el.tagName === "LABEL")) {
      if ((lab.textContent || "").trim() !== label) continue;
      const forId = lab.getAttribute("for");
      if (forId) {
        const byId = els.find((el) => el.id === forId);
        if (byId) return byId;
      }
      const inner = lab.querySelector("input, textarea");
      if (inner) return inner;
      // 標籤與欄位同層：往上找最近容器內的 input/textarea
      let node = lab.parentElement;
      for (let depth = 0; node && depth < 4; depth++, node = node.parentElement) {
        const cand = node.querySelector("input, textarea");
        if (cand) return cand;
      }
    }
    return null;
  };
  const seoWanted = [
    ["SEO 標題", "頁面標題", payload.seo_title],
    ["SEO 描述", "Meta 描述", payload.seo_description],
    ["Handle", "網址控制代碼", payload.handle],
  ].filter(([, , v]) => v !== null && v !== undefined);
  if (seoWanted.length > 0) {
    let expandError = null;
    try {
      if (!findByLabel("頁面標題")) {
        const els = deepAll(document, []);
        // 標題是 H1～H6，或 2026-12-17 版面的 s-internal-heading
        const heading = els.find(
          (el) => (el.textContent || "").trim() === "搜尋引擎產品資訊" &&
            (/^H[1-6]$/.test(el.tagName) || el.tagName === "S-INTERNAL-HEADING"),
        );
        if (!heading) throw new Error("找不到「搜尋引擎產品資訊」區塊");
        let region = heading;
        for (let depth = 0; region && depth < 8; depth++, region = region.parentElement) {
          // 2026-12-17 版面：「編輯」按鈕在 s-internal-button 的 shadow root 裡，要往 shadow 裡找
          const btn = deepAll(region, []).find(
            (b) => b.tagName === "BUTTON" &&
              (labelOf(b) === "編輯" || (b.textContent || "").trim() === "編輯"),
          );
          if (btn) {
            btn.click();
            break;
          }
          if (depth === 7) throw new Error("找不到搜尋引擎區塊的「編輯」按鈕");
        }
        // 等欄位展開（最多 3 秒）
        for (let i = 0; i < 30 && !findByLabel("頁面標題"); i++) {
          await new Promise((r) => setTimeout(r, 100));
        }
        if (!findByLabel("頁面標題")) throw new Error("點了編輯但 SEO 欄位未展開");
      }
    } catch (e) {
      expandError = e.message;
    }
    for (const [field, label, value] of seoWanted) {
      await record(field, () => {
        if (expandError) return { ok: false, detail: expandError };
        const el = findByLabel(label);
        if (!el) return { ok: false, detail: "找不到「" + label + "」欄位" };
        const r = setInputValue(el, value);
        if (!r.ok && field === "Handle") {
          // Shopify 因重複自動改值：照實回報，不算成功也不算失敗的標註由 detail 呈現
          return {
            ok: false,
            detail: "Handle 被 Shopify 改為「" + el.value + "」（預期「" + value + "」），請檢查是否與既有商品重複",
          };
        }
        return r;
      });
    }
  }

  // SEO-3：廠商／類型／標籤是搜尋下拉欄位（SEO-0 探勘）：觸發按鈕開 popover，
  // 內含 searchbox（placeholder「搜尋或新增廠商/產品類型/標籤」）；輸入值後
  // 選既有選項，或等「新增「值」」按鈕出現再點建立。只設文字存不進去
  // （2026-12-03 實測），必須真的點選；點完讀回欄位文字驗證，失敗逐欄回報。
  const waitFor = async (fn, ms) => {
    const deadline = Date.now() + ms;
    for (;;) {
      const v = fn();
      if (v) return v;
      if (Date.now() >= deadline) return null;
      await new Promise((r) => setTimeout(r, 100));
    }
  };
  const deepText = (el) => {
    let text = el.textContent || "";
    if (el.shadowRoot) {
      for (const child of el.shadowRoot.children) text += " " + deepText(child);
    }
    for (const child of el.children || []) {
      if (child.shadowRoot) text += " " + deepText(child);
    }
    return text;
  };
  const pressEscape = (el) => {
    for (const target of [el, document]) {
      if (!target) continue;
      target.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Escape",
          code: "Escape",
          bubbles: true,
          composed: true,
        }),
      );
    }
  };
  // 搜尋框設值不派 blur（失焦可能關掉 popover）
  const setSearchValue = (el, value) => {
    const setter = Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    ).set;
    el.focus();
    setter.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    el.dispatchEvent(new Event("change", { bubbles: true, composed: true }));
  };
  const findSearchBox = (placeholderWords) =>
    deepAll(document, []).find(
      (el) =>
        el.tagName === "INPUT" &&
        placeholderWords.some((w) =>
          (el.getAttribute("placeholder") || "").includes(w),
        ),
    ) || null;
  // 2026-12-17 版面：每欄的搜尋框各在自己的 s-internal-single-picker／multi-picker 裡；
  // 選項只在這個範圍找（「精選團購」同時是類型的選項，不限範圍會點到類型那邊）
  // U1（12-24 實測）：標籤搜尋框到 s-internal-multi-picker 要爬 7 層，原本只爬 6 層找不到，
  // 退回整頁找就點到類別欄的「電動牙刷」按鈕；放寬到 PICKER_CLIMB_MAX，找不到就直接回報失敗
  const PICKER_CLIMB_MAX = 20;
  const pickerOf = (host) => {
    let node = host;
    for (let i = 0; node && i < PICKER_CLIMB_MAX; i++) {
      if (/^S-INTERNAL-(SINGLE|MULTI)-PICKER$/.test(node.tagName)) return node;
      node = node.parentElement || (node.getRootNode && node.getRootNode().host);
    }
    return null;
  };
  const findOption = (value, scope) => {
    // 2026-12-17 版面：既有值是 s-internal-picker-option，「新增「值」」是 s-internal-picker-action
    const els = deepAll(scope || document, []).filter((el) =>
      ["BUTTON", "LI", "S-INTERNAL-PICKER-OPTION", "S-INTERNAL-PICKER-ACTION"].includes(el.tagName) ||
      ["option", "menuitem", "button"].includes(el.getAttribute("role") || ""),
    );
    const text = (el) => (el.textContent || "").trim();
    // 既有值精確比對優先（避免選到含此字串的另一個值），再找「新增「值」」
    return (
      els.find((el) => text(el) === value) ||
      els.find(
        (el) =>
          text(el) === "新增「" + value + "」" ||
          (text(el).startsWith("新增") && text(el).includes("「" + value + "」")),
      ) ||
      null
    );
  };
  // 欄位目前顯示的值是否含 value（2026-12-17 版面）：廠商／類型是 s-internal-single-picker（.value），
  // 標籤是 s-internal-multi-picker-field（已選的標籤是文字）。picker 裡的「新增「值」」選項也含 value，
  // 讀文字時要排除選項，不然沒選上也會判成功
  const pickerShows = (label, value) => {
    const els = deepAll(document, []);
    const single = els.find(
      (el) => el.tagName === "S-INTERNAL-SINGLE-PICKER" && el.getAttribute("accessibilitylabel") === label,
    );
    if (single && single.value === value) return true;
    const textOutsideOptions = (root) => {
      let text = "";
      for (const node of root.childNodes) {
        if (node.nodeType === 3) text += node.textContent;
        else if (node.nodeType === 1 && !/^S-INTERNAL-PICKER-(OPTION|ACTION)$/.test(node.tagName)) {
          text += textOutsideOptions(node);
        }
      }
      return text;
    };
    return els.some(
      (el) => el.tagName === "S-INTERNAL-MULTI-PICKER-FIELD" && el.getAttribute("label") === label &&
        textOutsideOptions(el).includes(value),
    );
  };
  // 在一個搜尋下拉欄位選（或新增）一個值；label 是欄位標籤，placeholderWords
  // 是 popover 搜尋框 placeholder 會含的字（類型欄 placeholder 是「產品類型」）
  const pickSearchField = async (label, placeholderWords, value) => {
    const host =
      document.querySelector('s-internal-search-field[label="' + label + '"]') ||
      deepAll(document, []).find((el) => labelOf(el) === label);
    if (!host) return { ok: false, detail: "找不到「" + label + "」欄位" };
    const shows = () => pickerShows(label, value) || deepText(host).includes(value);
    if (shows()) {
      return { ok: true, detail: "已有「" + value + "」" };
    }
    let box = findSearchBox(placeholderWords);
    if (!box) {
      const trigger =
        (host.shadowRoot &&
          host.shadowRoot.querySelector("button, input")) ||
        host.querySelector("button, input") ||
        host;
      trigger.click();
      box = await waitFor(() => findSearchBox(placeholderWords), 2000);
      if (!box) {
        return { ok: false, detail: "點了「" + label + "」但搜尋框未出現" };
      }
    }
    const picker = pickerOf(box);
    if (!picker) {
      // 不在整頁找：會點到別欄（類別、類型）同名的按鈕或選項
      pressEscape(box);
      return { ok: false, detail: "找不到「" + label + "」的選項清單，沒有點選任何東西，請手動加「" + value + "」" };
    }
    setSearchValue(box, value);
    const option = await waitFor(() => findOption(value, picker), 2500);
    if (!option) {
      pressEscape(box);
      return {
        ok: false,
        detail: "輸入「" + value + "」後找不到既有選項也沒有「新增」按鈕",
      };
    }
    // 2026-12-17 版面的既有標籤（s-internal-picker-option）：程式點選或按 Enter 只會打勾、不會加進欄位
    // （實測，Sidekick 也確認沒有官方支援的寫法）。使用者裁示（12-17）：存不進去就不存，留給人工加
    if (label === "標籤" && option.tagName === "S-INTERNAL-PICKER-OPTION") {
      setSearchValue(box, "");
      pressEscape(box);
      return { ok: false, manual: true, detail: "店裡已有此標籤，新版頁面無法自動加入，請手動加" };
    }
    option.click();
    // 標籤 popover 選完可能還開著；Escape 關閉後讀回欄位文字驗證
    await new Promise((r) => setTimeout(r, 200));
    pressEscape(box);
    const shown = await waitFor(() => shows() || null, 1500);
    if (!shown) {
      return {
        ok: false,
        detail: "已點選「" + value + "」但欄位讀回不到，請檢查是否真的選上",
      };
    }
    return { ok: true, detail: "已選「" + value + "」" };
  };
  if (payload.vendor) {
    await record("廠商", () =>
      pickSearchField("廠商", ["搜尋或新增廠商"], payload.vendor),
    );
  }
  if (payload.product_type) {
    await record("類型", () =>
      pickSearchField(
        "類型",
        ["搜尋或新增產品類型", "搜尋或新增類型"],
        payload.product_type,
      ),
    );
  }
  if (Array.isArray(payload.tags) && payload.tags.length > 0) {
    await record("標籤", async () => {
      const done = [];
      const failed = [];
      const manual = [];
      for (const tag of payload.tags) {
        const r = await pickSearchField("標籤", ["搜尋或新增標籤"], tag);
        if (r.ok) done.push(tag);
        else if (r.manual) manual.push(tag);
        else failed.push(tag + "（" + r.detail + "）");
      }
      if (failed.length === 0 && manual.length === 0) {
        return { ok: true, detail: "已選 " + done.length + " 個：" + done.join("、") };
      }
      if (failed.length === 0) {
        // 只差既有標籤：不算失敗，存好後由程式用 Admin API 補上
        return {
          ok: true,
          detail: "已選 " + done.length + " 個；店裡已有的標籤（" + manual.join("、") + "）頁面加不進去，按儲存後程式會自動補上",
          manual_tags: manual,
        };
      }
      const parts = ["成功 " + done.length + " 個"];
      if (manual.length > 0) parts.push("店裡已有的標籤（" + manual.join("、") + "）按儲存後程式會自動補上");
      parts.push("失敗：" + failed.join("、"));
      return { ok: false, detail: parts.join("；"), manual_tags: manual };
    });
  }

  return JSON.stringify(results);
};
