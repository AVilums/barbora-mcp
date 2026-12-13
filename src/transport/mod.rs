mod http;
mod input;
mod mcp;

use crate::barbora::Barbora;
pub use http::serve_http;
use rmcp::{ServiceExt, transport::stdio};

pub async fn serve_stdio(client: Barbora) -> Result<(), Box<dyn std::error::Error>> {
    mcp::Tools(client).serve(stdio()).await?.waiting().await?;
    Ok(())
}
