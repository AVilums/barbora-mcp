use super::{Barbora, Error};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Product {
    pub id: String,
    pub title: String,
    pub url: String,
    pub price: f64,
    pub comparative_unit: Option<UnitPrice>,
    pub promotion: Option<Promotion>,
    pub unit: Unit,
    pub status: String,
    pub shop_code: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct UnitPrice {
    pub price: f64,
    pub r#type: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Promotion {
    pub old_price: Option<f64>,
    pub loyalty_card_required: Option<bool>,
    pub discount_type: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Unit {
    pub r#type: String,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

pub fn valid_id(s: &str) -> bool {
    s.len() == 18 && s.bytes().all(|b| b.is_ascii_digit())
}

fn storefront_product(site: &str, mut product: Product) -> Option<Product> {
    let slug = &product.url;
    if !valid_id(&product.id)
        || slug.is_empty()
        || matches!(slug.as_str(), "." | "..")
        || slug.contains(['/', '\\', '?', '#'])
        || slug.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    product.url = format!("{site}/p/{slug}");
    Some(product)
}

fn parse_search(site: &str, data: &Value) -> Result<Vec<Product>, Error> {
    let rows = data["inventories"]
        .as_array()
        .ok_or_else(|| Error::Store("Unrecognized Barbora search response".into()))?;
    let products: Vec<_> = rows
        .iter()
        .filter_map(|row| storefront_product(site, Product::deserialize(row).ok()?))
        .collect();
    if products.is_empty() && !rows.is_empty() {
        return Err(Error::Store(
            "Barbora search returned no readable products".into(),
        ));
    }
    Ok(products)
}

impl Barbora {
    async fn catalog_get(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<reqwest::Response, Error> {
        if let Some(session) = &self.session {
            return session.fetch(reqwest::Method::GET, path, query, None).await;
        }
        self.client
            .get(format!("{}/proxy/api/v1/{path}", self.site))
            .header("x-target", "")
            .query(query)
            .send()
            .await
            .map_err(|_| Error::Store("Cannot reach Barbora catalogue".into()))
    }

    pub async fn search(&self, q: &str, limit: usize) -> Result<Vec<Product>, Error> {
        if !(1..=60).contains(&limit) {
            return Err(Error::Invalid("Choose 1–60 results".into()));
        }
        let q = q.trim();
        if q.is_empty() || q.chars().count() > 160 {
            return Err(Error::Invalid("Enter a query of 1–160 characters".into()));
        }
        let failed = |e: reqwest::Error| Error::Store(format!("Barbora search failed: {e}"));
        let data = self
            .catalog_get(
                "search/constructor/search",
                &[
                    ("SearchText", q),
                    ("Offset", "0"),
                    ("Limit", &limit.to_string()),
                ],
            )
            .await?
            .error_for_status()
            .map_err(failed)?
            .json()
            .await
            .map_err(failed)?;
        let mut products = parse_search(self.site, &data)?;
        products.truncate(limit);
        Ok(products)
    }

    pub async fn product(&self, id: &str) -> Result<Product, Error> {
        if !valid_id(id) {
            return Err(Error::Invalid(
                "Expected an 18-digit product ID, including leading zeroes".into(),
            ));
        }
        let failed =
            |e: reqwest::Error| Error::Store(format!("Barbora product lookup failed: {e}"));
        let response = self.catalog_get(&format!("product/{id}"), &[]).await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(Error::Store(format!("Product {id} not found")));
        }
        let product = response
            .error_for_status()
            .map_err(failed)?
            .json()
            .await
            .map_err(failed)?;
        storefront_product(self.site, product)
            .filter(|product| product.id == id)
            .ok_or_else(|| Error::Store(format!("Unexpected Barbora response for product {id}")))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/catalog.rs"]
mod tests;
