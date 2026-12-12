use super::*;

#[test]
fn counts_distinct_orders_and_uses_latest_quantity() {
    let detail = |qty| {
        serde_json::from_value::<Detail>(json!({
            "id":"order",
            "items":[{"id":"milk","name":"Milk","quantity":qty}]
        }))
        .unwrap()
    };
    let mut recent = detail(2);
    for _ in 0..2 {
        recent
            .items
            .push(serde_json::from_value(json!({"id":"rare","name":"Rare","quantity":1})).unwrap());
    }
    let result = staples(&[recent, detail(1)], 1.0);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].id, "milk");
    assert_eq!(result[0].quantity, 2.0);
}
