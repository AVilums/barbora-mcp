//! Product search and lookup.

use super::{Barbora, Error, MAX_RESULTS, encode, fail, json, product_id, within};
use serde_json::{Value, json};

/// Keeps the fields agents use from a Barbora product record. Records without
/// a usable ID, price, status or order unit are rejected; malformed optional details
/// become null. `status` is null while the product is available.
fn product(row: &Value) -> Option<Value> {
    let id = row["id"].as_str().filter(|id| product_id(id).is_ok())?;
    let unit = &row["unit"];
    let unit_price = &row["comparativeUnit"];
    let promotion = &row["promotion"];
    Some(json!({
        "id": id,
        "shopCode": row["shopCode"].as_str(),
        "title": row["title"].as_str()?,
        "price": row["price"].as_f64()?,
        "comparativeUnit": match (unit_price["price"].as_f64(), unit_price["type"].as_str()) {
            (Some(price), Some(kind)) => json!({"price": price, "type": kind}),
            _ => Value::Null,
        },
        "promotion": if promotion.is_object() {
            json!({
                "oldPrice": promotion["oldPrice"].as_f64(),
                "loyaltyCardRequired": promotion["loyaltyCardRequired"].as_bool(),
                "discountType": promotion["discountType"].as_str(),
            })
        } else {
            Value::Null
        },
        "unit": {
            "type": unit["type"].as_str()?,
            "min": unit["min"].as_f64()?,
            "max": unit["max"].as_f64()?,
            "step": unit["step"].as_f64()?,
        },
        "status": Some(row["status"].as_str()?).filter(|status| *status != "active"),
    }))
}

/// The product's storefront page, if its slug is a safe path segment.
fn link(site: &str, row: &Value) -> Option<String> {
    let slug = row["url"].as_str()?;
    let unsafe_char = |c: char| c.is_whitespace() || c.is_control() || "/\\?#".contains(c);
    if slug.is_empty() || matches!(slug, "." | "..") || slug.chars().any(unsafe_char) {
        return None;
    }
    Some(format!("{site}/p/{slug}"))
}

fn parse_search(data: &Value) -> Result<Vec<Value>, Error> {
    let rows = data["inventories"]
        .as_array()
        .ok_or_else(|| fail("Unrecognized Barbora search response"))?;
    let products: Vec<_> = rows.iter().filter_map(product).collect();
    if products.is_empty() && !rows.is_empty() {
        return Err(fail("Barbora search returned no readable products"));
    }
    Ok(products)
}

impl Barbora {
    pub fn search(&self, q: &str, limit: usize) -> Result<Vec<Value>, Error> {
        within(limit, MAX_RESULTS, "results")?;
        let q = q.trim();
        if q.is_empty() || q.chars().count() > 160 {
            return Err(fail("Enter a query of 1–160 characters"));
        }
        let path = format!(
            "search/constructor/search?SearchText={}&Offset=0&Limit={limit}",
            encode(q)
        );
        let mut products = parse_search(&json(self.api("GET", &path, None)?)?)?;
        products.truncate(limit);
        Ok(products)
    }

    /// One product with its storefront link, which search leaves out to
    /// keep results short.
    pub fn product(&self, id: &str) -> Result<Value, Error> {
        let reply = self.api("GET", &format!("product/{}", product_id(id)?), None)?;
        if reply.status == 404 {
            return Err(fail(format!("Product {id} not found")));
        }
        let row = json(reply)?;
        let mut found = product(&row)
            .filter(|product| product["id"] == id)
            .ok_or_else(|| fail(format!("Unexpected Barbora response for product {id}")))?;
        found["url"] = json!(link(self.site, &row));
        Ok(found)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/catalog.rs"]
mod tests;
