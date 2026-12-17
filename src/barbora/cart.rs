//! The signed-in cart: reading it, setting quantities, saving and emptying it.

use super::{Barbora, Error, MAX_ITEMS, fail, product_id, within};
use serde_json::{Value, json};
use std::{collections::HashSet, thread};

/// A requested final quantity for one product.
pub struct Change {
    pub id: String,
    pub quantity: f64,
}

/// Quantities closer than this are equal; they are decimals sent as floats.
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[derive(Clone)]
struct Line {
    id: String,
    quantity: f64,
    active: bool,
}

/// The cart as Barbora reports it: `lines` for checks, `json` for agents.
#[derive(Clone)]
pub(super) struct Cart {
    lines: Vec<Line>,
    json: Value,
}

impl Cart {
    fn line(&self, id: &str) -> Option<&Line> {
        self.lines.iter().find(|line| line.id == id)
    }

    fn parse(data: &Value) -> Result<Self, Error> {
        let unknown = || fail("Unknown cart format");
        let mut lines = Vec::new();
        let mut items = Vec::new();
        for row in data["items"].as_array().ok_or_else(unknown)? {
            // Lines can come grouped, for example by delivery type.
            let group = match row["items"].as_array() {
                Some(group) => group.as_slice(),
                None => std::slice::from_ref(row),
            };
            for item in group {
                let (Some(id), Some(title), Some(quantity), Some(status)) = (
                    item["id"].as_str(),
                    item["title"].as_str(),
                    item["quantity"].as_f64(),
                    item["status"].as_str(),
                ) else {
                    return Err(unknown());
                };
                let price = item["price"].as_f64();
                let status = (status != "active").then_some(status);
                items.push(json!({"id": id, "title": title, "quantity": quantity, "status": status, "price": price}));
                lines.push(Line {
                    id: id.into(),
                    quantity,
                    active: status.is_none(),
                });
            }
        }
        let prices = &data["summary"]["prices"];
        let json = json!({
            "items": items,
            "total": prices["totalPrice"].as_f64().ok_or_else(unknown)?,
            "packaging_fee": prices["packagingFee"].as_f64(),
            "delivery_fee": prices["deliveryFee"].as_f64(),
        });
        Ok(Self { lines, json })
    }
}

/// Checks a quantity against a product's order unit, such as 0.1–3 kg in steps of 0.1.
fn check_quantity(q: f64, unit: &Value) -> Result<(), Error> {
    let number = |key: &str| unit[key].as_f64().unwrap_or(f64::NAN);
    let (min, max, step) = (number("min"), number("max"), number("step"));
    let steps = (q - min) / step;
    if !(q > 0.0 && q >= min && q <= max && step > 0.0 && same(steps, steps.round())) {
        let kind = unit["type"].as_str().unwrap_or("units");
        return Err(fail(format!(
            "Expected {min}–{max} {kind} in increments of {step}"
        )));
    }
    Ok(())
}

impl Barbora {
    pub fn cart(&self) -> Result<Value, Error> {
        Ok(self.read_cart()?.json)
    }

    pub(super) fn read_cart(&self) -> Result<Cart, Error> {
        Cart::parse(&self.account_json("GET", "cart", None)?)
    }

    /// Checks every product, then sets the final quantities in the cart.
    pub fn set_cart(&self, items: &[Change]) -> Result<Value, Error> {
        let account = self.account()?;
        within(items.len(), MAX_ITEMS, "products")?;
        let mut ids = HashSet::new();
        for item in items {
            if !ids.insert(product_id(&item.id)?) {
                return Err(fail(format!("Product {} is listed twice", item.id)));
            }
        }
        let _writing = account.write_lock();
        // The product checks, four lookups at a time, and the starting cart
        // read do not depend on each other, so they run together.
        let before = thread::scope(|scope| {
            let cart = scope.spawn(|| self.read_cart());
            let checks: Vec<_> = items
                .chunks(items.len().div_ceil(4))
                .map(|chunk| scope.spawn(|| chunk.iter().try_for_each(|item| self.check(item))))
                .collect();
            for check in checks {
                check
                    .join()
                    .unwrap_or_else(|_| Err(fail("Product check failed")))?;
            }
            cart.join()
                .unwrap_or_else(|_| Err(fail("Cart read failed")))
        })?;
        self.apply(items, &before)
    }

    fn check(&self, item: &Change) -> Result<(), Error> {
        let product = self.product(&item.id)?;
        let title = product["title"].as_str().unwrap_or_default();
        if !product["status"].is_null() {
            return Err(fail(format!("{title} is unavailable")));
        }
        check_quantity(item.quantity, &product["unit"])
            .map_err(|error| fail(format!("{title} ({}) — {error}", item.id)))
    }

