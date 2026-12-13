use super::{Barbora, Error};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Product {
    id: String,
    pub(super) title: String,
    url: String,
    price: f64,
    comparative_unit: Option<UnitPrice>,
    promotion: Option<Promotion>,
    pub(super) unit: Unit,
    pub(super) status: String,
    pub(super) shop_code: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct UnitPrice {
    price: f64,
    r#type: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Promotion {
    old_price: Option<f64>,
    loyalty_card_required: Option<bool>,
    discount_type: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(super) struct Unit {
    pub(super) r#type: String,
    pub(super) min: f64,
    pub(super) max: f64,
    pub(super) step: f64,
}

pub(super) fn valid_id(s: &str) -> bool {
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
    async fn catalog_get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, Error> {
        let response = if let Some(session) = &self.session {
            session
                .fetch(reqwest::Method::GET, path, query, None)
                .await?
        } else {
            self.client
                .get(format!("{}/proxy/api/v1/{path}", self.site))
                .header("x-target", "")
                .query(query)
                .send()
                .await
                .map_err(|_| Error::Store("Cannot reach Barbora catalogue".into()))?
        };
        let operation = match path.strip_prefix("product/") {
            Some(id) if response.status() == reqwest::StatusCode::NOT_FOUND => {
                return Err(Error::Store(format!("Product {id} not found")));
            }
            Some(_) => "product lookup",
            None => "search",
        };
        let failed = |e| Error::Store(format!("Barbora {operation} failed: {e}"));
        response
            .error_for_status()
            .map_err(failed)?
            .json()
            .await
            .map_err(failed)
    }

    pub async fn search(&self, q: &str, limit: usize) -> Result<Vec<Product>, Error> {
        if !(1..=60).contains(&limit) {
            return Err(Error::Invalid("Choose 1–60 results".into()));
        }
        let q = q.trim();
        if q.is_empty() || q.chars().count() > 160 {
            return Err(Error::Invalid("Enter a query of 1–160 characters".into()));
        }
        let data = self
            .catalog_get(
                "search/constructor/search",
                &[
                    ("SearchText", q),
                    ("Offset", "0"),
                    ("Limit", &limit.to_string()),
                ],
            )
            .await?;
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
        let product = self.catalog_get(&format!("product/{id}"), &[]).await?;
        storefront_product(self.site, product)
            .filter(|product| product.id == id)
            .ok_or_else(|| Error::Store(format!("Unexpected Barbora response for product {id}")))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/catalog.rs"]
mod tests;
