use super::{
    Barbora, Error,
    catalog::{Unit, valid_id},
};
use futures_util::{TryStreamExt, stream};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cart {
    /// One product, or use items for a batch.
    id: Option<String>,
    /// Final quantity for a single product. Defaults to one.
    quantity: Option<f64>,
    #[schemars(length(min = 1, max = 30))]
    items: Option<Vec<Change>>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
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
        let session = self.account()?;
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
        stream::iter(items.iter().map(Ok))
            .try_for_each_concurrent(4, |item| async move {
                let product = self.product(&item.id).await?;
                if product.status != "active" {
                    return Err(Error::Invalid(format!("{} is unavailable", product.title)));
                }
                validate_qty(item.quantity, &product.unit).map_err(|error| {
                    Error::Invalid(format!("{} ({}) — {error}", product.title, item.id))
                })
            })
            .await?;
        session.apply(items).await
    }
}

#[cfg(test)]
#[path = "../../tests/unit/cart.rs"]
mod tests;
