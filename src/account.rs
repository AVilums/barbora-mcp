use crate::{
    barbora::{Error, valid_id},
    session::Session,
};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, Serialize)]
pub struct Change {
    pub id: String,
    pub quantity: f64,
}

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

    pub async fn apply(&self, changes: Vec<Change>) -> Result<Value, Error> {
        let _guard = self.writes.lock().await;
        let before = self.view().await?;
        let mut errors = Vec::new();
        let mut unavailable = Vec::new();
        let mut attempted = Vec::new();
        let requested: Vec<_> = changes.iter().map(|change| change.id.clone()).collect();
        for change in changes {
            let id = &change.id;
            let existing = before.items.iter().find(|line| line.id == *id);
            if existing
                .is_some_and(|line| line.quantity == change.quantity || line.status != "active")
            {
                attempted.push(change);
                continue;
            }
            let result = if existing.is_some() {
                self.request(
                    Method::PATCH,
                    &format!("cart/item/{id}"),
                    Some(json!({"quantity":change.quantity})),
                )
                .await
            } else {
                self.request(Method::POST, "cart/item", Some(json!(&change)))
                    .await
            };
            if let Err(e) = result {
                errors.push(json!({"id":id,"error":e.to_string()}));
                break;
            }
            attempted.push(change);
        }
        let mut current = self.view().await.map_err(|_| {
            Error::Store("Cart may have changed. Read view_cart before retrying.".into())
        })?;
        // Only remove unavailable lines introduced by this operation.
        for change in &attempted {
            if current
                .items
                .iter()
                .any(|line| line.id == change.id && line.status != "active")
            {
                unavailable.push(change.id.clone());
                if !before.items.iter().any(|line| line.id == change.id) {
                    let path = format!("cart/item/{}", change.id);
                    if let Err(e) = self.request(Method::DELETE, &path, None).await {
                        errors.push(json!({"id":change.id,"error":e.to_string()}));
                    }
                }
            }
        }
        if !unavailable.is_empty() {
            current = self.view().await?;
        }
        for change in &attempted {
            if unavailable.contains(&change.id) {
                continue;
            }
            let line = current.items.iter().find(|line| line.id == change.id);
            if !line.is_some_and(|line| {
                line.status == "active" && (line.quantity - change.quantity).abs() < 0.000001
            }) {
                errors.push(json!({"id":change.id,"error":"Unavailable or quantity mismatch"}));
            }
        }
        Ok(json!({
            "verified":errors.is_empty() && unavailable.is_empty(),
            "processed":attempted.len(),
            "unconfirmed":&requested[attempted.len()..],
            "outOfStock":unavailable,
            "errors":errors,
            "cart":current
        }))
    }
}

#[cfg(test)]
mod tests {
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
}
