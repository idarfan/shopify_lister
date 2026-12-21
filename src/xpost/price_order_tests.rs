use super::*;
use crate::xpost::config::XPostConfig;

/// 使用者正在用的範本結構：售價行在商品特色後面
const USER_TEMPLATE: &str = "{emoji} {品名規格}｜團購預購\n#團購開始\n{賣點}\n📌 商品特色\n・{特色}\n\n🔆 {品名}｜售價: NT${台幣售價}\n📐 商品規格\n・{規格}\n⚠️ 注意事項\n・{注意事項}\n✋ 要跟團的請在下方留言＋1";

fn with_template(t: &str) -> XPostConfig {
    XPostConfig { template: t.to_owned(), ..XPostConfig::default() }
}

#[test]
fn price_line_moves_after_selling_points_before_feature_heading() {
    let out = price_first_template(USER_TEMPLATE);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[2], "{賣點}");
    assert_eq!(lines[3], "🔆 {品名}｜售價: NT${台幣售價}");
    assert_eq!(lines[4], "📌 商品特色");
    assert_eq!(out.matches("{台幣售價}").count(), 1, "售價行不可重複：{out}");
}

#[test]
fn other_lines_keep_their_order() {
    let out = price_first_template(USER_TEMPLATE);
    let without_price: Vec<&str> = out.lines().filter(|l| !l.contains("{台幣售價}")).collect();
    let expected: Vec<&str> = USER_TEMPLATE.lines().filter(|l| !l.contains("{台幣售價}")).collect();
    assert_eq!(without_price, expected);
}

#[test]
fn template_with_price_already_before_lists_is_unchanged() {
    // 舊預設範本第 3 行已有「{品名} NT${台幣售價}」：前段已有價錢，不再搬
    let old = crate::xpost::config::OLD_DEFAULT_TEMPLATES[0];
    assert_eq!(price_first_template(old), old);
}

#[test]
fn current_default_template_moves_price_before_feature_heading() {
    let out = price_first_template(crate::xpost::config::DEFAULT_TEMPLATE);
    let price = out.find("🔆 {品名}｜售價").expect("{out}");
    assert!(out.find("{賣點}").expect("{out}") < price);
    assert!(price < out.find("📌 商品特色").expect("{out}"));
    assert_eq!(out.matches("{台幣售價}").count(), 1);
}

#[test]
fn template_without_price_or_lists_is_unchanged() {
    let t = "{emoji} {品名規格}\n{賣點}\n🔆 {品名}｜售價: NT${台幣售價}";
    assert_eq!(price_first_template(t), t);
    let t2 = "{emoji} {品名規格}\n📌 商品特色\n・{特色}";
    assert_eq!(price_first_template(t2), t2);
}

#[test]
fn without_feature_list_price_goes_before_first_list_heading() {
    let t = "{emoji} {品名規格}\n{賣點}\n📐 商品規格\n・{規格}\n🔆 {品名}｜售價: NT${台幣售價}";
    let out = price_first_template(t);
    assert_eq!(out, "{emoji} {品名規格}\n{賣點}\n🔆 {品名}｜售價: NT${台幣售價}\n📐 商品規格\n・{規格}");
}

fn sample_input() -> crate::xpost::template::PostInput {
    crate::xpost::template::PostInput {
        emoji: "🎉".into(),
        title_spec: "防熊噴霧".into(),
        name: "防熊噴霧".into(),
        price_twd: "5000".into(),
        features: "- **最遠 10m**：強力噴射".into(),
        ..Default::default()
    }
}

#[test]
fn rendered_x_post_has_price_before_features() {
    let x = crate::xpost::template::render(&sample_input(), &with_template(USER_TEMPLATE));
    assert!(x.find("NT$5000").expect("{x}") < x.find("📌 商品特色").expect("{x}"), "{x}");
}

#[test]
fn rendered_threads_first_post_has_price_before_features() {
    let rendered = crate::xpost::template::render(&sample_input(), &with_template(USER_TEMPLATE));
    let first = &crate::xpost::threads::split_threads(&rendered)[0];
    let price = first.find("NT$5000").expect("第 1 則要有售價");
    assert!(price < first.find("📌 商品特色").expect("第 1 則要有商品特色標題"), "{first}");
}

/// P32 r1 質詢 1：清單後面有兩個售價行時，搬到前面的是最後一個；價格說明要跟著搬過的那行，
/// 不能留在原地剩下的那個售價行底下（裁示 69「價格說明行跟著售價行一起搬」）。
#[test]
fn price_note_follows_moved_line_when_template_has_two_price_lines() {
    use crate::xpost::extras::{price_note, Term};
    let t = "{品名規格}\n{賣點}\n📌 商品特色\n・{特色}\n\n原價 NT${台幣售價}\n團購價 NT${台幣售價}\n✋ 要跟團的請在下方留言＋1";
    let input = crate::xpost::template::PostInput {
        price_terms: [Term::Include, Term::Unset, Term::Unset, Term::Unset],
        ..sample_input()
    };
    let note = price_note(&input.price_terms).expect("勾了含運要有價格說明");
    let x = crate::xpost::template::render(&input, &with_template(t));
    let lines: Vec<&str> = x.lines().collect();
    let moved = lines.iter().position(|l| *l == "團購價 NT$5000").expect("{x}");
    assert_eq!(lines[moved + 1], note, "價格說明要緊接在搬過的售價行底下：\n{x}");
    assert_eq!(x.matches(note.as_str()).count(), 1, "價格說明只出現一次：\n{x}");
    assert!(moved < lines.iter().position(|l| *l == "📌 商品特色").expect("{x}"), "{x}");
}

#[test]
fn moved_price_at_points_to_moved_line_or_none_when_unchanged() {
    let moved = price_first(USER_TEMPLATE);
    let at = moved.moved_price_at.expect("使用者範本會搬");
    assert_eq!(moved.text.lines().nth(at), Some("🔆 {品名}｜售價: NT${台幣售價}"));
    let old = "{品名} NT${台幣售價}\n📌 商品特色\n・{特色}";
    assert_eq!(price_first(old), PriceFirst { text: old.to_owned(), moved_price_at: None });
}

#[test]
fn saved_template_is_not_rewritten() {
    let config = with_template(USER_TEMPLATE);
    let _ = crate::xpost::template::render(&sample_input(), &config);
    assert_eq!(config.template, USER_TEMPLATE);
}
