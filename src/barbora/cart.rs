use super::{
    Barbora, Error, Product, SITE,
    catalog::{Unit, valid_id},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Cart {
    /// One product, or use items for a batch.
    id: Option<String>,
    /// Final quantity for a single product. Defaults to one.
    quantity: Option<f64>,
    items: Option<Vec<Change>>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Change {
    /// Product ID as returned by search_products.
    pub id: String,
    /// Desired final amount in the product's advertised order unit.
    pub quantity: f64,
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
            (Some(id), quantity, None) => vec![Change {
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
        let mut lines = Vec::new();
        for item in &items {
            let product = self.product(&item.id).await?;
            if product.status != "active" {
                return Err(Error::Invalid(format!("{} is unavailable", product.title)));
            }
            validate_qty(item.quantity, &product.unit).map_err(|error| {
                Error::Invalid(format!("{} ({}) — {error}", product.title, item.id))
            })?;
            if self.session.is_none() {
                lines.push((product, item.quantity));
            }
        }
        match &self.session {
            Some(session) => session.apply(items).await,
            None => Ok(browser_steps(lines)),
        }
    }
}

fn browser_steps(products: Vec<(Product, f64)>) -> serde_json::Value {
    use serde_json::json;
    let mut lines = Vec::new();
    let mut expected = Vec::new();
    for (product, quantity) in products {
        expected.push(json!([product.id, product.url, quantity]));
        let args = json!([product.id, quantity]);
        lines.push(json!({
            "tab_url": format!("{SITE}/search?q={}", product.id),
            "id": product.id,
            "title": product.title,
            "quantity": quantity,
            "unit": product.unit.r#type,
            "browser_function": format!("async () => ({}) (...{args})",include_str!("../browser/browser-cart.js").trim())
        }));
    }
    json!({
        "lines":lines,
        "verify_function":format!("() => ({})({})",include_str!("../browser/verify-cart.js").trim(),json!(expected)),
        "cart_url":format!("{SITE}/cart"),
        "instructions": "Use one shopper tab. For each line open tab_url, wait for the shop and run browser_function. Stop on errors and report earlier changes. Let the shopper resolve prompts. Open cart_url and run verify_function. Report mismatches and total. Without verification report pending. Leave checkout to the shopper."
    })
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
