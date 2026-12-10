use super::extras::*;

#[test]
fn price_button_cycles_unset_include_exclude() {
    assert_eq!(Term::Unset.next(), Term::Include);
    assert_eq!(Term::Include.next(), Term::Exclude);
    assert_eq!(Term::Exclude.next(), Term::Unset);
}

#[test]
fn price_note_lists_only_chosen_items_in_fixed_order() {
    assert_eq!(price_note(&[Term::Unset; 4]), None);
    assert_eq!(price_note(&[Term::Include, Term::Include, Term::Exclude, Term::Unset]).as_deref(), Some("此價格含國際運費、含稅、不含全家店到店運費"));
    assert_eq!(price_note(&[Term::Unset, Term::Exclude, Term::Unset, Term::Unset]).as_deref(), Some("此價格不含稅"));
}

#[test]
fn button_labels_show_state() {
    assert_eq!(price_button_label(1, Term::Unset), "稅金：未選");
    assert_eq!(price_button_label(1, Term::Include), "✔ 含稅金");
    assert_eq!(price_button_label(2, Term::Exclude), "✖ 不含全家店到店運費");
    assert_eq!(price_button_label(0, Term::Include), "✔ 含國際運費");
    assert_eq!(price_button_label(3, Term::Include), "✔ 含郵局寄送費用");
}

#[test]
fn shipping_lines_keep_fixed_order_family_post_ezway() {
    let all = shipping_lines(&[true, true, true]);
    assert!(all[0].contains("全家") && all[1].contains("郵局") && all[2].contains("EZ WAY"));
    assert_eq!(shipping_lines(&[false, false, true]).len(), 1);
    assert!(shipping_lines(&[false; 3]).is_empty());
}

#[test]
fn legacy_fixed_shipping_lines_are_recognized() {
    assert!(is_fixed_shipping_line("📦 台灣國內採郵局寄送，請務必提供郵局收件地址"));
    assert!(!is_fixed_shipping_line("✋ 要跟團的請在下方留言＋1"));
    assert!(!is_fixed_shipping_line(""));
}

const U: Term = Term::Unset;
const I: Term = Term::Include;
const X: Term = Term::Exclude;
const NO_FEE: PriceTerms = [U; 4];

/// 使用者裁示 16：全家與郵局互斥；EZ WAY 只跟郵局連動（價格鍵都未選時）
#[test]
fn shipping_buttons_are_linked() {
    let none = [false; 3];
    let t = &NO_FEE;
    assert_eq!(shipping_enabled(&none, t), [true, true, false], "沒選郵局時 EZ WAY 不能按");
    let post_only = toggle_shipping(&none, t, 1);
    assert_eq!(post_only, [false, true, false], "只按郵局可以不帶 EZ WAY");
    assert_eq!(shipping_enabled(&post_only, t), [true, true, true]);
    let post = toggle_shipping(&post_only, t, 2);
    assert_eq!(post, [false, true, true]);
    assert_eq!(toggle_shipping(&post, t, 2), post_only, "EZ WAY 可單獨按掉");
    assert_eq!(toggle_shipping(&post, t, 1), none, "取消郵局一起取消 EZ WAY");
    assert_eq!(toggle_shipping(&post, t, 0), [true, false, false], "改按全家：自動取消郵局與 EZ WAY");
    let family = toggle_shipping(&none, t, 0);
    assert_eq!(family, [true, false, false]);
    assert_eq!(shipping_enabled(&family, t), [true, true, false]);
    assert_eq!(toggle_shipping(&family, t, 1), [false, true, false], "全家改按郵局：自動取消全家");
    assert_eq!(toggle_shipping(&family, t, 2), family, "停用中的 EZ WAY 按了不變");
    assert_eq!(toggle_shipping(&family, t, 0), none);
}

/// 使用者裁示 20：含全家運費／含郵局寄送費用只能一個是「含」；「不含」不受限
#[test]
fn family_and_post_fee_cannot_both_be_included() {
    let ship = [false; 3];
    let (t, _) = cycle_price(&[U, U, I, U], &ship, 3);
    assert_eq!(t, [U, U, U, I], "按到含郵局費 → 含全家運費改回未選");
    let (t, _) = cycle_price(&[U, U, U, I], &ship, 2);
    assert_eq!(t, [U, U, I, U]);
    let (t, _) = cycle_price(&[U, U, X, U], &ship, 3);
    assert_eq!(t, [U, U, X, I], "不含全家運費不受影響");
    let (t, _) = cycle_price(&[U, U, I, I.next()], &ship, 0);
    assert_eq!(t, [I, U, I, X], "其他價格鍵不觸發互斥");
}

/// 使用者裁示 20：價格鍵與寄送鍵雙向連動
#[test]
fn fee_terms_restrict_shipping_both_ways() {
    // 含全家運費 → 郵局、EZ WAY 停用；已選的郵局＋EZ WAY 自動取消
    let (t, s) = cycle_price(&NO_FEE, &[false, true, true], 2);
    assert_eq!((t, s), ([U, U, I, U], [false, false, false]));
    assert_eq!(shipping_enabled(&s, &t), [true, false, false]);
    assert_eq!(toggle_shipping(&s, &t, 1), s, "停用的郵局按了不變");
    assert!(shipping_disabled_reason(1, &t).contains("含全家店到店運費"));
    // 含郵局寄送費用 → 全家停用；已選的全家自動取消
    let (t, s) = cycle_price(&NO_FEE, &[true, false, false], 3);
    assert_eq!((t, s), ([U, U, U, I], [false, false, false]));
    assert_eq!(shipping_enabled(&s, &t), [false, true, false]);
    assert_eq!(toggle_shipping(&s, &t, 0), s);
    assert!(shipping_disabled_reason(0, &t).contains("含郵局寄送費用"));
    // 不含全家運費不停用任何寄送鍵
    let t = [U, U, X, U];
    assert_eq!(shipping_enabled(&[false, true, false], &t), [true, true, true]);
    assert_eq!(shipping_disabled_reason(2, &NO_FEE), "EZ WAY 只跟郵局寄送一起用：請先選郵局寄送");
}
