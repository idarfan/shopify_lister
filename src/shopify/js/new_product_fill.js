// web-fill S1／S3：在 Shopify 新增商品頁填入標題、描述、售價、重量、庫存。
// 呼叫方式：`(<本檔內容>)(payload)`；payload = { title, html, price, weight, inventory }，
// 欄位值為 null 表示該欄不填。回傳 JSON 字串：[{ field, ok, detail }]。
// 只填值，不點任何按鈕（使用者裁示 1：只填不存）。
// 定位方式依 docs/shopify-new-product-dom.md；任一欄失敗不影響其餘欄位。
(payload) => {
  const results = [];
  const record = (field, fn) => {
    try {
      const r = fn();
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
    const setter = Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    ).set;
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
    record("標題", () => {
      const el = shadowQuery(
        's-internal-text-field[name="title"]',
        'input[name="title"]',
      );
      if (!el) return { ok: false, detail: "找不到標題欄位" };
      return setInputValue(el, payload.title);
    });
  }

  if (payload.html !== null) {
    record("描述", () => {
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
    record("售價", () => {
      const el = document.querySelector('input[name="price"]');
      if (!el) return { ok: false, detail: "找不到售價欄位" };
      return setInputValue(el, payload.price);
    });
  }

  if (payload.weight !== null) {
    record("重量", () => {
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
    record("庫存", () => {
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

  return JSON.stringify(results);
};
