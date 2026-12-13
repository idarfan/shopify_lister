// web-fill S1／S3／SEO-1／SEO-3：在 Shopify 新增商品頁填入標題、描述、售價、重量、
// 庫存、SEO 三欄、廠商／類型／標籤。
// 呼叫方式：`(<本檔內容>)(payload)`；payload = { title, html, price, weight, inventory,
// seo_title, seo_description, handle, vendor, product_type, tags }，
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
      results.push({ field, ok: r.ok, detail: r.detail });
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
      const el = shadowQuery(
        's-internal-text-field[name="title"]',
        'input[name="title"]',
      );
      if (!el) return { ok: false, detail: "找不到標題欄位" };
      return setInputValue(el, payload.title);
    });
  }

  if (payload.html !== null) {
    await record("描述", () => {
      // 2026-12-11：Shopify 已移除 TinyMCE，描述編輯器是 contenteditable DIV。
      // ID 後綴由 React 動態產生（實測 -rn），只用前綴找；雜湊 class 不得用來定位。
      const ed =
        document.querySelector(
          'div[id^="product-description-"][contenteditable="true"]',
        ) ||
        document.querySelector('div[role="textbox"][contenteditable="true"]');
      if (!ed || !ed.isContentEditable) {
        return { ok: false, detail: "描述編輯器（contenteditable）未就緒" };
      }
      // 成功判定（沿用 S1 質詢 1 的精神）：編輯器讀回的純文字與要填的 HTML 純文字一致（忽略空白）。
      // TinyMCE 時代還要比對 textarea 值，現在沒有 textarea，改為比對編輯器 innerHTML。
      const plain = (html) => {
        const tpl = document.createElement("template");
        tpl.innerHTML = html;
        return (tpl.content.textContent || "").replace(/\s+/g, "");
      };
      const want = plain(payload.html);
      if (want === "") return { ok: false, detail: "要填的描述為空" };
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
      const unit = shadowQuery(
        's-internal-select#ShippingCardWeightUnit[name="weightUnit"]',
        "select",
      );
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
      const track = shadowQuery(
        's-internal-switch[label="已追蹤庫存"]',
        "input",
      );
      if (track && !track.checked) {
        return { ok: false, detail: "「已追蹤庫存」未開啟，未填寫數量" };
      }
      const el = shadowQuery(
        's-internal-number-field[name="inventoryLevels[0]"]',
        'input[type="number"]',
      );
      if (!el) return { ok: false, detail: "找不到庫存數量欄位" };
      return setInputValue(el, payload.inventory);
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
  const findByLabel = (label) => {
    const els = deepAll(document, []);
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
        const heading = els.find(
          (el) => (el.textContent || "").trim() === "搜尋引擎產品資訊" &&
            /^H[1-6]$/.test(el.tagName),
        );
        if (!heading) throw new Error("找不到「搜尋引擎產品資訊」區塊");
        let region = heading;
        for (let depth = 0; region && depth < 8; depth++, region = region.parentElement) {
          const btn = [...region.querySelectorAll("button")].find(
            (b) => labelOf(b) === "編輯" || (b.textContent || "").trim() === "編輯",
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
  const findOption = (value) => {
    const els = deepAll(document, []).filter((el) =>
      ["BUTTON", "LI"].includes(el.tagName) ||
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
  // 在一個搜尋下拉欄位選（或新增）一個值；label 是欄位標籤，placeholderWords
  // 是 popover 搜尋框 placeholder 會含的字（類型欄 placeholder 是「產品類型」）
  const pickSearchField = async (label, placeholderWords, value) => {
    const host =
      document.querySelector('s-internal-search-field[label="' + label + '"]') ||
      deepAll(document, []).find((el) => labelOf(el) === label);
    if (!host) return { ok: false, detail: "找不到「" + label + "」欄位" };
    if (deepText(host).includes(value)) {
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
    setSearchValue(box, value);
    const option = await waitFor(() => findOption(value), 2500);
    if (!option) {
      pressEscape(box);
      return {
        ok: false,
        detail: "輸入「" + value + "」後找不到既有選項也沒有「新增」按鈕",
      };
    }
    option.click();
    // 標籤 popover 選完可能還開著；Escape 關閉後讀回欄位文字驗證
    await new Promise((r) => setTimeout(r, 200));
    pressEscape(box);
    const shown = await waitFor(
      () => deepText(host).includes(value) || null,
      1500,
    );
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
      for (const tag of payload.tags) {
        const r = await pickSearchField("標籤", ["搜尋或新增標籤"], tag);
        if (r.ok) done.push(tag);
        else failed.push(tag + "（" + r.detail + "）");
      }
      if (failed.length === 0) {
        return { ok: true, detail: "已選 " + done.length + " 個：" + done.join("、") };
      }
      return {
        ok: false,
        detail:
          "成功 " + done.length + " 個；失敗：" + failed.join("、"),
      };
    });
  }

  return JSON.stringify(results);
};
