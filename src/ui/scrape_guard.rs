//! 抓取前檢查未存的修改（P8c r1 質詢 2，使用者裁示 28，2026-12-08）：
//! 抓到新商品（成功、暫停、失敗都一樣）會蓋掉或清掉畫面上的商品資料；
//! 有還沒存的修改時先跳確認，取消就不抓、修改保留。

use super::translate_buttons::confirm_window;
use super::ShopifyListerApp;
use crate::models::ListedProduct;
use eframe::egui;
use crate::models::normalize_amazon_url;
use std::collections::BTreeMap;

/// 載入當下的商品資料（抓取或從「已上架商品」載入後記下）；只含抓取會蓋掉／清掉的欄位
#[derive(Debug, Clone, PartialEq)]
pub struct ProductSnapshot {
    title: String,
    description: String,
    price_jpy: f64,
    weight_kg: f64,
    image_urls: Vec<String>,
    overrides: BTreeMap<usize, String>,
}

impl ProductSnapshot {
    fn of(app: &ShopifyListerApp) -> Self {
        Self {
            // 上架送出的標題會 trim（build_listed_product），這裡同樣 trim，免得尾端空白被誤判成未存（裁示 36）
            title: app.edited_title.trim().to_owned(),
            description: app.description_text.clone(),
            price_jpy: app.price_jpy,
            weight_kg: app.weight_kg,
            image_urls: app.image_urls.clone(),
            overrides: app.shopify_field_overrides.clone(),
        }
    }
}

impl From<&ListedProduct> for ProductSnapshot {
    /// 實際送出、存進資料庫的那份資料（使用者裁示 36：上架途中的修改不算已存）
    fn from(item: &ListedProduct) -> Self {
        Self {
            title: item.title.clone(),
            description: item.description_text.clone(),
            price_jpy: item.price_jpy,
            weight_kg: item.weight_kg,
            image_urls: item.image_urls.clone(),
            overrides: item.shopify_field_overrides.clone(),
        }
    }
}

/// 有沒有還沒存的修改：和載入當下比；沒有載入紀錄時，畫面上有任何商品資料就算
pub fn has_unsaved_edits(loaded: Option<&ProductSnapshot>, now: &ProductSnapshot) -> bool {
    match loaded {
        Some(snap) => snap != now,
        None => !now.title.trim().is_empty() || !now.description.trim().is_empty() || !now.image_urls.is_empty(),
    }
}

/// 確認框按取消後網址欄要顯示的網址（P8d r1 質詢 2，使用者同意）：
/// 改回畫面上那件商品的網址，不然新網址配舊商品，翻譯／審閱／填入 X 會錯配。
/// 沒有載入紀錄（自己打的空白表單）時維持原樣。
pub fn url_after_cancel(loaded_url: Option<&str>, current: &str) -> String {
    loaded_url.unwrap_or(current).to_owned()
}

/// 網址欄和畫面上的商品對不上時的說明（上架鍵下方、審閱分頁共用；裁示 31）
pub const URL_CHANGED_NOTE: &str = "⚠ 網址已改，畫面上還是原本那件商品：按 Enter 抓新網址，或把網址改回去";

/// 網址欄已改成別的網址、還沒按 Enter 抓（P8e r1 質詢 1，使用者裁示 30）：
/// 這時畫面上仍是載入時那件商品，用網址欄當 key 會錯配。沒有載入紀錄時不算。
pub fn url_changed(loaded_url: Option<&str>, current: &str) -> bool {
    loaded_url.is_some_and(|l| normalize_amazon_url(l.trim()) != normalize_amazon_url(current.trim()))
}

impl ShopifyListerApp {
    /// 網址欄和畫面上的商品不一致
    pub(super) fn url_changed_since_load(&self) -> bool {
        url_changed(self.loaded_url.as_deref(), &self.amazon_url)
    }

    /// 載入商品後記下當下的資料與網址
    pub(super) fn remember_loaded_product(&mut self) {
        self.loaded_snapshot = Some(ProductSnapshot::of(self));
        self.loaded_url = Some(self.amazon_url.trim().to_owned());
    }

    /// 上架／重新上架／匯出 CSV 成功：記下實際送出的那份資料與網址，而不是畫面上現在的內容
    /// （上架期間表單沒鎖，途中改的欄位沒有送出，必須仍算未存；使用者裁示 36）
    pub(super) fn remember_saved_product(&mut self, item: &ListedProduct) {
        self.loaded_snapshot = Some(ProductSnapshot::from(item));
        self.loaded_url = Some(item.amazon_url.trim().to_owned());
    }

    /// 清掉載入紀錄（清空表單、抓取暫停／失敗／放棄）
    pub(super) fn forget_loaded_product(&mut self) {
        self.loaded_snapshot = None;
        self.loaded_url = None;
    }

    /// 審閱頁送出後描述換成譯文：譯文已存進資料庫，描述這一欄視為已存
    pub(super) fn mark_description_saved(&mut self) {
        if let Some(snap) = self.loaded_snapshot.as_mut() {
            snap.description = self.description_text.clone();
        }
    }

