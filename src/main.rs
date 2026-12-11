mod account;
mod api;
mod barbora;
mod cart;
mod input;
mod login;
mod orders;
mod session;
mod tools;

use rmcp::{ServiceExt, transport::stdio};

const HELP: &str = "barbora-mcp [command]

  login     Verify your Barbora credentials and save them in the OS keyring
  status    Check saved account access without changing your cart
  logout    Remove credentials from the keyring
  account   Start MCP over stdio with the saved account
  serve     Start HTTP on BARBORA_BIND (default 127.0.0.1:8080)

With no command, start stdio MCP. Both default stdio and serve use
BARBORA_EMAIL and BARBORA_PASSWORD when set. Private HTTP also requires
BARBORA_ACCESS_KEY.";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let command = args.next();
    if args.next().is_some() {
        return Err("Expected one command. See barbora-mcp --help".into());
    }
    match command.as_deref() {
        Some("--help" | "-h" | "help") => println!("{HELP}"),
        Some("--version" | "-V") => println!("barbora-mcp {}", env!("CARGO_PKG_VERSION")),
        Some("login") => login::login().await?,
        Some("logout") => login::logout()?,
        Some("status") => {
            login::saved()?.view().await.map_err(|e| e.to_string())?;
            println!("Saved account verified. Cart access works.");
        }
        None | Some("account") => {
            let session = if command.is_some() {
                Some(login::saved()?)
            } else {
                login::from_env()?
            };
            let client = barbora::Barbora::new(session)?;
            tools::Tools(client).serve(stdio()).await?.waiting().await?;
        }
        Some("serve") => {
            let client = barbora::Barbora::new(login::from_env()?)?;
            let addr = std::env::var("BARBORA_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into());
            let router = api::router(client)?;
            let listener = tokio::net::TcpListener::bind(addr).await?;
            eprintln!("Serving on {}", listener.local_addr()?);
            axum::serve(listener, router).await?;
        }
        _ => return Err("Unknown command. See barbora-mcp --help".into()),
    }
    Ok(())
}
