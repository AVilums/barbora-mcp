use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Search {
    /// Search term in the store’s local language.
    #[serde(alias = "query")]
    pub q: String,
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveCart {
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Recent {
    limit: Option<usize>,
}

impl Recent {
    pub fn limit(&self) -> usize {
        self.limit.unwrap_or(5)
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Frequency {
    order_count: Option<usize>,
    min_frequency: Option<f64>,
}

impl Frequency {
    pub fn count(&self) -> usize {
        self.order_count.unwrap_or(10)
    }

    pub fn threshold(&self) -> f64 {
        self.min_frequency.unwrap_or(0.8)
    }
}
