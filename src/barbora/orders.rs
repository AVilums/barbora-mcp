//! Past orders and their purchases.

use super::{Barbora, Error, MAX_ORDERS, fail, product_id, within};
use serde_json::{Value, json};

/// Barbora sends order IDs as strings or numbers.
fn order_id(value: &Value) -> Option<String> {
    match value {
        Value::String(id) => Some(id.clone()),
        Value::Number(id) => id.as_u64().map(|id| id.to_string()),
        _ => None,
    }
}

/// A fee Barbora lists among the purchases.
const SERVICE_FEE: &str = "000000000000009170";

impl Barbora {
    pub fn orders(&self, limit: usize) -> Result<Vec<Value>, Error> {
        within(limit, MAX_ORDERS, "orders")?;
        let mut orders: Vec<Value> = Vec::new();
        while orders.len() < limit {
            let size = (limit - orders.len()).min(20);
            let body = json!({"limit": size, "offset": orders.len()});
            let page = self.account_json("POST", "order/list", Some(&body))?;
            let rows = page["items"]
                .as_array()
                .ok_or_else(|| fail("Unknown order list format"))?;
            for row in rows.iter().take(size) {
                let id = order_id(&row["id"]).ok_or_else(|| fail("Unknown order format"))?;
                if orders.iter().any(|order| order["id"] == id.as_str()) {
                    return Err(fail("Order history changed during pagination"));
                }
                orders.push(json!({
                    "id": id,
                    "deliveryDate": row["deliveryDate"].as_str(),
                    "amount": row["amount"].as_f64(),
                    "status": row["status"].as_str(),
                }));
            }
            let total = page["count"].as_u64().and_then(|n| usize::try_from(n).ok());
            if rows.len() < size || total.is_some_and(|n| orders.len() >= n) {
                break;
            }
        }
        Ok(orders)
    }

    pub fn order(&self, id: &str) -> Result<Value, Error> {
        if id.is_empty()
            || id.len() > 100
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(fail("Expected an order ID from list_orders"));
        }
        let data = self.account_json("GET", &format!("order/{id}/history-summary"), None)?;
        let unknown = || fail("Unknown order detail format");
        if order_id(&data["id"]).ok_or_else(unknown)? != id {
            return Err(fail("Order ID mismatch"));
        }
        let mut items = Vec::new();
        for row in data["items"].as_array().ok_or_else(unknown)? {
            // Skip donations and fees before checking the fields groceries need.
            let item = row["id"].as_str().unwrap_or_default();
            if row["isDonation"] == true || product_id(item).is_err() || item == SERVICE_FEE {
                continue;
            }
            let (Some(name), Some(quantity)) = (row["name"].as_str(), row["quantity"].as_f64())
            else {
                return Err(unknown());
            };
            if quantity > 0.0 {
                items.push(json!({
                    "id": item,
                    "name": name,
                    "quantity": quantity,
                    "unit": row["unit"].as_str(),
                    "price": row["price"].as_f64(),
                }));
            }
        }
        Ok(json!({"id": id, "amount": data["amount"].as_f64(), "items": items}))
    }
}