    /// 網址欄按 Enter、「強制重抓」都走這裡：有未存的修改先確認
    pub(super) fn request_scrape(&mut self, url: String, force_refresh: bool) {
        if has_unsaved_edits(self.loaded_snapshot.as_ref(), &ProductSnapshot::of(self)) {
            self.confirm_scrape = Some((url, force_refresh));
        } else {
            self.trigger_scrape(url, force_refresh);
        }
    }

    pub(super) fn render_scrape_confirm(&mut self, ctx: &egui::Context) {
        let Some((url, force)) = self.confirm_scrape.clone() else { return };
        let lines = [
            "畫面上的商品有還沒存的修改。",
            "抓取新網址後（不論成功、暫停或失敗），這些修改都會被蓋掉或清掉。確定要抓嗎？",
        ];
        match confirm_window(ctx, "有未存的修改", &lines, "放棄修改並抓取", "取消（保留我的修改）") {
            Some(true) => {
                self.confirm_scrape = None;
                self.trigger_scrape(url, force);
            }
            Some(false) => {
                self.confirm_scrape = None;
                self.amazon_url = url_after_cancel(self.loaded_url.as_deref(), &self.amazon_url);
                self.status_text = "已取消抓取，你的修改保留；網址欄已改回目前這件商品的網址。".to_owned();
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(title: &str, images: &[&str]) -> ProductSnapshot {
        ProductSnapshot {
            title: title.to_owned(),
            description: String::new(),
            price_jpy: 1000.0,
            weight_kg: 0.5,
            image_urls: images.iter().map(|s| (*s).to_owned()).collect(),
            overrides: BTreeMap::new(),
        }
    }

    #[test]
    fn unchanged_product_has_no_unsaved_edits() {
        let s = snap("A", &["x"]);
        assert!(!has_unsaved_edits(Some(&s), &s.clone()));
    }

    #[test]
    fn edited_title_images_price_or_overrides_count() {
        let base = snap("A", &["x", "y"]);
        assert!(has_unsaved_edits(Some(&base), &snap("A 改", &["x", "y"])));
        assert!(has_unsaved_edits(Some(&base), &snap("A", &["x"])), "移除圖片");
        let mut priced = base.clone();
        priced.price_jpy = 1200.0;
        assert!(has_unsaved_edits(Some(&base), &priced));
        let mut over = base.clone();
        over.overrides.insert(3, "自訂".to_owned());
        assert!(has_unsaved_edits(Some(&base), &over));
    }

    #[test]
    fn cancel_restores_loaded_url() {
        let kagome = "https://www.amazon.co.jp/dp/B084DRZ4JQ";
        let other = "https://www.amazon.co.jp/dp/B0G2HHNF2D";
        assert_eq!(url_after_cancel(Some(kagome), other), kagome);
        assert_eq!(url_after_cancel(None, other), other, "空白表單沒有可改回的網址");
    }

    #[test]
    fn url_changed_detects_new_or_partial_url_but_not_same_product() {
        let kagome = "https://www.amazon.co.jp/dp/B084DRZ4JQ";
        assert!(!url_changed(Some(kagome), kagome));
        assert!(!url_changed(Some(kagome), " https://www.amazon.co.jp/gp/product/B084DRZ4JQ/ref=x?th=1 "), "同一件商品的不同寫法");
        assert!(url_changed(Some(kagome), "https://www.amazon.co.jp/dp/B0G2HHNF2D"), "貼了別的商品");
        assert!(url_changed(Some(kagome), "https://www.amazon.co.jp/dp/B084DRZ4J"), "半截網址");
        assert!(url_changed(Some(kagome), ""), "清空網址欄");
        assert!(!url_changed(None, "https://www.amazon.co.jp/dp/B0G2HHNF2D"), "沒有載入紀錄");
    }

    fn listed(title: &str) -> ListedProduct {
        ListedProduct {
            id: "1".to_owned(),
            amazon_url: "https://www.amazon.co.jp/dp/B084DRZ4JQ".to_owned(),
            title: title.to_owned(),
            description_text: String::new(),
            price_jpy: 1000.0,
            jpy_to_twd_rate: 0.2,
            multiplier: 1.3,
            weight_kg: 0.5,
            forwarding_fee_twd: 500.0,
            domestic_shipping_twd: 68.0,
            final_price_twd: 0.0,
            image_urls: vec!["x".to_owned()],
            shopify_field_overrides: BTreeMap::new(),
            updated_at: String::new(),
        }
    }

    /// 裁示 36：上架成功記的是「實際送出的那份」；上架途中畫面上再改的標題仍算未存
    #[test]
    fn saved_snapshot_comes_from_sent_item_not_current_screen() {
        let sent = ProductSnapshot::from(&listed("A"));
        assert!(!has_unsaved_edits(Some(&sent), &snap("A", &["x"])), "畫面和送出的一樣：沒有未存");
        assert!(has_unsaved_edits(Some(&sent), &snap("A 上架途中改的", &["x"])), "途中改的沒送出：要算未存");
    }

    /// 沒有載入紀錄（空白表單、清掉之後）：空的不算，自己打了字就算
    #[test]
    fn without_snapshot_only_typed_content_counts() {
        assert!(!has_unsaved_edits(None, &snap("", &[])));
        assert!(!has_unsaved_edits(None, &snap("   ", &[])));
        assert!(has_unsaved_edits(None, &snap("手打標題", &[])));
    }
}
