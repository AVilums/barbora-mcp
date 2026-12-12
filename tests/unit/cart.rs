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
