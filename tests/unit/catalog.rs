use super::*;
use serde_json::json;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../fixtures/search.json")).unwrap()
}

#[test]
fn sends_requested_search_limit() {
    let store = Barbora::new("https://barbora.lv", None).unwrap();
    let request = store.search_request("piens", 5).build().unwrap();
    assert!(
        request
            .url()
            .query_pairs()
            .any(|(key, value)| key == "Limit" && value == "5")
    );
}

#[test]
fn builds_links_for_the_selected_store() {
    for region in ["lv", "ee", "lt"] {
        let site = format!("https://barbora.{region}");
        let product = parse_search(&site, &fixture()).unwrap().pop().unwrap();
        assert_eq!(product.promotion.unwrap().loyalty_card_required, Some(true));
        assert_eq!(product.comparative_unit.unwrap().r#type, "l");
        assert!(product.url.starts_with(&format!("{site}/p/")));
    }
}

#[test]
fn skips_bad_records_and_distinguishes_empty_from_broken_search() {
    let site = "https://barbora.lv";
    let good = fixture()["inventories"][0].clone();
    let mut invalid_id = good.clone();
    invalid_id["id"] = json!("123");
    let mut invalid_slug = good.clone();
    invalid_slug["url"] = json!("bad/path");
    let bad = vec![json!(null), invalid_id, invalid_slug];
    let mut mixed = bad.clone();
    mixed.insert(1, good.clone());

    let products = parse_search(site, &json!({"inventories": mixed})).unwrap();
    assert_eq!(products.len(), 1);
    assert_eq!(products[0].id, good["id"].as_str().unwrap());
    assert!(parse_search(site, &json!({"inventories": bad})).is_err());
    assert!(parse_search(site, &json!({})).is_err());
    assert!(
        parse_search(site, &json!({"inventories": []}))
            .unwrap()
            .is_empty()
    );
}
