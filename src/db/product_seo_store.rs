//! SEO 翻譯產出存取（SEO 規格第 4 節 product_seo 表）。

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

#[derive(Debug, Clone, PartialEq)]
pub struct ProductSeo {
    pub title_zh: String,
    pub seo_title: String,
    pub seo_description: String,
    pub handle_keywords: String,
    pub tags: Vec<String>,
}

pub fn save_product_seo(conn: &Connection, product_key: &str, seo: &ProductSeo, model: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO product_seo (product_key, title_zh, seo_title, seo_description, handle_keywords, tags_json, model)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(product_key) DO UPDATE SET
            title_zh = excluded.title_zh,
            seo_title = excluded.seo_title,
            seo_description = excluded.seo_description,
            handle_keywords = excluded.handle_keywords,
            tags_json = excluded.tags_json,
            model = excluded.model,
            updated_at = datetime('now', 'localtime')",
        params![
            product_key,
            seo.title_zh.trim(),
            seo.seo_title.trim(),
            seo.seo_description.trim(),
            seo.handle_keywords.trim(),
            serde_json::to_string(&seo.tags)?,
            model
        ],
    )
    .context("寫入 product_seo 失敗")?;
    Ok(())
}

pub fn load_product_seo(conn: &Connection, product_key: &str) -> Result<Option<ProductSeo>> {
    let row = conn
        .query_row(
            "SELECT title_zh, seo_title, seo_description, handle_keywords, tags_json
             FROM product_seo WHERE product_key = ?1",
            params![product_key],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()
        .context("讀取 product_seo 失敗")?;
    Ok(row.map(|(title_zh, seo_title, seo_description, handle_keywords, tags_json)| ProductSeo {
        title_zh,
        seo_title,
        seo_description,
        handle_keywords,
        tags: serde_json::from_str(&tags_json).unwrap_or_default(),
    }))
}

/// 組 61 欄/CSV/網頁填寫共用的 SeoInputs：product_seo＋圖片標題譯文（讀不到走備援）
pub fn seo_inputs(conn: &Connection, source_url: &str, image_urls: &[String]) -> crate::models::SeoInputs {
    let key = crate::models::normalize_amazon_url(source_url);
    let seo = load_product_seo(conn, &key).ok().flatten();
    let image_titles = crate::db::image_text_store::image_titles(conn, &key, image_urls).unwrap_or_default();
    // 裁示 73：商品頁開場白，product_seo 沒資料也要讀；讀取失敗當成沒有（描述照舊）
    let opener = crate::db::opener_store::load_opener(conn, &key)
        .ok()
        .flatten()
        .and_then(|row| crate::translate::opener_shop::shop_opener(row.effective()));
    let vendor_sources = crate::db::vendor_store::raw_vendor_sources(conn, &key);
    let vendor_aliases = crate::db::vendor_store::vendor_aliases(conn);
    // P2：讀取失敗當成沒選（#05 留空），選擇器那邊會顯示錯誤
    let category = crate::db::category_store::load_category(conn, &key).ok().flatten();
    match seo {
        Some(s) => crate::models::SeoInputs {
            title_zh: Some(s.title_zh),
            seo_title: Some(s.seo_title),
            seo_description: Some(s.seo_description),
            handle_keywords: Some(s.handle_keywords),
            tags: s.tags,
            image_titles,
            opener,
            vendor_sources,
            vendor_aliases,
            category,
        },
        None => crate::models::SeoInputs { image_titles, opener, vendor_sources, vendor_aliases, category, ..Default::default() },
    }
}

/// SEO 驗證不合格時清掉舊產出，61 欄走備援（規格：不合格整段標 failed、走備援）
pub fn delete_product_seo(conn: &Connection, product_key: &str) -> Result<()> {
    conn.execute("DELETE FROM product_seo WHERE product_key = ?1", params![product_key])
        .context("刪除 product_seo 失敗")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_load_delete_roundtrip_and_old_db_without_seo() {
        let dir = std::env::temp_dir().join(format!("seo_store_test_{}", crate::test_dirs::run_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open_db(&dir.join("t.db")).unwrap();
        // 舊資料沒有 product_seo 列：讀不到、不報錯
        assert_eq!(load_product_seo(&conn, "k").unwrap(), None);
        let seo = ProductSeo {
            title_zh: "濾水壺".into(),
            seo_title: "濾水壺推薦".into(),
            seo_description: "說明".into(),
            handle_keywords: "water-filter-pitcher".into(),
            tags: vec!["濾水壺".into(), "淨水".into()],
        };
        save_product_seo(&conn, "k", &seo, "m").unwrap();
        assert_eq!(load_product_seo(&conn, "k").unwrap(), Some(seo.clone()));
        // 重翻覆寫
        let seo2 = ProductSeo { title_zh: "新標題".into(), ..seo };
        save_product_seo(&conn, "k", &seo2, "m").unwrap();
        assert_eq!(load_product_seo(&conn, "k").unwrap().unwrap().title_zh, "新標題");
        delete_product_seo(&conn, "k").unwrap();
        assert_eq!(load_product_seo(&conn, "k").unwrap(), None);
        // migration 冪等：再開一次不報錯
        let conn2 = crate::db::open_db(&dir.join("t.db")).unwrap();
        assert_eq!(load_product_seo(&conn2, "k").unwrap(), None);
    }

    /// 裁示 73：seo_inputs 帶出商品頁開場白（拿掉結尾問句）
    #[test]
    fn seo_inputs_carries_shop_opener() {
        use crate::db::opener_store::{save_generated, save_opener_edit};
        let dir = std::env::temp_dir().join(format!("seo_opener_test_{}", crate::test_dirs::run_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open_db(&dir.join("t.db")).unwrap();
        let key = "https://www.amazon.co.jp/dp/B0HFJBNHFL";
        let raw_url = "https://www.amazon.co.jp/gp/product/B0HFJBNHFL/ref=ox_sc_act_title_1?smid=A1&th=1";
        assert_eq!(seo_inputs(&conn, raw_url, &[]).opener, None, "沒有開場白");
        // product_seo 沒資料、只有開場白：照樣帶出；原始網址正規化後找得到
        save_generated(&conn, key, "h", "情境句。賣點句。你有嗎？", "m").unwrap();
        let got = seo_inputs(&conn, raw_url, &[]);
        assert_eq!(got.opener.as_deref(), Some("情境句。賣點句。"));
        assert_eq!(got.seo_description, None, "SEO 仍走備援");
        // 有 product_seo 也帶出
        let seo = ProductSeo {
            title_zh: "t".into(), seo_title: "s".into(), seo_description: "d".into(),
            handle_keywords: "a-b-c".into(), tags: vec![],
        };
        save_product_seo(&conn, key, &seo, "m").unwrap();
        assert_eq!(seo_inputs(&conn, raw_url, &[]).opener.as_deref(), Some("情境句。賣點句。"));
        // 使用者改過：用改過的
        save_opener_edit(&conn, key, "我改的陳述句。").unwrap();
        assert_eq!(seo_inputs(&conn, raw_url, &[]).opener.as_deref(), Some("我改的陳述句。"));
        // 清空＝不要開場白
        save_opener_edit(&conn, key, "").unwrap();
        assert_eq!(seo_inputs(&conn, raw_url, &[]).opener, None);
        // 只剩問句
        save_opener_edit(&conn, key, "你有嗎？").unwrap();
        assert_eq!(seo_inputs(&conn, raw_url, &[]).opener, None);
    }
}
