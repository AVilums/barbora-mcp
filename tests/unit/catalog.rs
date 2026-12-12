use super::*;
use serde_json::json;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../fixtures/search.json")).unwrap()
}

#[test]
fn reads_latvian_storefront() {
    let product = parse_search(&fixture()).unwrap().pop().unwrap();
    assert_eq!(product.promotion.unwrap().loyalty_card_required, Some(true));
    assert_eq!(product.comparative_unit.unwrap().r#type, "l");
    assert!(product.url.starts_with("https://barbora.lv/p/"));
}

#[test]
fn skips_bad_records_and_distinguishes_empty_from_broken_search() {
    let good = fixture()["inventories"][0].clone();
    let mut invalid_id = good.clone();
    invalid_id["id"] = json!("123");
    let mut invalid_slug = good.clone();
    invalid_slug["url"] = json!("bad/path");
    let bad = vec![json!(null), invalid_id, invalid_slug];
    let mut mixed = bad.clone();
    mixed.insert(1, good.clone());

    let products = parse_search(&json!({"inventories": mixed})).unwrap();
    assert_eq!(products.len(), 1);
    assert_eq!(products[0].id, good["id"].as_str().unwrap());
    assert!(parse_search(&json!({"inventories": bad})).is_err());
    assert!(parse_search(&json!({})).is_err());
    assert!(
        parse_search(&json!({"inventories": []}))
            .unwrap()
            .is_empty()
    );
}
