mod barbora;
mod login;
mod transport;

const HELP: &str = "barbora-mcp [command]

  login     Verify your Barbora credentials and save them in the OS keyring
  status    Check saved account access without changing your cart
  logout    Remove credentials from the keyring
  account   Start MCP over stdio with the saved account
  serve     Start HTTP on BARBORA_BIND (default 127.0.0.1:8080)

Use --env-file PATH before a command to load credentials from a file.
Otherwise, .env in the current directory is loaded when present.
Environment variables take precedence over values in the file.
With no command, start stdio MCP. Private HTTP also requires BARBORA_ACCESS_KEY.";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let first = args.next();
    let command = if first.as_deref() == Some("--env-file") {
        let path = args.next().ok_or("Expected a path after --env-file")?;
        dotenvy::from_path(&path).map_err(|error| format!("Cannot load {path}: {error}"))?;
        args.next()
    } else {
        if first.as_deref() != Some("--help") && first.as_deref() != Some("-h") {
            match dotenvy::dotenv() {
                Ok(_) => {}
                Err(dotenvy::Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("Cannot load .env: {error}").into()),
            }
        }
        first
    };
    if args.next().is_some() {
        return Err("Expected one command. See barbora-mcp --help".into());
    }
    match command.as_deref() {
        Some("--help" | "-h" | "help") => println!("{HELP}"),
        Some("--version" | "-V") => println!("barbora-mcp {}", env!("CARGO_PKG_VERSION")),
        Some("login") => login::login().await?,
        Some("logout") => login::logout()?,
        Some("status") => {
            let session = match login::from_env()? {
                Some(session) => session,
                None => login::saved()?,
            };
            session.view().await.map_err(|e| e.to_string())?;
            println!("Barbora account verified. Cart access works.");
        }
        None | Some("account") => {
            let session = match login::from_env()? {
                Some(session) => Some(session),
                None if command.is_some() => Some(login::saved()?),
                None => None,
            };
            let client = barbora::Barbora::new(session)?;
            transport::serve_stdio(client).await?;
        }
        Some("serve") => {
            let client = barbora::Barbora::new(login::from_env()?)?;
            transport::serve_http(client).await?;
        }
        _ => return Err("Unknown command. See barbora-mcp --help".into()),
    }
    Ok(())
}
