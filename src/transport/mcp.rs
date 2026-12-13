use super::input::{Frequency, Recent, SaveCart, Search};
use crate::barbora::{Barbora, Cart, Error, Session};
use rmcp::{
    ErrorData, ServerHandler,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Lookup {
    id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct OrderId {
    order_id: String,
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

#[tool_handler]
impl ServerHandler for Tools {
    fn get_info(&self) -> ServerConfig {
        let config = ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "barbora-mcp",
                env!("CARGO_PKG_VERSION"),
            ));
        let mut instructions = format!(
            "Use the local language of {} for product searches.",
            self.0.site
        );
        if let Err(error) = self.0.account() {
            instructions.push_str(&format!(" {error}"));
        }
        config.with_instructions(instructions)
    }
}

#[tool_router]
impl Tools {
    fn session(&self) -> Result<&Session, ErrorData> {
        self.0
            .account()
            .map_err(|e| ErrorData::invalid_request(e.to_string(), None))
    }

    #[tool(
        annotations(read_only_hint = true),
        description = "Search Barbora by local product name. Returns EUR prices, unit prices, order units and loyalty conditions."
    )]
    async fn search_products(
        &self,
        Parameters(input): Parameters<Search>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(self.0.search(&input.q, input.limit.unwrap_or(20)).await)
    }

    #[tool(
        annotations(read_only_hint = true),
        description = "Find a Barbora product by its numeric code."
    )]
    async fn get_product(
        &self,
        Parameters(input): Parameters<Lookup>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(self.0.product(&input.id).await)
    }

    #[tool(
        description = "Set final quantities in the signed-in Barbora cart. Report success only when verified is true."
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
        description = "Save the entire current Barbora cart as a new named list. For today use the store’s local date in YYYY-MM-DD. Verify cart contents first."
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
        reply(self.session()?.orders(input.limit()).await)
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
                .repeating(input.count(), input.threshold())
                .await,
        )
    }
}
