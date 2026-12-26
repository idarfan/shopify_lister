use super::*;
use std::cell::RefCell;
use std::collections::BTreeMap;

/// 假商店：哪些商品 ID 還在、哪些網址代碼被哪件用了；記下每次查詢
struct FakeStore {
    ids: Vec<&'static str>,
    handles: BTreeMap<&'static str, &'static str>,
    fail: bool,
    asked: RefCell<Vec<String>>,
}

impl FakeStore {
    fn new(ids: Vec<&'static str>, handles: &[(&'static str, &'static str)]) -> Self {
        FakeStore { ids, handles: handles.iter().copied().collect(), fail: false, asked: RefCell::new(vec![]) }
    }

    async fn run(&self, records: &[LocalRecord], handle: &str) -> Gate {
        decide(
            records,
            handle,
            |gid| {
                self.asked.borrow_mut().push(format!("id:{}", gid));
                let r = if self.fail { Err(anyhow::anyhow!("HTTP 503")) } else { Ok(self.ids.contains(&gid.as_str())) };
                async move { r }
            },
            |h| {
                self.asked.borrow_mut().push(format!("handle:{}", h));
                let r = if self.fail { Err(anyhow::anyhow!("HTTP 503")) } else { Ok(self.handles.get(h.as_str()).map(|g| g.to_string())) };
                async move { r }
            },
        )
        .await
    }
}

fn record(gid: Option<&str>, handle: Option<&str>) -> LocalRecord {
    LocalRecord { listed_id: "1".into(), product_gid: gid.map(Into::into), handle: handle.map(Into::into) }
}

const LAMP_GID: &str = "gid://shopify/Product/15667598721272";

#[tokio::test]
async fn second_create_of_same_product_is_blocked() {
    // 規格 P3 驗證：同一件商品重複送出，不會建立第二個商品
    let store = FakeStore::new(vec![LAMP_GID], &[("mitsubishi-led-lantern-flashlight-ipx4", LAMP_GID)]);
    let gate = store.run(&[record(Some(LAMP_GID), Some("mitsubishi-led-lantern-flashlight-ipx4"))], "mitsubishi-led-lantern-flashlight-ipx4").await;
    assert!(matches!(&gate, Gate::Block(m) if m.contains("後台修改") && m.contains(LAMP_GID)), "{gate:?}");
}

#[tokio::test]
async fn filled_without_id_but_saved_online_is_blocked() {
    // 上次填過、沒記到 ID：用舊網址代碼與這次的網址代碼查，商店裡有就擋
    let store = FakeStore::new(vec![], &[("bear-spray", "gid://shopify/Product/9")]);
    let gate = store.run(&[record(None, Some("bear-spray"))], "bear-spray").await;
    assert!(matches!(&gate, Gate::Block(m) if m.contains("沒記到商品 ID") && m.contains("bear-spray")), "{gate:?}");
}

#[tokio::test]
async fn filled_without_id_and_not_saved_is_allowed() {
    let store = FakeStore::new(vec![], &[]);
    let gate = store.run(&[record(None, Some("old-handle-b0hfjbnhfl"))], "bear-spray").await;
    assert_eq!(gate, Gate::Allow { handle: "bear-spray".into(), note: None });
    assert_eq!(*store.asked.borrow(), vec!["handle:old-handle-b0hfjbnhfl", "handle:bear-spray", "handle:bear-spray"]);
}

#[tokio::test]
async fn two_products_with_same_name_get_different_handles_without_asin() {
    // 規格 P3 驗證：兩件同名商品的 handle 不同，且都不含編號
    let store = FakeStore::new(vec![], &[("titanium-cup", "gid://shopify/Product/1"), ("titanium-cup-2", "gid://shopify/Product/2")]);
    let gate = store.run(&[], "titanium-cup").await;
    match gate {
        Gate::Allow { handle, note } => {
            assert_eq!(handle, "titanium-cup-3");
            assert!(note.unwrap().contains("改用「titanium-cup-3」"));
            assert!(!handle.contains("b0"));
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn stored_id_deleted_online_is_allowed_with_note() {
    let store = FakeStore::new(vec![], &[]);
    let gate = store.run(&[record(Some("gid://shopify/Product/7"), Some("cup"))], "cup").await;
    match gate {
        Gate::Allow { handle, note } => {
            assert_eq!(handle, "cup");
            assert!(note.unwrap().contains("已經不存在"));
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn api_failure_blocks() {
    let mut store = FakeStore::new(vec![], &[]);
    store.fail = true;
    let gate = store.run(&[], "cup").await;
    assert!(matches!(&gate, Gate::Block(m) if m.contains("HTTP 503") && m.contains("重複")), "{gate:?}");
}

#[tokio::test]
async fn all_suffixes_taken_blocks() {
    let names: Vec<String> = std::iter::once("cup".to_owned()).chain((2..=MAX_SUFFIX).map(|n| format!("cup-{n}"))).collect();
    let leaked: Vec<&'static str> = names.into_iter().map(|s| &*Box::leak(s.into_boxed_str())).collect();
    let pairs: Vec<(&'static str, &'static str)> = leaked.iter().map(|h| (*h, "gid://shopify/Product/1")).collect();
    let store = FakeStore::new(vec![], &pairs);
    assert!(matches!(store.run(&[], "cup").await, Gate::Block(m) if m.contains("手動改")));
}

#[tokio::test]
async fn csv_wording_replaces_create_words_only_for_csv() {
    // T4 決定 1、2：匯出 CSV 被擋時改匯出用語；「建立」流程原文不變
    let store = FakeStore::new(vec![LAMP_GID], &[]);
    let Gate::Block(created) = store.run(&[record(Some(LAMP_GID), None)], "lamp").await else { panic!("要擋") };
    assert!(created.contains("不要再按「建立」"), "{created}");
    let csv = csv_wording(&created);
    assert!(csv.contains("不要再匯出 CSV") && !csv.contains("「建立」") && csv.contains(LAMP_GID) && csv.contains("後台修改"), "{csv}");

    let mut down = FakeStore::new(vec![], &[]);
    down.fail = true;
    let Gate::Block(created) = down.run(&[], "cup").await else { panic!("要擋") };
    assert!(created.contains("先不開網頁"), "{created}");
    let csv = csv_wording(&created);
    assert!(csv.contains("先不匯出") && !csv.contains("開網頁") && csv.contains("HTTP 503"), "{csv}");
}
