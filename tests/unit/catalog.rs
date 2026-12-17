use super::*;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../fixtures/search.json")).unwrap()
}

#[test]
fn keeps_agent_fields_and_links_safe_slugs() {
    let row = fixture()["inventories"][0].clone();
    let product = parse_search(&fixture()).unwrap().pop().unwrap();
    assert_eq!(product["shopCode"], "R600");
    assert_eq!(product["promotion"]["loyaltyCardRequired"], true);
    assert_eq!(product["comparativeUnit"]["type"], "l");
    assert!(product.get("url").is_none());
    for region in ["lv", "ee", "lt"] {
        let site = format!("https://barbora.{region}");
        assert!(
            link(&site, &row)
                .unwrap()
                .starts_with(&format!("{site}/p/"))
        );
    }
    for slug in ["bad/path", "..", "", "a b", "a?b"] {
        assert_eq!(link("https://barbora.lv", &json!({"url": slug})), None);
    }
}

#[test]
fn skips_bad_records_and_distinguishes_empty_from_broken_search() {
    let good = fixture()["inventories"][0].clone();
    let mut invalid_id = good.clone();
    invalid_id["id"] = json!("123");
    let mut no_price = good.clone();
    no_price["price"] = Value::Null;
    let bad = vec![json!(null), invalid_id, no_price];
    let mut mixed = bad.clone();
    mixed.insert(1, good.clone());

    let products = parse_search(&json!({"inventories": mixed})).unwrap();
    assert_eq!(products.len(), 1);
    assert_eq!(products[0]["id"], good["id"]);
    assert!(parse_search(&json!({"inventories": bad})).is_err());
    assert!(parse_search(&json!({})).is_err());
    assert!(
        parse_search(&json!({"inventories": []}))
            .unwrap()
            .is_empty()
    );
}
