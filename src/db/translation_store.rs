//! 翻譯資料存取（translation-spec P4）：`translation_products` 的識別值、`translations` 的快取查詢與寫入。

use crate::models::ProductIds;
use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

/// 識別值的顯示名稱，順序同 `ids_array`（狀態列用來說明哪個值不同）
const ID_LABELS: [&str; 3] = ["ASIN", "品番・型番", "メーカー型番"];

fn ids_array(ids: &ProductIds) -> [Option<&str>; 3] {
    [ids.asin.as_deref(), ids.item_model.as_deref(), ids.maker_model.as_deref()]
}

/// 兩邊都有值、而且不同的識別值名稱；缺的值不比對（D3 裁示 A）
pub fn id_mismatches(stored: &ProductIds, current: &ProductIds) -> Vec<&'static str> {
    ids_array(stored)
        .into_iter()
        .zip(ids_array(current))
        .zip(ID_LABELS)
        .filter_map(|((a, b), label)| match (a, b) {
            (Some(a), Some(b)) if a != b => Some(label),
            _ => None,
        })
        .collect()
}

pub fn load_ids(conn: &Connection, product_key: &str) -> Result<Option<ProductIds>> {
    conn.query_row(
        "SELECT asin, item_model, maker_model FROM translation_products WHERE product_key = ?1",
        params![product_key],
        |row| Ok(ProductIds { asin: row.get(0)?, item_model: row.get(1)?, maker_model: row.get(2)? }),
    )
    .optional()
    .context("讀取翻譯商品識別值失敗")
}

/// 寫入商品與識別值：這次有值的覆蓋舊值，這次沒有的保留舊值
pub fn upsert_product(conn: &Connection, product_key: &str, source_url: &str, ids: &ProductIds) -> Result<()> {
    conn.execute(
        "INSERT INTO translation_products (product_key, source_url, asin, item_model, maker_model)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(product_key) DO UPDATE SET
            source_url = excluded.source_url,
            asin = COALESCE(excluded.asin, asin),
            item_model = COALESCE(excluded.item_model, item_model),
            maker_model = COALESCE(excluded.maker_model, maker_model),
            updated_at = datetime('now', 'localtime')",
        params![product_key, source_url.trim(), ids.asin, ids.item_model, ids.maker_model],
    )
    .context("寫入翻譯商品識別值失敗")?;
    Ok(())
}

/// 快取比對需要的欄位
#[derive(Debug, Clone, PartialEq)]
pub struct CachedSection {
    pub source_hash: String,
    pub status: String,
}

pub fn cached_section(conn: &Connection, product_key: &str, section: &str) -> Result<Option<CachedSection>> {
    conn.query_row(
        "SELECT source_hash, status FROM translations WHERE product_key = ?1 AND section = ?2",
        params![product_key, section],
        |row| Ok(CachedSection { source_hash: row.get(0)?, status: row.get(1)? }),
    )
    .optional()
    .context("讀取翻譯快取失敗")
}

/// 一個段落的翻譯結果；`save_translation` 寫入時清掉舊的使用者修改（原文或譯文已換新），`save_translation_with(…, true)` 保留
#[derive(Debug)]
pub struct TranslationRecord<'a> {
    pub product_key: &'a str,
    pub section: &'a str,
    pub source_hash: &'a str,
    pub source_text: &'a str,
    pub raw_translation: Option<&'a str>,
    pub status: &'a str,
    pub warnings_json: &'a str,
    pub error: Option<&'a str>,
    pub model: &'a str,
}

pub fn save_translation(conn: &Connection, r: &TranslationRecord) -> Result<()> {
    save_translation_with(conn, r, false)
}

/// `keep_edit`：P7 裁示 1，抓取後自動重翻時保留使用者的修改（只換機器譯文）；「重翻」按鈕傳 false 覆蓋
pub fn save_translation_with(conn: &Connection, r: &TranslationRecord, keep_edit: bool) -> Result<()> {
    conn.execute(
        "INSERT INTO translations (product_key, section, source_hash, source_text, raw_translation,
            edited_translation, status, warnings_json, error, model)
         VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8, ?9)
         ON CONFLICT(product_key, section) DO UPDATE SET
            source_hash = excluded.source_hash,
            source_text = excluded.source_text,
            raw_translation = excluded.raw_translation,
            edited_translation = CASE WHEN ?10 THEN translations.edited_translation ELSE NULL END,
            status = excluded.status,
            warnings_json = excluded.warnings_json,
            error = excluded.error,
            model = excluded.model,
            updated_at = datetime('now', 'localtime')",
        params![
            r.product_key,
            r.section,
            r.source_hash,
            r.source_text,
            r.raw_translation,
            r.status,
            r.warnings_json,
            r.error,
            r.model,
            keep_edit
        ],
    )
    .with_context(|| format!("寫入翻譯結果失敗（{}）", r.section))?;
    Ok(())
}

