// Amazon 商品頁原始資料擷取（只讀 DOM，不呼叫 Amazon API）。規格：SPEC-amazon-scraper.md。
// 只回傳原始資料，挑圖、排除雜訊、組說明、解析重量都在 Rust（src/amazon/parse.rs），方便單元測試。
(() => {
  const clean = (s) => (s || "").replace(/\s+/g, " ").trim();
  const titleEl = document.getElementById("productTitle");
  // 價格：「1回限りの購入」（#corePrice_feature_div）優先，不取定期おトク便（sns）的價格。
  // 同時有定期便時，1 回限り那列預設收合，innerText 會是空字串，所以一律讀 textContent；
  // 依序找第一個含數字的候選（有些 .a-offscreen 只有空白）。
  const PRICE_SELECTORS = [
    "#corePrice_feature_div .apex-pricetopay-value .a-offscreen",
    "#corePrice_feature_div .apex-pricetopay-value .a-price-whole",
    "#corePriceDisplay_desktop_feature_div .priceToPay .a-price-whole",
    "#corePrice_feature_div .a-price-whole",
    "#corePriceDisplay_desktop_feature_div .a-price-whole",
    ".a-price .a-offscreen",
  ];
  const SUBSCRIPTION_SCOPE = "#subscriptionPrice, [id^='sns'], [id^='ppd_sns']";
  let price_text = "";
  for (const sel of PRICE_SELECTORS) {
    const hit = Array.from(document.querySelectorAll(sel))
      .filter((el) => !el.closest(SUBSCRIPTION_SCOPE))
      .map((el) => clean(el.textContent))
      .find((t) => /\d/.test(t));
    if (hit) {
      price_text = hit;
      break;
    }
  }

  // 1. 圖庫：ImageBlockATF 的 'colorImages': { 'initial': [...] }（目前選定款式）
  let gallery = [];
  for (const s of document.querySelectorAll("script")) {
    const t = s.textContent || "";
    const i = t.indexOf("'colorImages'");
    if (i < 0) continue;
    const j = t.indexOf("'initial'", i);
    const k = j < 0 ? -1 : t.indexOf("[", j);
    if (k < 0) continue;
    let depth = 0,
      end = -1;
    for (let p = k; p < t.length; p++) {
      if (t[p] === "[") depth++;
      else if (t[p] === "]") {
        depth--;
        if (depth === 0) {
          end = p;
          break;
        }
      }
    }
    try {
      gallery = JSON.parse(t.slice(k, end + 1))
        .map((x) => x.hiRes || x.large || "")
        .filter(Boolean);
    } catch (_) {
      gallery = [];
    }
    if (gallery.length) break;
  }

  // 1b. 退路：只看主圖區
  const main_image = [];
  const mainImg = document.querySelector("#imgTagWrapperId img, #landingImage");
  if (mainImg) {
    main_image.push(mainImg.getAttribute("data-old-hires") || "");
    try {
      const dyn = JSON.parse(
        mainImg.getAttribute("data-a-dynamic-image") || "{}",
      );
      const best = Object.entries(dyn).sort(
        (a, b) => b[1][0] * b[1][1] - a[1][0] * a[1][1],
      )[0];
      if (best) main_image.push(best[0]);
    } catch (_) {}
  }

  // 1c. A+「メーカーによる説明」：延遲載入，真網址在 data-src
  const aplusRoot = document.querySelector("#aplus_feature_div");
  const aplus = aplusRoot
    ? Array.from(aplusRoot.querySelectorAll("img")).map(
        (img) => img.getAttribute("data-src") || img.getAttribute("src") || "",
      )
    : [];

  // 2. 說明與規格（原始列，鍵值未過濾）
  const bullets = Array.from(
    document.querySelectorAll("#feature-bullets ul li span.a-list-item"),
  )
    .map((el) => el.innerText.trim())
    .filter((t) => t.length > 0);
  const spec_rows = [];
  for (const tr of document.querySelectorAll(
    "#productOverview_feature_div table tr, .po-table tr",
  )) {
    const tds = tr.querySelectorAll("td");
    if (tds.length >= 2)
      spec_rows.push([clean(tds[0].innerText), clean(tds[1].innerText)]);
  }
  for (const tr of document.querySelectorAll(
    // 新版面（voyager）「商品詳細」：#item_details 的 table.a-keyvalue，側邊面板另有一份同內容（重複鍵由 Rust 去重）
    "#prodDetails table tr, #productDetails_techSpec_section_1 tr, #productDetails_detailBullets_sections1 tr, " +
      "#voyagerAccordian_feature_div table.a-keyvalue tr, #voyagerSideSheet_feature_div table.prodDetTable tr",
  )) {
    const th = tr.querySelector("th");
    const tds = tr.querySelectorAll("td");
    if (th && tds.length >= 1)
      spec_rows.push([clean(th.innerText), clean(tds[0].innerText)]);
    else if (tds.length >= 2)
      spec_rows.push([clean(tds[0].innerText), clean(tds[1].innerText)]);
  }
  for (const span of document.querySelectorAll(
    "#detailBullets_feature_div ul li span.a-list-item",
  )) {
    const spans = span.querySelectorAll("span");
    if (spans.length >= 2)
      spec_rows.push([clean(spans[0].innerText), clean(spans[1].innerText)]);
  }
  const sizeEl = document.querySelector(
    "#variation_size_name .selection, #inline-twister-expanded-dimension-text-size_name",
  );
  const descEl = document.querySelector("#productDescription");

  // 3. 重量退路：頁面文字中含重量關鍵字的行（規格表沒有時才用）
  const weight_lines = (document.body.innerText || "")
    .split("\n")
    .filter((l) => /商品の重量|梱包サイズ|重量/.test(l) && l.length < 200)
    .slice(0, 20);

  return JSON.stringify({
    title: titleEl ? titleEl.innerText.trim() : "",
    price_text,
    gallery,
    main_image: main_image.filter(Boolean),
    aplus,
    bullets,
    spec_rows,
    size_label: sizeEl ? clean(sizeEl.innerText) : "",
    description: descEl ? descEl.innerText.trim() : "",
    weight_lines,
  });
})();
