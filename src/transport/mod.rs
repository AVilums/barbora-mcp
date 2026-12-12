mod http;
mod input;
mod mcp;

use crate::{barbora::Barbora, config::HttpConfig};
use rmcp::{ServiceExt, transport::stdio};

pub async fn serve_stdio(client: Barbora) -> Result<(), Box<dyn std::error::Error>> {
    mcp::Tools(client).serve(stdio()).await?.waiting().await?;
    Ok(())
}

pub async fn serve_http(
    client: Barbora,
    config: HttpConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let router = http::router(
        client,
        config.public_host.as_deref(),
        config.access_key.as_deref(),
    );
    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    eprintln!("Serving on {}", listener.local_addr()?);
    axum::serve(listener, router).await?;
    Ok(())
}
