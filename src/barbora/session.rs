//! Signing in and keeping the session cookies.

use super::{Barbora, Error, fail};
use serde_json::json;
use std::sync::{Mutex, MutexGuard, PoisonError};

pub struct Credentials {
    pub email: String,
    pub password: String,
}

/// Session cookies. `generation` changes on every sign-in, so when several
/// requests find the session expired, only the first signs in again.
#[derive(Default)]
struct Jar {
    generation: u64,
    cookies: Vec<(String, String)>,
}

impl Jar {
    fn header(&self) -> String {
        let pairs: Vec<_> = self
            .cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        pairs.join("; ")
    }

    fn store(&mut self, set_cookies: &[String]) {
        for line in set_cookies {
            let mut parts = line.split(';');
            let Some((name, value)) = parts.next().and_then(|pair| pair.split_once('=')) else {
                continue;
            };
            let (name, value) = (name.trim(), value.trim());
            let expired =
                value.is_empty() || parts.any(|attr| attr.trim().eq_ignore_ascii_case("max-age=0"));
            self.cookies.retain(|(existing, _)| existing != name);
            if !expired {
                self.cookies.push((name.into(), value.into()));
            }
        }
    }
}

pub struct Account {
    credentials: Credentials,
    jar: Mutex<Jar>,
    writes: Mutex<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Account {
    pub(super) fn new(credentials: Credentials) -> Self {
        Self {
            credentials,
            jar: Mutex::default(),
            writes: Mutex::default(),
        }
    }

    /// Serializes cart changes so each one sees the result of the last.
    pub(super) fn write_lock(&self) -> MutexGuard<'_, ()> {
        lock(&self.writes)
    }

    /// Keeps cookies a reply set, unless the session was renewed meanwhile.
    pub(super) fn keep_cookies(&self, generation: u64, set_cookies: &[String]) {
        let mut jar = lock(&self.jar);
        if jar.generation == generation {
            jar.store(set_cookies);
        }
    }

    #[cfg(test)]
    pub(super) fn sign_in_as(&self, cookie: &str) {
        let mut jar = lock(&self.jar);
        jar.cookies = vec![(".BRBAUTH".into(), cookie.into())];
        jar.generation += 1;
    }
}

impl Barbora {
    /// Returns the session generation and cookie header, signing in when
    /// there is no session or the caller's `expired` generation is current.
    pub(super) fn signed_in(
        &self,
        account: &Account,
        expired: Option<u64>,
    ) -> Result<(u64, String), Error> {
        let mut jar = lock(&account.jar);
        if !jar.cookies.is_empty() && expired != Some(jar.generation) {
            return Ok((jar.generation, jar.header()));
        }
        jar.cookies.clear();
        let payload = json!({
            "email": account.credentials.email,
            "password": account.credentials.password,
            "rememberMe": false
        });
        let reply = self
            .send("POST", "auth/login", "login", None, Some(&payload))
            .map_err(|_| fail("Cannot reach Barbora login"))?;
        let mut fresh = Jar::default();
        fresh.store(&reply.cookies);
        match reply.status {
            429 => return Err(fail("Login rate limited. Try later.")),
            500..=599 => return Err(fail("Barbora login unavailable")),
            200..=299 if fresh.cookies.iter().any(|(name, _)| name == ".BRBAUTH") => {}
            _ => return Err(Error::Auth),
        }
        jar.cookies = fresh.cookies;
        jar.generation += 1;
        Ok((jar.generation, jar.header()))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/session.rs"]
mod tests;
