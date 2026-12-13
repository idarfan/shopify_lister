//! 圖片與圖片文字區塊的資料存取（translation-spec P5／P6）：`product_images`、`image_text_blocks`。

use crate::retext::files::BlockStyle;
use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use std::collections::HashMap;

/// 抓取時存一張圖（D2）；同商品同網址只留一列，序號與路徑更新為這次的值
pub fn upsert_image(conn: &Connection, product_key: &str, idx: usize, url: &str, local_path: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO product_images (product_key, idx, url, local_path) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(product_key, url) DO UPDATE SET idx = excluded.idx, local_path = excluded.local_path",
        params![product_key, idx as i64, url, local_path],
    )
    .context("寫入商品圖片失敗")?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredImage {
    pub id: i64,
    pub idx: i64,
    pub url: String,
    pub local_path: String,
    pub text_translated: bool,
    /// P6：使用者上傳的翻譯圖（上架時取代原圖）
    pub replacement_path: Option<String>,
    /// P6：Claude 的判斷，例「以圖為主：包裝盒照片」
    pub text_judgement: Option<String>,
    /// P6b：換字後的合成圖（上架時取代原圖；使用者上傳的優先）
    pub retext_path: Option<String>,
    /// P6b：去字後的背景圖層（改譯文時重畫用）
    pub retext_bg_path: Option<String>,
    /// 整張改用原圖（裁示 43）：上傳圖與換字圖保留但不用
    pub use_original: bool,
}

impl StoredImage {
    /// 上架時用哪張圖取代原圖：整張改用原圖時不取代；否則使用者上傳的優先，其次是換字的合成圖
    pub fn effective_replacement(&self) -> Option<&str> {
        if self.use_original {
            return None;
        }
        self.replacement_path.as_deref().or(self.retext_path.as_deref())
    }
}

/// 這次商品圖片清單（`urls`）在 DB 的紀錄，依序號排列；路徑一律從 DB 讀，不從網址回推
const IMAGE_COLUMNS: &str = "id, idx, url, local_path, text_translated_at IS NOT NULL, replacement_path, text_judgement, retext_path, retext_bg_path, use_original != 0";

fn image_row(row: &rusqlite::Row) -> rusqlite::Result<StoredImage> {
    Ok(StoredImage {
        id: row.get(0)?,
        idx: row.get(1)?,
        url: row.get(2)?,
        local_path: row.get(3)?,
        text_translated: row.get(4)?,
        replacement_path: row.get(5)?,
        text_judgement: row.get(6)?,
        retext_path: row.get(7)?,
        retext_bg_path: row.get(8)?,
        use_original: row.get(9)?,
    })
}

pub fn list_images(conn: &Connection, product_key: &str, urls: &[String]) -> Result<Vec<StoredImage>> {
    let mut stmt = conn.prepare(&format!("SELECT {} FROM product_images WHERE product_key = ?1 ORDER BY idx", IMAGE_COLUMNS))?;
    let rows = stmt.query_map(params![product_key], image_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().filter(|r| urls.contains(&r.url)).collect())
}

