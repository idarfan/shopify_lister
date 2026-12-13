// web-fill S1／S3／SEO-1：在 Shopify 新增商品頁填入標題、描述、售價、重量、庫存、SEO 三欄。
// 呼叫方式：`(<本檔內容>)(payload)`；payload = { title, html, price, weight, inventory,
// seo_title, seo_description, handle }，欄位值為 null 表示該欄不填。
// 回傳 JSON 字串：[{ field, ok, detail }]。
// 只填不存：不點儲存／發佈（使用者裁示 1）；唯一例外是點開「搜尋引擎產品資訊」
// 編輯區（SEO-1，2026-12-13 裁示）。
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

  return JSON.stringify(results);
};
