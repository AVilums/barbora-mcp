use super::*;

#[test]
fn validates_weight_steps_without_rounding_up() {
    let kg = Unit {
        r#type: "kg".into(),
        min: 0.1,
        max: 3.0,
        step: 0.1,
    };
    assert!(validate_qty(0.3, &kg).is_ok());
    for q in [0.0, 0.35, 3.1, f64::NAN] {
        assert!(validate_qty(q, &kg).is_err());
    }
}

#[test]
fn rejects_misspelled_cart_fields() {
    for input in [
        r#"{"id":"1","qty":2}"#,
        r#"{"items":[{"id":"1","quantity":2,"qty":3}]}"#,
    ] {
        assert!(serde_json::from_str::<Cart>(input).is_err());
    }
}
