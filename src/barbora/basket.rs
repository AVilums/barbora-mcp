use super::{Error, Session, cart::Change, catalog::valid_id};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize)]
struct Line {
    id: String,
    title: String,
    quantity: f64,
    status: String,
    price: Option<f64>,
}

#[derive(Serialize)]
pub struct Basket {
    items: Vec<Line>,
    total: f64,
    packaging_fee: Option<f64>,
    delivery_fee: Option<f64>,
}

fn basket(data: &Value) -> Result<Basket, Error> {
    let unknown = || Error::Store("Unknown cart format".into());
    let mut items = Vec::new();
    for row in data["items"].as_array().ok_or_else(unknown)? {
        if let Some(group) = row["items"].as_array() {
            for item in group {
                items.push(Line::deserialize(item).map_err(|_| unknown())?)
            }
        } else {
            items.push(Line::deserialize(row).map_err(|_| unknown())?)
        }
    }
    let prices = &data["summary"]["prices"];
    Ok(Basket {
        items,
        total: prices["totalPrice"].as_f64().ok_or_else(unknown)?,
        packaging_fee: prices["packagingFee"].as_f64(),
        delivery_fee: prices["deliveryFee"].as_f64(),
    })
}

impl Basket {
    fn line(&self, id: &str) -> Option<&Line> {
        self.items.iter().find(|line| line.id == id)
    }
}

impl Session {
    pub async fn view(&self) -> Result<Basket, Error> {
        basket(&self.request(Method::GET, "cart", None).await?)
    }

    pub async fn save(&self, name: &str) -> Result<Value, Error> {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(Error::Invalid("Enter a saved cart name".into()));
        }
        let _guard = self.writes.lock().await;
        if self.view().await?.items.is_empty() {
            return Err(Error::Invalid("The cart is empty".into()));
        }
        let saved = self
            .request(
                Method::POST,
                "saved-cart",
                Some(json!({"name": name, "populateWithCart": true})),
            )
            .await?;
        if saved["name"].as_str() != Some(name) {
            return Err(Error::Store(
                "Save unconfirmed. Check saved carts before retrying.".into(),
            ));
        }
        Ok(json!({"name":name,"id":saved["id"]}))
    }

    pub async fn remove(&self, id: Option<&str>) -> Result<Basket, Error> {
        let _guard = self.writes.lock().await;
        let path = match id {
            Some(id) if valid_id(id) => format!("cart/item/{id}"),
            Some(_) => return Err(Error::Invalid("Expected an 18-digit product ID".into())),
            None => "cart/item?ignoreActive=false".into(),
        };
        self.request(Method::DELETE, &path, None).await?;
        let current = self.view().await?;
        if current
            .items
            .iter()
            .any(|line| id.is_none_or(|id| line.id == id))
        {
            return Err(Error::Store(
                "Barbora still lists the removed items. Check view_cart.".into(),
            ));
        }
        Ok(current)
    }

    async fn set_quantity(&self, change: &Change, existing: Option<&Line>) -> Result<bool, Error> {
        if let Some(line) = existing {
            if line.status != "active" || line.quantity == change.quantity {
                return Ok(false);
            }
            self.request(
                Method::PATCH,
                &format!("cart/item/{}", change.id),
                Some(json!({"quantity":change.quantity})),
            )
            .await?;
        } else {
            self.request(Method::POST, "cart/item", Some(json!(change)))
                .await?;
        }
        Ok(true)
    }

    pub async fn apply(&self, changes: Vec<Change>) -> Result<Value, Error> {
        let _guard = self.writes.lock().await;
        let before = self.view().await?;
        let mut errors = Vec::new();
        let mut unavailable = Vec::new();
        let mut changed = false;
        let mut processed = 0;
        for change in &changes {
            match self.set_quantity(change, before.line(&change.id)).await {
                Ok(wrote) => changed |= wrote,
                Err(e) => {
                    errors.push(json!({"id":change.id,"error":e.to_string()}));
                    break;
                }
            }
            processed += 1;
        }
        let (attempted, pending) = changes.split_at(processed);
        let mut snapshot;
        let mut current = &before;
        if changed || !errors.is_empty() {
            snapshot = self.view().await.map_err(|_| {
                Error::Store("Cart may have changed. Read view_cart before retrying.".into())
            })?;
            current = &snapshot;
        }
        let mut cleaned = false;
        for change in attempted {
            let id = &change.id;
            if current.line(id).is_some_and(|line| line.status != "active") {
                unavailable.push(id.as_str());
                if before.line(id).is_none() {
                    cleaned = true;
                    let path = format!("cart/item/{id}");
                    if let Err(e) = self.request(Method::DELETE, &path, None).await {
                        errors.push(json!({"id":id,"error":e.to_string()}));
                    }
                }
            }
        }
        if cleaned {
            snapshot = self.view().await?;
            current = &snapshot;
        }
        for change in attempted {
            let id = &change.id;
            if unavailable.contains(&id.as_str()) {
                continue;
            }
            match current.line(id) {
                Some(line) if line.status == "active" => {
                    if (line.quantity - change.quantity).abs() >= 0.000001 {
                        errors.push(json!({
                            "id": id, "error": "Quantity mismatch",
                            "requestedQuantity": change.quantity, "actualQuantity": line.quantity
                        }));
                    }
                }
                _ => errors.push(json!({"id": id, "error": "Product missing or inactive in cart"})),
            }
        }
        Ok(json!({
            "verified":errors.is_empty() && unavailable.is_empty(),
            "processed":processed,
            "unconfirmed":pending.iter().map(|c| &c.id).collect::<Vec<_>>(),
            "outOfStock":unavailable,
            "errors":errors,
            "cart":current
        }))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/basket.rs"]
mod tests;
