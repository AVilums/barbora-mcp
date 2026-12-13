#![forbid(unsafe_code)]

mod barbora;
mod config;
mod transport;

use barbora::Barbora;
use config::Config;
use std::{error::Error, path::Path, process::ExitCode};

const HELP: &str = "barbora-mcp [--env-file PATH] [command]

  status    Verify account access by reading the cart
  serve     Start HTTP on BARBORA_BIND (default 127.0.0.1:8080)

With no command, start stdio MCP. Credentials come from BARBORA_EMAIL and
BARBORA_PASSWORD in the environment or .env in the current directory.
BARBORA_REGION selects the store (lv by default, ee or lt).
Account access over HTTP also requires BARBORA_ACCESS_KEY.";

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1).peekable();
    let env_file = if args.next_if(|arg| arg == "--env-file").is_some() {
        Some(args.next().ok_or("Expected a path after --env-file")?)
    } else {
        None
    };
    let command = args.next();
    if args.next().is_some() {
        return Err("Expected one command. See barbora-mcp --help".into());
    }
    let command = command
        .as_ref()
        .map(|arg| arg.to_str().ok_or("Invalid command"))
        .transpose()?;

    match command {
        Some("--help" | "-h" | "help") => println!("{HELP}"),
        Some("--version" | "-V") => println!("barbora-mcp {}", env!("CARGO_PKG_VERSION")),
        None | Some("status" | "serve") => {
            let config = Config::load(env_file.as_deref().map(Path::new))?;
            let credentials = config.credentials()?;
            let site = config.site()?;
            let http = (command == Some("serve"))
                .then(|| config.http(credentials.as_ref()))
                .transpose()?;
            let client = Barbora::new(site, credentials)?;
            if let Some(http) = http {
                transport::serve_http(client, http).await?;
            } else if command == Some("status") {
                client.account()?.view().await?;
                println!("Barbora account verified. Cart access works.");
            } else {
                transport::serve_stdio(client).await?;
            }
        }
        _ => return Err("Unknown command. See barbora-mcp --help".into()),
    }
    Ok(())
}
