//! P3.5 測試共用：照 2026-12-25 實際狀況做的本機紀錄與線上現況（4 件後台改過的商品＋本機沒有紀錄的鈦杯）。

use rusqlite::{params, Connection};

use crate::category::Category;
use crate::listing_sync::{Online, Target};

/// (商品 ID 數字, ASIN, 本機 id, 本機網址, 本機舊網址代碼, 本機手動欄位, 線上網址代碼, 線上廠商, 線上類別短碼)
pub(crate) type Item = (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str);

pub(crate) const FOUR: [Item; 4] = [
    ("15667598721272", "B07WPDDKGT", "1797851206", "https://www.amazon.co.jp/gp/product/B07WPDDKGT/ref=sw_img_1?",
     "mitsubishi-led-lantern-flashlight-ipx4-b07wpddkgt", "{}", "mitsubishi-led-lantern-flashlight-ipx4", "三菱電機", "ha-15-16-1-3"),
    ("15649178517752", "B0HFJBNHFL", "1797518518", "https://www.amazon.co.jp/gp/product/B0HFJBNHFL/ref=ox_sc_act",
     "vireon-bear-spray-300ml-outdoor-b0hfjbnhfl", "{}", "vireon-bear-spray-300ml-outdoor", "Vireon", "ma-2-2-4"),
    ("15614887395576", "B0DGLNL2H1", "1796985083", "https://www.amazon.co.jp/dp/B0DGLNL2H1?ref=ppx_yo2ov_dt_b_fe",
     "kumano-makeup-brush-set-koyudo-b0dglnl2h1", r#"{"3":"<p>x</p>","4":"我的商店"}"#, "kumano-makeup-brush-set-koyudo", "晃祐堂", "hb-3-2-5-1-9"),
    ("15599518908664", "B0G2HHNF2D", "1796741797", "https://www.amazon.co.jp/dp/B0G2HHNF2D/ref=sspa_dk_detail_4?",
     "sensereo-bastion-carbon-monoxide-detector-camping-b0g2hhnf2d", r#"{"4":"Bastion","44":"t"}"#, "sensereo-bastion-carbon-monoxide-detector-camping", "Sensereo", "hg-7-7-1"),
];

pub(crate) const CUP: (&str, &str) = ("15549003497720", "B0CUPCUP01");

pub(crate) fn gid(num: &str) -> String {
    format!("gid://shopify/Product/{}", num)
}

pub(crate) fn targets() -> Vec<Target> {
    let mut t: Vec<Target> = FOUR.iter().map(|i| Target { product_gid: gid(i.0), asin: i.1.into() }).collect();
    t.push(Target { product_gid: gid(CUP.0), asin: CUP.1.into() });
    t
}

pub(crate) fn category(short: &str) -> Category {
    Category {
        id: format!("gid://shopify/TaxonomyCategory/{}", short),
        name: format!("末端-{}", short),
        full_name: format!("上層 > 末端-{}", short),
        is_leaf: true,
    }
}

pub(crate) fn online() -> Vec<Online> {
    let mut o: Vec<Online> = FOUR
        .iter()
        .map(|i| Online { product_gid: gid(i.0), handle: i.6.into(), vendor: i.7.into(), category: Some(category(i.8)), barcode: String::new() })
        .collect();
    o.push(Online { product_gid: gid(CUP.0), handle: "titanium-mug-tsubame-sanjo-pykes-peak".into(), vendor: "PYKES PEAK".into(), category: None, barcode: String::new() });
    o
}

pub(crate) fn fresh_db(name: &str) -> Connection {
    let dir = std::env::temp_dir().join(format!("listing_sync_{}_{}", name, crate::test_dirs::run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    crate::db::open_db(&dir.join("t.db")).unwrap()
}

/// 寫入 4 件的本機舊紀錄；化妝刷另有網址關鍵字列（實際值帶 -pink）
pub(crate) fn seed(conn: &Connection) {
    for i in FOUR {
        conn.execute(
            "INSERT INTO listed_products (id, amazon_url, title, description_text, price_jpy, multiplier, weight_kg,
                forwarding_fee_twd, domestic_shipping_twd, final_price_twd, image_urls_json, updated_at, field_overrides_json, shopify_handle)
             VALUES (?1, ?2, 't', 'd', 1, 1, 1, 1, 1, 1, '[]', '2026-12-21 19:06:46', ?3, ?4)",
            params![i.2, i.3, i.5, i.4],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO product_seo (product_key, title_zh, seo_title, seo_description, handle_keywords, tags_json)
         VALUES ('https://www.amazon.co.jp/dp/B0DGLNL2H1', 't', 's', 'd', 'kumano-makeup-brush-set-koyudo-pink', '[]')",
        [],
    )
    .unwrap();
}