/// 審閱畫面（P6）用的一個段落
#[derive(Debug, Clone, PartialEq)]
pub struct SectionRow {
    pub section: String,
    pub source_hash: String,
    pub source_text: String,
    pub raw_translation: String,
    pub edited_translation: Option<String>,
    pub status: String,
    pub warnings_json: Option<String>,
    pub error: Option<String>,
}

impl SectionRow {
    /// 使用者修改過的優先
    pub fn effective(&self) -> &str {
        self.edited_translation.as_deref().unwrap_or(&self.raw_translation)
    }
}

/// 一件商品的全部段落，依 features／specs／description／image_text 排列
pub fn load_sections(conn: &Connection, product_key: &str) -> Result<Vec<SectionRow>> {
    let mut stmt = conn.prepare(
        "SELECT section, source_hash, COALESCE(source_text, ''), COALESCE(raw_translation, ''), edited_translation,
                status, warnings_json, error
         FROM translations WHERE product_key = ?1
         ORDER BY CASE section WHEN 'features' THEN 1 WHEN 'specs' THEN 2 WHEN 'description' THEN 3 ELSE 4 END",
    )?;
    let rows = stmt
        .query_map(params![product_key], |row| {
            Ok(SectionRow {
                section: row.get(0)?,
                source_hash: row.get(1)?,
                source_text: row.get(2)?,
                raw_translation: row.get(3)?,
                edited_translation: row.get(4)?,
                status: row.get(5)?,
                warnings_json: row.get(6)?,
                error: row.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()
        .context("讀取翻譯段落失敗")?;
    Ok(rows)
}

/// 使用者修改（或還原，`edited`＝None）一個段落；狀態與 error 由呼叫端依 P2 驗證結果決定
pub fn save_edit(
    conn: &Connection,
    product_key: &str,
    section: &str,
    edited: Option<&str>,
    status: &str,
    error: Option<&str>,
) -> Result<()> {
    let n = conn
        .execute(
            "UPDATE translations SET edited_translation = ?1, status = ?2, error = ?3,
                warnings_json = (SELECT json_group_array(json(value)) FROM json_each(COALESCE(warnings_json, '[]'))
                                 WHERE json_extract(value, '$.rule') IS NOT 'edited'),
                updated_at = datetime('now', 'localtime')
             WHERE product_key = ?4 AND section = ?5",
            params![edited, status, error, product_key, section],
        )
        .with_context(|| format!("儲存修改失敗（{}）", section))?;
    anyhow::ensure!(n == 1, "找不到要修改的段落（{}）", section);
    Ok(())
}

/// P7 裁示 6：自動重翻失敗、該段有使用者修改時，只改狀態與錯誤原因；修改、舊機器譯文、提醒、source_hash 都不動（下次照樣重試）
pub fn mark_call_failed(conn: &Connection, product_key: &str, section: &str, status: &str, error: &str) -> Result<()> {
    let n = conn
        .execute(
            "UPDATE translations SET status = ?1, error = ?2, updated_at = datetime('now', 'localtime')
             WHERE product_key = ?3 AND section = ?4",
            params![status, error, product_key, section],
        )
        .with_context(|| format!("寫入翻譯失敗狀態失敗（{}）", section))?;
    anyhow::ensure!(n == 1, "找不到要標記失敗的段落（{}）", section);
    Ok(())
}

/// 一個段落的使用者修改（沒有修改或沒有這段回 None）
pub fn edited_translation(conn: &Connection, product_key: &str, section: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT edited_translation FROM translations WHERE product_key = ?1 AND section = ?2",
        params![product_key, section],
        |row| row.get(0),
    )
    .optional()
    .map(Option::flatten)
    .context("讀取使用者修改失敗")
}

/// 「🌐 重翻」前要不要先確認：有修改要；讀不到 DB、不知道有沒有修改時也要（翻譯規格 P7 裁示 2，不 fail-open）
pub fn retranslate_needs_confirm(db_path: &std::path::Path, product_key: &str) -> bool {
    crate::db::open_db(db_path).and_then(|c| has_text_edits(&c, product_key)).unwrap_or(true)
}

/// 文字三段有沒有使用者修改（「重翻」會覆蓋，先確認）
pub fn has_text_edits(conn: &Connection, product_key: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM translations WHERE product_key = ?1
            AND section IN ('features', 'specs', 'description') AND edited_translation IS NOT NULL)",
        params![product_key],
        |row| row.get(0),
    )
    .context("讀取修改紀錄失敗")
}

/// 文字已翻譯（裁示 40 按鈕三態）：文字段至少有一段，而且沒有 failed／pending 的段
pub fn text_translation_done(conn: &Connection, product_key: &str) -> Result<bool> {
    conn.query_row(
        "SELECT COUNT(*) > 0 AND SUM(status IN ('failed', 'pending')) = 0 FROM translations
         WHERE product_key = ?1 AND section IN ('features', 'specs', 'description')",
        params![product_key],
        |row| row.get::<_, Option<bool>>(0),
    )
    .map(|v| v.unwrap_or(false))
    .context("讀取文字翻譯狀態失敗")
}

/// 送出：全部段落改為 approved（呼叫端先確認沒有 error）
pub fn approve_all(conn: &Connection, product_key: &str) -> Result<usize> {
    conn.execute(
        "UPDATE translations SET status = 'approved', updated_at = datetime('now', 'localtime')
         WHERE product_key = ?1 AND status = 'draft'",
        params![product_key],
    )
    .context("送出失敗")
}

pub fn delete_section(conn: &Connection, product_key: &str, section: &str) -> Result<()> {
    conn.execute("DELETE FROM translations WHERE product_key = ?1 AND section = ?2", params![product_key, section])
        .with_context(|| format!("刪除翻譯段落失敗（{}）", section))?;
    Ok(())
}

/// 測試用：讀出一件商品全部段落
#[cfg(test)]
#[derive(Debug, Clone)]
pub struct StoredTranslation {
    pub section: String,
    pub status: String,
    pub raw_translation: Option<String>,
    pub error: Option<String>,
    pub warnings_json: Option<String>,
}

#[cfg(test)]
pub fn load_translations(conn: &Connection, product_key: &str) -> Result<Vec<StoredTranslation>> {
    let mut stmt = conn.prepare(
        "SELECT section, status, raw_translation, error, warnings_json FROM translations
         WHERE product_key = ?1 ORDER BY section",
    )?;
    let rows = stmt
        .query_map(params![product_key], |row| {
            Ok(StoredTranslation {
                section: row.get(0)?,
                status: row.get(1)?,
                raw_translation: row.get(2)?,
                error: row.get(3)?,
                warnings_json: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(asin: Option<&str>, item: Option<&str>, maker: Option<&str>) -> ProductIds {
        ProductIds { asin: asin.map(Into::into), item_model: item.map(Into::into), maker_model: maker.map(Into::into) }
    }

    #[test]
    fn mismatch_only_when_both_sides_have_values() {
        let stored = ids(Some("B1"), Some("M1"), None);
        assert!(id_mismatches(&stored, &ids(Some("B1"), None, Some("X"))).is_empty(), "缺的值不比對");
        assert_eq!(id_mismatches(&stored, &ids(Some("B1"), Some("M2"), None)), ["品番・型番"]);
        assert_eq!(id_mismatches(&stored, &ids(Some("B2"), Some("M2"), None)), ["ASIN", "品番・型番"]);
    }

    #[test]
    fn upsert_keeps_old_values_when_new_scrape_lacks_them() {
        let conn = crate::db::open_db(std::path::Path::new(":memory:")).unwrap();
        let key = "https://www.amazon.co.jp/dp/B1";
        upsert_product(&conn, key, key, &ids(Some("B1"), Some("M1"), Some("K1"))).unwrap();
        upsert_product(&conn, key, key, &ids(None, Some("M2"), None)).unwrap();
        assert_eq!(load_ids(&conn, key).unwrap(), Some(ids(Some("B1"), Some("M2"), Some("K1"))));
    }

    fn save(conn: &Connection, key: &str, section: &str, status: &str) {
        let r = TranslationRecord {
            product_key: key,
            section,
            source_hash: "h",
            source_text: "原文",
            raw_translation: Some("譯文"),
            status,
            warnings_json: "[]",
            error: None,
            model: "m",
        };
        save_translation(conn, &r).unwrap();
    }

    #[test]
    fn text_done_needs_a_text_section_and_no_failed_one() {
        let conn = crate::db::open_db(std::path::Path::new(":memory:")).unwrap();
        let key = "https://www.amazon.co.jp/dp/B1";
        upsert_product(&conn, key, key, &ids(Some("B1"), None, None)).unwrap();
        assert!(!text_translation_done(&conn, key).unwrap(), "沒有段落＝未翻譯");
        save(&conn, key, "image_text", "draft");
        assert!(!text_translation_done(&conn, key).unwrap(), "只有圖片文字不算");
        save(&conn, key, "features", "draft");
        assert!(text_translation_done(&conn, key).unwrap());
        save(&conn, key, "specs", "failed");
        assert!(!text_translation_done(&conn, key).unwrap(), "有失敗段＝未翻譯");
        save(&conn, key, "specs", "approved");
        assert!(text_translation_done(&conn, key).unwrap());
    }

    /// P7 裁示 2：讀不到 DB 時當成有修改、要確認；讀得到又沒修改才不用確認
    #[test]
    fn retranslate_confirm_is_fail_closed() {
        let missing = std::path::Path::new("/nonexistent-p7-dir/sub/products.db");
        assert!(retranslate_needs_confirm(missing, "https://www.amazon.co.jp/dp/B1"), "讀不到 DB 要確認");
        let dir = std::env::temp_dir().join(format!("p7_confirm_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("t.db");
        crate::db::open_db(&db).unwrap();
        assert!(!retranslate_needs_confirm(&db, "https://www.amazon.co.jp/dp/B1"), "沒有修改不用確認");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
