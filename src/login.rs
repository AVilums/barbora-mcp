use crate::barbora::Session;
use keyring::Entry;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Serialize, Deserialize)]
pub struct Credentials {
    pub email: String,
    pub password: String,
}

fn entry() -> Result<Entry> {
    Ok(Entry::new("barbora-mcp", "barbora.lv")?)
}

pub fn saved() -> Result<Session> {
    let value = entry()?.get_password().map_err(|error| match error {
        keyring::Error::NoEntry => "Run barbora-mcp login first.".to_owned(),
        _ => format!("Cannot read desktop keyring: {error}"),
    })?;
    let credentials = serde_json::from_str(&value)
        .map_err(|_| "Run barbora-mcp login to replace the previous cookie login.")?;
    Ok(Session::new(credentials))
}

pub fn from_env() -> Result<Option<Session>> {
    match (
        std::env::var("BARBORA_EMAIL"),
        std::env::var("BARBORA_PASSWORD"),
    ) {
        (Ok(email), Ok(password)) if !email.trim().is_empty() && !password.is_empty() => {
            Ok(Some(Session::new(Credentials {
                email: email.trim().into(),
                password,
            })))
        }
        (Err(std::env::VarError::NotPresent), Err(std::env::VarError::NotPresent)) => {
            if std::env::var_os("BARBORA_SESSION").is_some() {
                return Err(
                    "Replace BARBORA_SESSION with BARBORA_EMAIL and BARBORA_PASSWORD.".into(),
                );
            }
            Ok(None)
        }
        _ => Err("Set both BARBORA_EMAIL and BARBORA_PASSWORD.".into()),
    }
}

pub async fn login() -> Result<()> {
    eprint!("Barbora email: ");
    io::stderr().flush()?;
    let mut email = String::new();
    io::stdin().read_line(&mut email)?;
    let email = email.trim().to_owned();
    if email.is_empty() {
        return Err("Email required".into());
    }
    let password = rpassword::prompt_password("Barbora password: ")?;
    if password.is_empty() {
        return Err("Password required".into());
    }
    let credentials = Credentials { email, password };
    let value = serde_json::to_string(&credentials)?;
    Session::new(credentials)
        .view()
        .await
        .map_err(|e| e.to_string())?;
    entry()?.set_password(&value)?;
    eprintln!("Cart access verified. Barbora credentials saved in your OS keyring.");
    Ok(())
}

pub fn logout() -> Result<()> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {
            eprintln!("Local login cleared. Restart any running clients.");
            Ok(())
        }
        Err(error) => Err(error.into()),
    }
}
