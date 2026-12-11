use crate::session::Session;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

pub const SITE: &str = "https://barbora.lv";

#[derive(Debug)]
pub enum Error {
    Auth,
    Invalid(String),
    Missing(String),
    Store(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Auth => {
                f.write_str("Barbora sign-in required. Check your Barbora email and password, then run barbora-mcp login and restart account mode.")
            }
            Self::Invalid(s) | Self::Missing(s) | Self::Store(s) => f.write_str(s),
        }
    }
}

#[derive(Clone)]
pub struct Barbora {
    client: Client,
    pub session: Option<Arc<Session>>,
}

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

fn parse(html: &str) -> Result<Vec<Product>, Error> {
    let unknown = || Error::Store("Unrecognized Barbora search page".into());
    let (_, state) = html
        .split_once("window.__remixContext = ")
        .ok_or_else(unknown)?;
    let state: Value = serde_json::Deserializer::from_str(state)
        .into_iter()
        .next()
        .ok_or_else(unknown)?
        .map_err(|_| unknown())?;
    let queries = state
        .pointer("/state/loaderData/routes~1($lang)._._main_layout.search/dehydratedState/queries")
        .and_then(Value::as_array)
        .ok_or_else(unknown)?;
    let data = queries
        .iter()
        .find(|q| {
            q.pointer("/queryKey/0/_id").and_then(Value::as_str) == Some("searchConstructorSearch")
        })
        .and_then(|q| q.pointer("/state/data/inventories"))
        .ok_or_else(unknown)?;
    let mut products = Vec::<Product>::deserialize(data)
        .map_err(|e| Error::Store(format!("Unexpected Barbora inventory: {e}")))?;
    for p in &mut products {
        if !valid_id(&p.id) || p.url.is_empty() || p.url.contains(['/', '?', '#']) {
            return Err(unknown());
        }
        p.url = format!("{SITE}/p/{}", p.url);
    }
    Ok(products)
}

impl Barbora {
    pub fn account(&self) -> Result<&Session, Error> {
        self.session.as_deref().ok_or(Error::Auth)
    }
    pub fn new(session: Option<Session>) -> Result<Self, Box<dyn std::error::Error>> {
        let client = Client::builder()
            .user_agent("barbora-mcp/0.1")
            .timeout(Duration::from_secs(20))
            .build()?;
        Ok(Self {
            client,
            session: session.map(Arc::new),
        })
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
        let response = self
            .client
            .get(format!("{SITE}/search"))
            .query(&[("q", q)])
            .send()
            .await
            .map_err(failed)?
            .error_for_status()
            .map_err(failed)?;
        let mut products = parse(&response.text().await.map_err(failed)?)?;
        products.truncate(limit);
        Ok(products)
    }

    pub async fn product(&self, id: &str) -> Result<Product, Error> {
        if !valid_id(id) {
            return Err(Error::Invalid(
                "Expected an 18-digit product ID, including leading zeroes".into(),
            ));
        }
        self.search(id, 60)
            .await?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| Error::Missing(format!("Product {id} unavailable in search")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_latvian_storefront() {
        let p = parse(include_str!("../tests/fixtures/search.html"))
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(p.promotion.unwrap().loyalty_card_required, Some(true));
        assert_eq!(p.comparative_unit.unwrap().r#type, "l");
        assert!(p.url.starts_with("https://barbora.lv/p/"));
        assert!(parse("<html/>").is_err());
    }
}
