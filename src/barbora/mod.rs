mod basket;
mod cart;
mod catalog;
mod orders;
mod session;

pub use basket::Basket;
pub use cart::Cart;
pub use catalog::Product;
pub use orders::{Detail, Order};
pub use session::Session;

use reqwest::Client;
use std::sync::Arc;
use std::time::Duration;

pub const SITE: &str = "https://barbora.lv";

#[derive(Debug)]
pub enum Error {
    Auth,
    Invalid(String),
    Missing(String),
    Store(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Auth => {
                f.write_str("Barbora sign-in required. Check your Barbora email and password, then run barbora-mcp login and restart account mode.")
            }
            Self::Invalid(s) | Self::Missing(s) | Self::Store(s) => f.write_str(s),
        }
    }
}

#[derive(Clone)]
pub struct Barbora {
    client: Client,
    pub session: Option<Arc<Session>>,
}

impl Barbora {
    pub fn account(&self) -> Result<&Session, Error> {
        self.session.as_deref().ok_or(Error::Auth)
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
