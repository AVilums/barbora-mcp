use crate::{
    account::Change,
    barbora::{Error, valid_id},
    session::Session,
};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Order {
    #[serde(deserialize_with = "identifier")]
    pub id: String,
    pub delivery_date: Option<String>,
    pub amount: Option<f64>,
    pub status: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Detail {
    #[serde(deserialize_with = "identifier")]
    pub id: String,
    pub amount: Option<f64>,
    pub items: Vec<Purchase>,
}

#[derive(Serialize, Deserialize)]
pub struct Purchase {
    pub id: String,
    pub name: String,
    pub quantity: f64,
    pub unit: Option<String>,
    pub price: Option<f64>,
    #[serde(default, rename = "isDonation", skip_serializing)]
    donation: bool,
}

fn identifier<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    match Value::deserialize(input)? {
        Value::String(id) => Ok(id),
        Value::Number(id) if id.is_u64() => Ok(id.to_string()),
        _ => Err(serde::de::Error::custom("Invalid order ID")),
    }
}

impl Session {
    pub async fn orders(&self, limit: usize) -> Result<Vec<Order>, Error> {
        if !(1..=50).contains(&limit) {
            return Err(Error::Invalid("Choose 1–50 orders".into()));
        }
        let mut orders = Vec::new();
        while orders.len() < limit {
            let size = (limit - orders.len()).min(20);
            let page = self
                .request(
                    Method::POST,
                    "order/list",
                    Some(json!({"limit":size,"offset":orders.len()})),
                )
                .await?;
            let rows = page["items"]
                .as_array()
                .ok_or_else(|| Error::Store("Unknown order list format".into()))?;
            for row in rows.iter().take(size) {
                let order = Order::deserialize(row)
                    .map_err(|_| Error::Store("Unknown order format".into()))?;
                if orders.iter().any(|o: &Order| o.id == order.id) {
                    return Err(Error::Store(
                        "Order history changed during pagination".into(),
                    ));
                }
                orders.push(order);
            }
            if rows.len() < size
                || page["count"]
                    .as_u64()
                    .is_some_and(|n| orders.len() >= n as usize)
            {
                break;
            }
        }
        Ok(orders)
    }

    pub async fn detail(&self, id: &str) -> Result<Detail, Error> {
        if id.is_empty()
            || id.len() > 100
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(Error::Invalid(
                "Expected an order ID from list_orders".into(),
            ));
        }
        let data = self
            .request(Method::GET, &format!("order/{id}/history-summary"), None)
            .await?;
        let mut order: Detail = serde_json::from_value(data)
            .map_err(|_| Error::Store("Unknown order detail format".into()))?;
        if order.id != id {
            return Err(Error::Store("Order ID mismatch".into()));
        }
        order.items.retain(|p| {
            !p.donation && valid_id(&p.id) && p.id != "000000000000009170" && p.quantity > 0.0
        });
        Ok(order)
    }

    pub async fn reorder(&self, id: &str) -> Result<Value, Error> {
        let order = self.detail(id).await?;
        self.apply(staples(&[order], 1.0)).await
    }

    pub async fn repeating(&self, count: usize, frequency: f64) -> Result<Value, Error> {
        if !(0.1..=1.0).contains(&frequency) {
            return Err(Error::Invalid("minFrequency must be 0.1–1".into()));
        }
        let orders = self.orders(count).await?;
        let mut history = Vec::new();
        for order in orders {
            history.push(self.detail(&order.id).await?)
        }
        let changes = staples(&history, frequency);
        let result = self.apply(changes).await?;
        Ok(json!({"ordersAnalyzed":history.len(),"minFrequency":frequency,"result":result}))
    }
}

// History is newest first. Count a product once per order and keep its latest quantity.
fn staples(history: &[Detail], frequency: f64) -> Vec<Change> {
    let mut products = BTreeMap::new();
    for order in history {
        let mut seen = HashSet::new();
        for item in &order.items {
            if seen.insert(&item.id) {
                let pair = products.entry(&item.id).or_insert((item.quantity, 0usize));
                pair.1 += 1;
            }
        }
    }
    products
        .into_iter()
        .filter(|(_, (_, n))| *n as f64 / history.len() as f64 >= frequency)
        .map(|(id, (quantity, _))| Change {
            id: id.clone(),
            quantity,
        })
        .collect()
}

#[cfg(test)]
mod tests {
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
            recent.items.push(
                serde_json::from_value(json!({"id":"rare","name":"Rare","quantity":1})).unwrap(),
            );
        }
        let result = staples(&[recent, detail(1)], 1.0);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].id, "milk");
        assert_eq!(result[0].quantity, 2.0);
    }
}
