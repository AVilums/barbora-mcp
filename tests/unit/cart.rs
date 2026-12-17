use super::*;

#[test]
fn validates_weight_steps_without_rounding_up() {
    let kg = json!({"type": "kg", "min": 0.1, "max": 3.0, "step": 0.1});
    assert!(check_quantity(0.3, &kg).is_ok());
    for q in [0.0, 0.35, 3.1, f64::NAN] {
        assert!(check_quantity(q, &kg).is_err());
    }
    assert!(check_quantity(1.0, &json!({"type": "kg"})).is_err());
}

#[test]
fn reads_grouped_cart_and_rejects_missing_totals() {
    let line = json!({"id":"1","title":"Milk","quantity":1,"status":"active"});
    let data = json!({"items":[{"items":[line]}],"summary":{"prices":{"totalPrice":2.5,"packagingFee":0.2,"deliveryFee":1.0}}});
    let cart = Cart::parse(&data).unwrap();
    assert_eq!(cart.lines.len(), 1);
    assert_eq!(cart.json["total"], 2.5);
    assert_eq!(cart.json["packaging_fee"], 0.2);
    assert_eq!(cart.json["delivery_fee"], 1.0);
    assert_eq!(cart.json["items"][0]["title"], "Milk");
    assert!(Cart::parse(&json!({"items":[]})).is_err());
}
