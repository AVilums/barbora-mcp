mod basket;
mod cart;
mod catalog;
mod orders;
mod session;

pub use basket::Basket;
pub use cart::Cart;
pub use catalog::Product;
pub use orders::{Detail, Order};
pub use session::{Credentials, Session};

use reqwest::Client;
use std::sync::Arc;
use std::time::Duration;

pub const SITE: &str = "https://barbora.lv";

#[derive(Debug)]
pub enum Error {
    NotConfigured,
    Auth,
    Invalid(String),
    Missing(String),
    Store(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured => f.write_str("Barbora account setup required. Copy .env.example to .env, fill in BARBORA_EMAIL and BARBORA_PASSWORD, then set the MCP arguments to [\"--env-file\", \"/absolute/path/to/.env\"] and restart the client."),
            Self::Auth => f.write_str("Barbora rejected sign-in or the session. Check BARBORA_EMAIL and BARBORA_PASSWORD and restart the client after editing .env."),
            Self::Invalid(s) | Self::Missing(s) | Self::Store(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone)]
pub struct Barbora {
    client: Client,
    session: Option<Arc<Session>>,
}

impl Barbora {
    pub fn account(&self) -> Result<&Session, Error> {
        self.session.as_deref().ok_or(Error::NotConfigured)
    }
    pub fn new(session: Option<Session>) -> Result<Self, Box<dyn std::error::Error>> {
        let client = Client::builder()
            .user_agent("barbora-mcp/0.1")
            .timeout(Duration::from_secs(20))
            .build()?;
        Ok(Self {
            client,
            session: session.map(Arc::new),
        })
    }
}
