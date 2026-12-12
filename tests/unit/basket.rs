use super::*;

#[test]
fn reads_grouped_cart_and_rejects_missing_totals() {
    let line = json!({"id":"1","title":"Milk","quantity":1,"status":"active"});
    let data = json!({"items":[{"items":[line]}],"summary":{"prices":{"totalPrice":2.5}}});
    let cart = basket(&data).unwrap();
    assert_eq!(cart.items.len(), 1);
    assert_eq!(cart.total, 2.5);
    assert!(basket(&json!({"items":[]})).is_err());
}
