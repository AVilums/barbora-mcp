use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Search {
    /// Search term in the store’s local language.
    #[serde(alias = "query")]
    pub q: String,
    #[schemars(range(min = 1, max = 60))]
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveCart {
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Recent {
    #[schemars(range(min = 1, max = 50))]
    limit: Option<usize>,
}

impl Recent {
    pub fn limit(&self) -> usize {
        self.limit.unwrap_or(5)
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Frequency {
    #[schemars(range(min = 1, max = 50))]
    order_count: Option<usize>,
    #[schemars(range(min = 0.1, max = 1.0))]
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
