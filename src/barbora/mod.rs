//! The Barbora storefront API: catalogue, cart, saved carts and orders.

mod cart;
mod catalog;
mod orders;
mod session;

pub use cart::Change;
pub use session::Credentials;

use crate::http::{Client, Reply};
use serde_json::Value;
use session::Account;
use std::{
    fmt::{self, Write as _},
    io,
};

#[derive(Debug)]
pub enum Error {
    NotConfigured,
    Auth,
    /// Anything else, worded for the agent.
    Message(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConfigured => f.write_str("Barbora account setup required. Copy .env.example to .env, fill in BARBORA_EMAIL and BARBORA_PASSWORD, then set the MCP arguments to [\"--env-file\", \"/absolute/path/to/.env\"] and restart the client."),
            Self::Auth => f.write_str("Barbora rejected sign-in or the session. Check BARBORA_EMAIL and BARBORA_PASSWORD and restart the client after editing .env."),
            Self::Message(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

pub fn fail(message: impl Into<String>) -> Error {
    Error::Message(message.into())
}

const API: &str = "/proxy/api/v1";

/// Most search results, orders and cart items one request may ask for.
pub const MAX_RESULTS: usize = 60;
pub const MAX_ORDERS: usize = 50;
pub const MAX_ITEMS: usize = 30;

fn within(n: usize, max: usize, what: &str) -> Result<(), Error> {
    if (1..=max).contains(&n) {
        Ok(())
    } else {
        Err(fail(format!("Choose 1–{max} {what}")))
    }
}

fn product_id(id: &str) -> Result<&str, Error> {
    if id.len() == 18 && id.bytes().all(|b| b.is_ascii_digit()) {
        Ok(id)
    } else {
        Err(fail(format!(
            "Expected an 18-digit product ID, including leading zeroes, not {id:?}"
        )))
    }
}

pub struct Barbora {
    pub site: &'static str,
    client: Client,
    account: Option<Account>,
}

impl Barbora {
    pub fn new(site: &'static str, credentials: Option<Credentials>) -> Self {
        Self {
            site,
            client: Client::new(site),
            account: credentials.map(Account::new),
        }
    }

    pub fn account(&self) -> Result<&Account, Error> {
        self.account.as_ref().ok_or(Error::NotConfigured)
    }

    /// Sends an API request the way the storefront page `page` would.
    fn send(
        &self,
        method: &str,
        path: &str,
        page: &str,
        cookie: Option<&str>,
        body: Option<&Value>,
    ) -> io::Result<Reply> {
        let referer = format!("{}/{page}", self.site);
        let mut headers = vec![
            ("x-target", ""),
            ("origin", self.site),
            ("referer", &referer),
        ];
        headers.extend(cookie.map(|cookie| ("cookie", cookie)));
        self.client
            .send(method, &format!("{API}/{path}"), &headers, body)
    }

    /// Sends an API request, signed in when there is an account: the catalogue
    /// then shows the prices and stock of the cart's store.
    fn api(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Reply, Error> {
        let send = |cookie| {
            self.send(method, path, "cart", cookie, body).map_err(|_| {
                fail("Cannot reach Barbora. If a cart change was under way, check the cart before retrying.")
            })
        };
        let Some(account) = &self.account else {
            return send(None);
        };
        let cookie_path = format!("{API}/{}", path.split('?').next().unwrap_or_default());
        let (mut generation, cookie) = self.signed_in(account, None, &cookie_path)?;
        let mut reply = send(Some(&cookie))?;
        if matches!(reply.status, 401 | 403) {
            let (renewed, cookie) = self.signed_in(account, Some(generation), &cookie_path)?;
            generation = renewed;
            reply = send(Some(&cookie))?;
        }
        match reply.status {
            401 | 403 => Err(Error::Auth),
            429 => Err(fail("Barbora rate limit reached. Try again later.")),
            _ => {
                account.keep_cookies(generation, &cookie_path, &reply.cookies);
                Ok(reply)
            }
        }
    }

    /// Sends a request that needs an account and reads its JSON reply.
    fn account_json(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, Error> {
        self.account()?;
        json(self.api(method, path, body)?)
    }
}

/// Reads a successful JSON reply. An empty reply is null.
fn json(reply: Reply) -> Result<Value, Error> {
    match reply.status {
        200..=299 if reply.body.is_empty() => Ok(Value::Null),
        200..=299 => {
            serde_json::from_slice(&reply.body).map_err(|_| fail("Expected JSON from Barbora"))
        }
        status => Err(fail(format!("Barbora returned HTTP {status}"))),
    }
}

/// Encodes text for a query string, as a browser form would.
fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'*' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "../../tests/unit/barbora.rs"]
mod tests;