    pub fn save_cart(&self, name: &str) -> Result<Value, Error> {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(fail("Enter a saved cart name"));
        }
        let _writing = self.account()?.write_lock();
        if self.read_cart()?.lines.is_empty() {
            return Err(fail("The cart is empty"));
        }
        let body = json!({"name": name, "populateWithCart": true});
        let saved = self.account_json("POST", "saved-cart", Some(&body))?;
        if saved["name"].as_str() != Some(name) {
            return Err(fail("Save unconfirmed. Check saved carts before retrying."));
        }
        Ok(json!({"name": name, "id": saved["id"]}))
    }

    /// Removes one line, or every line when `id` is None.
    pub fn remove(&self, id: Option<&str>) -> Result<Value, Error> {
        let path = match id {
            Some(id) => format!("cart/item/{}", product_id(id)?),
            None => "cart/item?ignoreActive=false".into(),
        };
        let _writing = self.account()?.write_lock();
        self.account_json("DELETE", &path, None)?;
        let current = self.read_cart()?;
        if current
            .lines
            .iter()
            .any(|line| id.is_none_or(|id| line.id == id))
        {
            return Err(fail(
                "Barbora still lists the removed items. Check view_cart.",
            ));
        }
        Ok(current.json)
    }

    /// Applies changes to the cart read as `before`, in order, stopping at the
    /// first failure. Then reads the cart back, removes new lines that turned
    /// out unavailable, and checks every attempted quantity. The caller holds
    /// the write lock.
    pub(super) fn apply(&self, changes: &[Change], before: &Cart) -> Result<Value, Error> {
        let mut errors = Vec::new();
        let mut wrote = false;
        let mut processed = 0;
        for change in changes {
            match self.set_quantity(change, before.line(&change.id)) {
                Ok(written) => wrote |= written,
                Err(e) => {
                    errors.push(json!({"id": change.id, "error": e.to_string()}));
                    break;
                }
            }
            processed += 1;
        }
        let (attempted, pending) = changes.split_at(processed);
        let reread = || {
            self.read_cart()
                .map_err(|_| fail("Cart may have changed. Read view_cart before retrying."))
        };
        let mut current = if wrote || !errors.is_empty() {
            reread()?
        } else {
            before.clone()
        };

        let unavailable: Vec<&str> = attempted
            .iter()
            .map(|change| change.id.as_str())
            .filter(|id| current.line(id).is_some_and(|line| !line.active))
            .collect();
        let added: Vec<&str> = unavailable
            .iter()
            .copied()
            .filter(|id| before.line(id).is_none())
            .collect();
        for id in &added {
            if let Err(e) = self.account_json("DELETE", &format!("cart/item/{id}"), None) {
                errors.push(json!({"id": id, "error": e.to_string()}));
            }
        }
        if !added.is_empty() {
            current = reread()?;
        }

        for change in attempted
            .iter()
            .filter(|c| !unavailable.contains(&c.id.as_str()))
        {
            match current.line(&change.id) {
                Some(line) if line.active && same(line.quantity, change.quantity) => {}
                Some(line) if line.active => errors.push(json!({
                    "id": change.id, "error": "Quantity mismatch",
                    "requestedQuantity": change.quantity, "actualQuantity": line.quantity
                })),
                _ => errors
                    .push(json!({"id": change.id, "error": "Product missing or inactive in cart"})),
            }
        }
        Ok(json!({
            "verified": errors.is_empty() && unavailable.is_empty(),
            "processed": processed,
            "unconfirmed": pending.iter().map(|c| &c.id).collect::<Vec<_>>(),
            "outOfStock": unavailable,
            "errors": errors,
            "cart": current.json
        }))
    }

    /// Returns whether it wrote. Unavailable and unchanged lines are left alone.
    fn set_quantity(&self, change: &Change, existing: Option<&Line>) -> Result<bool, Error> {
        let quantity = change.quantity;
        match existing {
            Some(line) if !line.active || same(line.quantity, quantity) => return Ok(false),
            Some(_) => {
                let path = format!("cart/item/{}", change.id);
                self.account_json("PATCH", &path, Some(&json!({"quantity": quantity})))?
            }
            None => {
                let body = json!({"id": change.id, "quantity": quantity});
                self.account_json("POST", "cart/item", Some(&body))?
            }
        };
        Ok(true)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/cart.rs"]
mod tests;