/// 所有做過換字的圖（裁示 44 升版重畫用）
pub fn list_retexted(conn: &Connection) -> Result<Vec<StoredImage>> {
    let mut stmt = conn.prepare(&format!("SELECT {} FROM product_images WHERE retext_path IS NOT NULL ORDER BY product_key, idx", IMAGE_COLUMNS))?;
    let rows = stmt.query_map([], image_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// 一張圖目前在 DB 的紀錄（換字、上傳後重讀用）
pub fn get_image(conn: &Connection, image_id: i64) -> Result<StoredImage> {
    conn.query_row(&format!("SELECT {} FROM product_images WHERE id = ?1", IMAGE_COLUMNS), params![image_id], image_row)
        .with_context(|| format!("找不到圖片（id {}）", image_id))
}

/// 寫入一張圖的文字區塊
#[derive(Debug, Clone, PartialEq)]
pub struct NewBlock {
    pub role: String,
    pub ja: String,
    pub zh: String,
    pub duplicate_of_text: bool,
    /// P6b：要換到圖上的位置與樣式（None＝OCR 沒抓到）
    pub retext: Option<BlockStyle>,
}

/// 用新的區塊取代這張圖的舊區塊，並記下已翻譯與判斷；整段在一個交易內
pub fn replace_blocks(
    conn: &Connection,
    product_key: &str,
    image: &StoredImage,
    blocks: &[NewBlock],
    judgement: &str,
) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM image_text_blocks WHERE image_id = ?1", params![image.id])?;
    for (i, b) in blocks.iter().enumerate() {
        tx.execute(
            "INSERT INTO image_text_blocks (product_key, image_id, role, ja, zh, duplicate_of_text, sort_order, retext_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                product_key,
                image.id,
                b.role,
                b.ja,
                b.zh,
                b.duplicate_of_text as i64,
                image.idx * 1000 + i as i64,
                b.retext.as_ref().map(serde_json::to_string).transpose()?
            ],
        )?;
    }
    tx.execute(
        // 重翻後舊的換字結果作廢（新的由呼叫端換字後再寫入）
        "UPDATE product_images SET text_translated_at = datetime('now', 'localtime'), text_judgement = ?2,
             retext_path = NULL, retext_bg_path = NULL, ocr_json = NULL WHERE id = ?1",
        params![image.id, judgement],
    )?;
    tx.commit().context("寫入圖片文字區塊失敗")?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredBlock {
    pub id: i64,
    pub image_idx: i64,
    pub role: String,
    pub ja: String,
    /// 使用者修改過的優先
    pub zh: String,
    /// 機器譯文（還原用）
    pub zh_raw: String,
    pub edited: bool,
    pub duplicate_of_text: bool,
    /// 使用者勾選（None＝依預設：重複的不併入）
    pub include_choice: Option<bool>,
    /// 實際是否併入說明：這張圖沒有上傳翻譯圖、也沒有換字，且（勾選，或沒勾選過且不重複）
    pub included: bool,
    /// P6b：在圖上的位置與樣式（None＝OCR 沒抓到、沒換到圖上）
    pub retext: Option<BlockStyle>,
    /// 使用者對這段按「取消（用原圖）」：圖上這段保留原本的日文（不擦、不畫），譯文不併入、不擋送出、不列提醒
    pub keep_original: bool,
    /// 使用者按「確認」接受目前的譯文（驗證 error 不擋送出）；改了譯文就失效
    pub accepted: bool,
}

impl StoredBlock {
    /// 圖上的字還是舊譯文（改了譯文還沒重畫）
    pub fn retext_stale(&self) -> bool {
        self.retext.as_ref().is_some_and(|s| s.rendered.as_deref() != Some(self.zh.as_str()))
    }
}

/// 「併入說明」的最終結果（P6 使用者裁示）
pub fn is_included(replaced: bool, include_choice: Option<bool>, duplicate_of_text: bool) -> bool {
    !replaced && include_choice.unwrap_or(!duplicate_of_text)
}

/// 這些圖片的所有區塊，依圖片序號與區塊順序排列
pub fn load_blocks(conn: &Connection, images: &[StoredImage]) -> Result<Vec<StoredBlock>> {
    let mut stmt = conn.prepare(
        "SELECT id, role, ja, COALESCE(zh_edited, zh), zh, zh_edited IS NOT NULL, duplicate_of_text, include_in_description, retext_json, keep_original != 0, accepted_zh
         FROM image_text_blocks WHERE image_id = ?1 ORDER BY sort_order",
    )?;
    let mut out = Vec::new();
    for image in images {
        let replaced = image.effective_replacement().is_some();
        let rows = stmt
            .query_map(params![image.id], |row| {
                let duplicate_of_text = row.get::<_, i64>(6)? != 0;
                let include_choice = row.get::<_, Option<i64>>(7)?.map(|v| v != 0);
                let keep_original: bool = row.get(9)?;
                let zh: String = row.get::<_, Option<String>>(3)?.unwrap_or_default();
                let accepted = row.get::<_, Option<String>>(10)?.is_some_and(|a| a == zh);
                Ok(StoredBlock {
                    id: row.get(0)?,
                    image_idx: image.idx,
                    role: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    ja: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    zh,
                    zh_raw: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    edited: row.get(5)?,
                    duplicate_of_text,
                    include_choice,
                    included: !keep_original && is_included(replaced, include_choice, duplicate_of_text),
                    // 解不開的 JSON 視為沒有位置（列成未換字，不讓整頁讀不出來）
                    retext: row.get::<_, Option<String>>(8)?.and_then(|j| serde_json::from_str(&j).ok()),
                    keep_original,
                    accepted,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        out.extend(rows);
    }
    Ok(out)
}

/// 使用者修改區塊譯文；None＝還原成機器譯文
pub fn set_block_zh(conn: &Connection, block_id: i64, zh_edited: Option<&str>) -> Result<()> {
    conn.execute("UPDATE image_text_blocks SET zh_edited = ?1 WHERE id = ?2", params![zh_edited, block_id])
        .context("儲存圖片區塊譯文失敗")?;
    Ok(())
}

/// 使用者勾選或取消「併入說明」
pub fn set_block_include(conn: &Connection, block_id: i64, include: bool) -> Result<()> {
    conn.execute(
        "UPDATE image_text_blocks SET include_in_description = ?1 WHERE id = ?2",
        params![include as i64, block_id],
    )
    .context("儲存「併入說明」失敗")?;
    Ok(())
}

/// 設定或取消上傳的翻譯圖
pub fn set_replacement(conn: &Connection, image_id: i64, path: Option<&str>) -> Result<()> {
    conn.execute("UPDATE product_images SET replacement_path = ?1 WHERE id = ?2", params![path, image_id])
        .context("儲存上傳的翻譯圖失敗")?;
    Ok(())
}

/// 整張改用原圖或改回（裁示 43）；上傳圖與換字圖檔案、欄位都不動
pub fn set_use_original(conn: &Connection, image_id: i64, on: bool) -> Result<()> {
    conn.execute("UPDATE product_images SET use_original = ?1 WHERE id = ?2", params![on as i64, image_id])
        .context("儲存「改用原圖」失敗")?;
    Ok(())
}

/// 區塊「確認」接受這段譯文（記下當時的譯文，之後改了就失效）；None＝取消確認
pub fn set_block_accepted(conn: &Connection, block_id: i64, accepted_zh: Option<&str>) -> Result<()> {
    conn.execute("UPDATE image_text_blocks SET accepted_zh = ?1 WHERE id = ?2", params![accepted_zh, block_id])
        .context("儲存「確認」失敗")?;
    Ok(())
}

/// 區塊「取消（用原圖）」或恢復
pub fn set_block_keep_original(conn: &Connection, block_id: i64, keep: bool) -> Result<()> {
    conn.execute("UPDATE image_text_blocks SET keep_original = ?1 WHERE id = ?2", params![keep as i64, block_id])
        .context("儲存「用原圖」失敗")?;
    Ok(())
}

/// P6b：記下換字結果（合成圖、背景圖層）；None 表示清除
pub fn set_retext(conn: &Connection, image_id: i64, composite: Option<&str>, background: Option<&str>) -> Result<()> {
    conn.execute(
        "UPDATE product_images SET retext_path = ?1, retext_bg_path = ?2 WHERE id = ?3",
        params![composite, background, image_id],
    )
    .context("儲存換字結果失敗")?;
    Ok(())
}

/// P6b：更新區塊在圖上的樣式（顏色、目前畫上的譯文、是否排不下）
pub fn set_block_retext(conn: &Connection, block_id: i64, style: &BlockStyle) -> Result<()> {
    conn.execute(
        "UPDATE image_text_blocks SET retext_json = ?1 WHERE id = ?2",
        params![serde_json::to_string(style)?, block_id],
    )
    .context("儲存區塊換字樣式失敗")?;
    Ok(())
}

/// P18（裁示 55）：存字框的位置來源。翻譯時緊接在 `replace_blocks` 之後呼叫；`sources` 與區塊同順序
pub fn save_sources(conn: &Connection, image_id: i64, ocr_json: &str, sources: &[String]) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let ids = block_ids(&tx, image_id)?;
    if ids.len() != sources.len() {
        anyhow::bail!("位置來源 {} 筆與區塊 {} 筆對不上", sources.len(), ids.len());
    }
    tx.execute("UPDATE product_images SET ocr_json = ?1 WHERE id = ?2", params![ocr_json, image_id])?;
    for (id, source) in ids.iter().zip(sources) {
        tx.execute("UPDATE image_text_blocks SET source_json = ?1 WHERE id = ?2", params![source, id])?;
    }
    tx.commit().context("儲存位置來源失敗")?;
    Ok(())
}

fn block_ids(conn: &Connection, image_id: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare("SELECT id FROM image_text_blocks WHERE image_id = ?1 ORDER BY sort_order")?;
    let ids = stmt.query_map(params![image_id], |row| row.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
    Ok(ids)
}

/// P18：位置來源 = OCR JSON ＋ 每個區塊（id，來源 JSON），依順序
pub type ImageSources = (String, Vec<(i64, String)>);

/// P18：位置來源；這張圖或任何一個區塊沒存就回 None（舊翻譯）
pub fn load_sources(conn: &Connection, image_id: i64) -> Result<Option<ImageSources>> {
    let ocr: Option<String> = conn.query_row("SELECT ocr_json FROM product_images WHERE id = ?1", params![image_id], |row| row.get(0))?;
    let Some(ocr) = ocr else { return Ok(None) };
    let mut stmt = conn.prepare("SELECT id, source_json FROM image_text_blocks WHERE image_id = ?1 ORDER BY sort_order")?;
    let rows = stmt
        .query_map(params![image_id], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().map(|(id, s)| s.map(|s| (id, s))).collect::<Option<Vec<_>>>().map(|rows| (ocr, rows)))
}

/// P18：重算後的字框（None＝位置對不上，列為未換字）
pub fn set_block_position(conn: &Connection, block_id: i64, style: Option<&BlockStyle>) -> Result<()> {
    conn.execute(
        "UPDATE image_text_blocks SET retext_json = ?1 WHERE id = ?2",
        params![style.map(serde_json::to_string).transpose()?, block_id],
    )
    .context("儲存重算的字框失敗")?;
    Ok(())
}

/// 一件商品的取代圖：原圖網址 → 上傳的翻譯圖（優先）或換字合成圖的路徑
pub fn replacements(conn: &Connection, product_key: &str) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare(
        "SELECT url, COALESCE(replacement_path, retext_path) FROM product_images
         WHERE product_key = ?1 AND COALESCE(replacement_path, retext_path) IS NOT NULL AND use_original = 0",
    )?;
    let rows = stmt
        .query_map(params![product_key], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<HashMap<String, String>>>()?;
    Ok(rows)
}

/// P4 文字譯文（使用者修改過的優先），重複判斷用
pub fn text_translations(conn: &Connection, product_key: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(edited_translation, raw_translation) FROM translations
         WHERE product_key = ?1 AND section IN ('features', 'specs', 'description')
           AND COALESCE(edited_translation, raw_translation) IS NOT NULL",
    )?;
    let rows = stmt.query_map(params![product_key], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::is_included;

    #[test]
    fn include_rule() {
        assert!(is_included(false, None, false), "預設併入");
        assert!(!is_included(false, None, true), "重複的預設不併入");
        assert!(is_included(false, Some(true), true), "使用者勾選重複的也併入");
        assert!(!is_included(false, Some(false), false), "使用者取消");
        assert!(!is_included(true, Some(true), false), "已上傳翻譯圖的圖不併入");
    }
}

/// 每張圖第一個「標題」role 區塊的譯文（使用者改過的優先），與 `urls` 同序；沒有就 None（SEO alt 組字用）
pub fn image_titles(conn: &Connection, product_key: &str, urls: &[String]) -> Result<Vec<Option<String>>> {
    let images = list_images(conn, product_key, urls)?;
    let blocks = load_blocks(conn, &images)?;
    Ok(urls
        .iter()
        .map(|url| {
            let img = images.iter().find(|i| &i.url == url)?;
            blocks
                .iter()
                .find(|b| b.image_idx == img.idx && b.role == "標題" && !b.zh.trim().is_empty())
                .map(|b| b.zh.trim().to_owned())
        })
        .collect())
}
