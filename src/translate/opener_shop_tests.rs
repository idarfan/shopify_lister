use super::*;

const BEAR: &str = "在山裡走步道、採山菜，最怕轉個彎就跟熊或山豬撞個正著，手邊卻什麼都沒有。這罐防熊噴霧射程約5～10m，300ml可連續噴射約30秒，還附收納套和掛鉤，掛在腰帶或背包上隨時拿得到。你上山的時候，身上有帶防身用品嗎？";
const BEAR_SHOP: &str = "在山裡走步道、採山菜，最怕轉個彎就跟熊或山豬撞個正著，手邊卻什麼都沒有。這罐防熊噴霧射程約5～10m，300ml可連續噴射約30秒，還附收納套和掛鉤，掛在腰帶或背包上隨時拿得到。";

#[test]
fn drops_trailing_question_sentence() {
    assert_eq!(shop_opener("情境句。賣點句。問句嗎？").as_deref(), Some("情境句。賣點句。"));
}

#[test]
fn halfwidth_question_mark_is_also_dropped() {
    assert_eq!(shop_opener("情境句。賣點句。問句嗎?").as_deref(), Some("情境句。賣點句。"));
}

#[test]
fn consecutive_trailing_questions_are_all_dropped() {
    assert_eq!(shop_opener("情境句。賣點句。你有嗎？你呢？").as_deref(), Some("情境句。賣點句。"));
    assert_eq!(shop_opener("情境句！你有嗎?你呢？").as_deref(), Some("情境句！"));
}

#[test]
fn question_only_or_blank_gives_none() {
    assert_eq!(shop_opener("你家防災包準備好了嗎？"), None);
    assert_eq!(shop_opener("你有嗎？你呢？"), None);
    assert_eq!(shop_opener(""), None);
    assert_eq!(shop_opener("  \n "), None);
}

#[test]
fn statement_ending_is_kept_as_is() {
    assert_eq!(shop_opener("  停電時手邊有燈才安心。  ").as_deref(), Some("停電時手邊有燈才安心。"));
    // 問號後面還有括號：結尾不是問號，整段照用（P52spec r1 質詢 2，刻意如此）
    assert_eq!(shop_opener("情境句。（你有嗎？）").as_deref(), Some("情境句。（你有嗎？）"));
}

#[test]
fn newline_is_a_sentence_boundary() {
    assert_eq!(shop_opener("第一行情境，沒有句號\n你家準備好了嗎？").as_deref(), Some("第一行情境，沒有句號"));
    assert_eq!(shop_opener("第一行。\n第二行賣點。\n你呢？\n").as_deref(), Some("第一行。\n第二行賣點。"));
}

#[test]
fn real_bear_spray_opener_from_2026_12_23() {
    assert_eq!(shop_opener(BEAR).as_deref(), Some(BEAR_SHOP));
}
