mod account;
mod api;
mod barbora;
mod cart;
mod login;
mod orders;
mod session;
mod tools;

use rmcp::{ServiceExt, transport::stdio};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["login"] => return login::login().await,
        ["logout"] => return login::logout(),
        [] | ["account"] => {
            let session = if args.is_empty() {
                login::from_env()?
            } else {
                Some(login::saved()?)
            };
            let client = barbora::Barbora::new(session)?;
            tools::Tools(client).serve(stdio()).await?.waiting().await?;
        }
        ["serve"] => {
            let client = barbora::Barbora::new(login::from_env()?)?;
            let addr = std::env::var("BARBORA_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into());
            let router = api::router(client)?;
            let listener = tokio::net::TcpListener::bind(addr).await?;
            eprintln!("Serving on {}", listener.local_addr()?);
            axum::serve(listener, router).await?;
        }
        _ => {
            return Err("Usage: barbora-mcp [login|logout|account|serve]".into());
        }
    }
    Ok(())
}
