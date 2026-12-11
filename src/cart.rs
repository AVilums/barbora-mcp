use crate::account::Change;
use crate::barbora::{Barbora, Error, SITE, Unit, valid_id};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Cart {
    /// One product, or use items for a batch.
    id: Option<String>,
    /// Final quantity for a single product. Defaults to one.
    quantity: Option<f64>,
    items: Option<Vec<Item>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct Item {
    /// Product ID as returned by search_products.
    id: String,
    /// Desired final amount in the product's advertised order unit.
    quantity: f64,
}

#[derive(Serialize)]
pub struct Handoff {
    instructions: &'static str,
    lines: Vec<Line>,
    cart_url: String,
    verify_function: String,
}

#[derive(Serialize)]
struct Line {
    id: String,
    title: String,
    quantity: f64,
    unit: String,
    tab_url: String,
    browser_function: String,
}

fn validate_qty(q: f64, unit: &Unit) -> Result<(), Error> {
    let steps = (q - unit.min) / unit.step;
    if !q.is_finite()
        || q <= 0.0
        || q < unit.min
        || q > unit.max
        || !steps.is_finite()
        || unit.step <= 0.0
        || (steps - steps.round()).abs() > 0.000001
    {
        return Err(Error::Invalid(format!(
            "Expected {}–{} {} in increments of {}",
            unit.min, unit.max, unit.r#type, unit.step
        )));
    }
    Ok(())
}

impl Barbora {
    pub async fn cart(&self, cart: Cart) -> Result<serde_json::Value, Error> {
        let items = match (cart.id, cart.quantity, cart.items) {
            (Some(id), quantity, None) => vec![Item {
                id,
                quantity: quantity.unwrap_or(1.0),
            }],
            (None, None, Some(items)) => items,
            _ => {
                return Err(Error::Invalid(
                    "Supply id and optional quantity, or items".into(),
                ));
            }
        };
        if !(1..=30).contains(&items.len()) {
            return Err(Error::Invalid("Provide 1–30 products".into()));
        }
        let mut ids = HashSet::new();
        for item in &items {
            if !valid_id(&item.id) || !ids.insert(&item.id) {
                return Err(Error::Invalid(
                    "Expected distinct 18-digit product IDs".into(),
                ));
            }
        }
        let mut changes = Vec::new();
        let mut lines = Vec::new();
        let mut expected = Vec::new();
        for item in items {
            let p = self.product(&item.id).await?;
            if p.status != "active" {
                return Err(Error::Invalid(format!("{} is unavailable", p.title)));
            }
            validate_qty(item.quantity, &p.unit)?;
            if self.session.is_some() {
                changes.push(Change {
                    id: p.id,
                    quantity: item.quantity,
                });
                continue;
            }
            expected.push(serde_json::json!([p.id, p.url, item.quantity]));
            let args = serde_json::json!([p.id, item.quantity]);
            lines.push(Line {
                tab_url: format!("{SITE}/search?q={}", p.id),
                id: p.id,
                title: p.title,
                quantity: item.quantity,
                unit: p.unit.r#type,
                browser_function: format!(
                    "async () => ({}) (...{})",
                    include_str!("browser-cart.js").trim(),
                    args
                ),
            });
        }
        if let Some(session) = &self.session {
            return session.apply(changes).await;
        }
        Ok(serde_json::json!(Handoff {
            lines,
            verify_function: format!(
                "() => ({})({})",
                include_str!("verify-cart.js").trim(),
                serde_json::json!(expected)
            ),
            cart_url: format!("{SITE}/cart"),
            instructions: "Use the same shopper browser tab throughout. For each line navigate to tab_url, wait for the shop to load, and evaluate browser_function. If a shop prompt appears, let the shopper resolve it and retry. Stop on an error and report any earlier changes. After all lines, navigate to cart_url. Evaluate verify_function on the loaded cart page. Report success only when verified is true. Report any mismatch and the displayed total. Without browser access report pending. Leave checkout to the shopper.",
        }))
    }
}

#[cfg(test)]
mod tests {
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
}
