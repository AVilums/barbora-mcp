use crate::{
    barbora::{Barbora, Error, Product},
    cart::Cart,
};
use rmcp::{
    ErrorData,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock},
    tool, tool_router,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Search {
    /// Search term in Latvian.
    #[serde(alias = "query")]
    q: String,
    pub limit: Option<usize>,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveCart {
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct Lookup {
    id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Recent {
    pub limit: Option<usize>,
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct OrderId {
    order_id: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Frequency {
    pub order_count: Option<usize>,
    pub min_frequency: Option<f64>,
}

#[derive(Clone)]
pub struct Tools(pub Barbora);

fn reply<T: Serialize>(result: Result<T, Error>) -> Result<CallToolResult, ErrorData> {
    match result {
        Ok(value) => {
            let text = serde_json::to_string(&value)
                .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
            Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
        }
        Err(e) => Ok(CallToolResult::error(vec![ContentBlock::text(
            e.to_string(),
        )])),
    }
}

#[tool_router(server_handler)]
impl Tools {
    fn session(&self) -> Result<&crate::session::Session, ErrorData> {
        self.0
            .account()
            .map_err(|e| ErrorData::invalid_request(e.to_string(), None))
    }

    #[tool(
        annotations(read_only_hint = true),
        description = "Search Barbora Latvia by Latvian product name. Returns EUR prices, unit prices, order units and loyalty conditions."
    )]
    async fn search_products(
        &self,
        Parameters(input): Parameters<Search>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(results(&self.0, input, 20).await)
    }

    #[tool(
        annotations(read_only_hint = true),
        description = "Find a Barbora Latvia product by its numeric code."
    )]
    async fn get_product(
        &self,
        Parameters(input): Parameters<Lookup>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(self.0.product(&input.id).await)
    }

    #[tool(
        description = "Set final quantities in the shopper's Barbora cart. Signed-in mode applies directly. For guest responses execute the browser steps. Report success only when verified is true."
    )]
    async fn add_to_cart(
        &self,
        Parameters(cart): Parameters<Cart>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(self.0.cart(cart).await)
    }

    #[tool(
        annotations(read_only_hint = true),
        description = "Read the signed-in cart, quantities, availability and EUR total."
    )]
    async fn view_cart(&self) -> Result<CallToolResult, ErrorData> {
        reply(self.session()?.view().await)
    }

    #[tool(
        description = "Save the entire current Barbora cart as a new named list. For today use the current Riga date in YYYY-MM-DD. Verify cart contents first."
    )]
    async fn save_cart(
        &self,
        Parameters(input): Parameters<SaveCart>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(self.session()?.save(&input.name).await)
    }

    #[tool(description = "Remove one product line from the signed-in cart.")]
    async fn remove_from_cart(
        &self,
        Parameters(input): Parameters<Lookup>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(self.session()?.remove(Some(&input.id)).await)
    }

    #[tool(description = "Remove every item. Only use when explicitly requested.")]
    async fn empty_cart(&self) -> Result<CallToolResult, ErrorData> {
        reply(self.session()?.remove(None).await)
    }

    #[tool(
        annotations(read_only_hint = true),
        description = "List recent Barbora orders, default 5, maximum 50."
    )]
    async fn list_orders(
        &self,
        Parameters(input): Parameters<Recent>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(self.session()?.orders(input.limit.unwrap_or(5)).await)
    }

    #[tool(
        annotations(read_only_hint = true),
        description = "Read the purchases from a previous order."
    )]
    async fn get_order(
        &self,
        Parameters(input): Parameters<OrderId>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(self.session()?.detail(&input.order_id).await)
    }

    #[tool(description = "Set quantities from one past order. Preserve unrelated products.")]
    async fn reorder_into_cart(
        &self,
        Parameters(input): Parameters<OrderId>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(self.session()?.reorder(&input.order_id).await)
    }

    #[tool(
        description = "Set products appearing in at least minFrequency of the latest orderCount orders. Defaults to 0.8 and 10."
    )]
    async fn add_repeating_items(
        &self,
        Parameters(input): Parameters<Frequency>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            self.session()?
                .repeating(
                    input.order_count.unwrap_or(10),
                    input.min_frequency.unwrap_or(0.8),
                )
                .await,
        )
    }
}

pub async fn results(
    client: &Barbora,
    input: Search,
    default: usize,
) -> Result<Vec<Product>, Error> {
    let limit = input.limit.unwrap_or(default);
    if !(1..=60).contains(&limit) {
        return Err(Error::Invalid("Choose 1–60 results".into()));
    }
    let mut products = client.search(&input.q).await?;
    products.truncate(limit);
    Ok(products)
}
