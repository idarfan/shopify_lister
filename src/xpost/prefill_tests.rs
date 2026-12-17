use crate::xpost::prefill::prefill;
use crate::xpost::template::PostInput;

fn base() -> PostInput {
    PostInput { emoji: "🎉".into(), features: "- 特色".into(), ..PostInput::default() }
}

#[test]
fn fills_title_spec_name_and_price() {
    let out = prefill(&base(), "  Bastion 一氧化碳偵測器  ", 2166.0);
    assert_eq!(out.title_spec, "Bastion 一氧化碳偵測器");
    assert_eq!(out.name, "Bastion 一氧化碳偵測器");
    assert_eq!(out.price_twd, "2166");
    assert_eq!(out.emoji, "🎉");
    assert_eq!(out.features, "- 特色");
}

#[test]
fn price_rounds_like_edit_screen_display() {
    assert_eq!(prefill(&base(), "a", 2165.5).price_twd, "2166");
    assert_eq!(prefill(&base(), "a", 2165.4).price_twd, "2165");
}

#[test]
fn no_price_or_invalid_price_stays_empty() {
    for p in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(prefill(&base(), "a", p).price_twd, "", "price {p}");
    }
}

#[test]
fn blank_title_stays_empty() {
    let out = prefill(&base(), "   ", 100.0);
    assert_eq!(out.title_spec, "");
    assert_eq!(out.name, "");
    assert_eq!(out.price_twd, "100");
}

#[test]
fn does_not_mutate_input() {
    let b = base();
    let _ = prefill(&b, "a", 1.0);
    assert_eq!(b, base());
}
