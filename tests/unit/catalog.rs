use super::*;

#[test]
fn reads_latvian_storefront() {
    let p = parse(include_str!("../fixtures/search.html"))
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(p.promotion.unwrap().loyalty_card_required, Some(true));
    assert_eq!(p.comparative_unit.unwrap().r#type, "l");
    assert!(p.url.starts_with("https://barbora.lv/p/"));
    assert!(parse("<html/>").is_err());
}
