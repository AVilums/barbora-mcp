mod http;
mod input;
mod mcp;

use crate::barbora::Barbora;
use rmcp::{ServiceExt, transport::stdio};

pub async fn serve_stdio(client: Barbora) -> Result<(), Box<dyn std::error::Error>> {
    mcp::Tools(client).serve(stdio()).await?.waiting().await?;
    Ok(())
}

pub async fn serve_http(client: Barbora) -> Result<(), Box<dyn std::error::Error>> {
    let addr = std::env::var("BARBORA_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let router = http::router(client)?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    eprintln!("Serving on {}", listener.local_addr()?);
    axum::serve(listener, router).await?;
    Ok(())
}
