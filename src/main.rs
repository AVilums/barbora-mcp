mod account;
mod api;
mod barbora;
mod cart;
mod orders;
mod session;
mod tools;

use rmcp::{ServiceExt, transport::stdio};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let client = barbora::Barbora::new()?;
    match args.as_slice() {
        [] => {
            tools::Tools(client).serve(stdio()).await?.waiting().await?;
        }
        [mode] if mode == "serve" => {
            let addr = std::env::var("BARBORA_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into());
            let router = api::router(client)?;
            let listener = tokio::net::TcpListener::bind(addr).await?;
            eprintln!("Serving on {}", listener.local_addr()?);
            axum::serve(listener, router).await?;
        }
        _ => return Err("Usage: barbora-mcp [serve]".into()),
    }
    Ok(())
}
