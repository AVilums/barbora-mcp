use crate::barbora::Credentials;
use std::{collections::HashMap, env, error::Error, fs, io, path::Path};

#[derive(Default)]
pub struct Config {
    file: HashMap<String, String>,
}

impl Config {
    pub fn load(path: Option<&Path>) -> Result<Self, Box<dyn Error>> {
        let file_path = path.unwrap_or(Path::new(".env"));
        let text = match fs::read_to_string(file_path) {
            Ok(text) => text,
            Err(error) if path.is_none() && error.kind() == io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(format!(
                    "Env file {} is missing. Copy .env.example to that path and fill in BARBORA_EMAIL and BARBORA_PASSWORD.",
                    file_path.display()
                )
                .into());
            }
            Err(_) => return Err(format!("Cannot read env file {}", file_path.display()).into()),
        };
        // Errors never quote the line. It may contain a password.
        let file = parse(&text)
            .map_err(|line| format!("Invalid env file {} at line {line}", file_path.display()))?;
        Ok(Self { file })
    }

    /// A setting from the environment, else from the file. Empty means unset.
    fn value(&self, name: &str) -> Result<Option<String>, Box<dyn Error>> {
        let value = match env::var(name) {
            Ok(value) => Some(value),
            Err(env::VarError::NotPresent) => self.file.get(name).cloned(),
            Err(env::VarError::NotUnicode(_)) => {
                return Err(format!("{name} must be valid UTF-8").into());
            }
        };
        Ok(value.filter(|value| !value.is_empty()))
    }

    pub fn site(&self) -> Result<&'static str, Box<dyn Error>> {
        let region = self.value("BARBORA_REGION")?.unwrap_or_else(|| "lv".into());
        match region.trim().to_ascii_lowercase().as_str() {
            "lv" => Ok("https://barbora.lv"),
            "ee" => Ok("https://barbora.ee"),
            "lt" => Ok("https://barbora.lt"),
            _ => Err("BARBORA_REGION must be lv, ee or lt".into()),
        }
    }

    pub fn credentials(&self) -> Result<Option<Credentials>, Box<dyn Error>> {
        let email = self.value("BARBORA_EMAIL")?.map(|s| s.trim().to_string());
        let email = email.filter(|s| !s.is_empty());
        let password = self.value("BARBORA_PASSWORD")?;
        match (email, password) {
            (Some(email), Some(password)) => Ok(Some(Credentials { email, password })),
            (None, None) => Ok(None),
            _ => Err("Set both BARBORA_EMAIL and BARBORA_PASSWORD in .env".into()),
        }
    }

    pub fn http(&self) -> Result<HttpConfig, Box<dyn Error>> {
        let credentials = self.credentials()?;
        let access_key = self.value("BARBORA_ACCESS_KEY")?;
        if let Some(key) = &access_key {
            if key.len() < 32
                || !key.bytes().all(|byte| byte.is_ascii_graphic())
                || key == "replace-with-a-random-64-character-hex-key"
                || credentials
                    .as_ref()
                    .is_some_and(|account| key == &account.password)
            {
                return Err(
                    "Set a separate random BARBORA_ACCESS_KEY (32+ printable ASCII characters)"
                        .into(),
                );
            }
        } else if credentials.is_some() {
            return Err("Account access over HTTP requires BARBORA_ACCESS_KEY".into());
        }

        Ok(HttpConfig {
            bind: self
                .value("BARBORA_BIND")?
                .unwrap_or_else(|| "127.0.0.1:8080".into()),
            public_host: self.value("BARBORA_PUBLIC_HOST")?,
            access_key,
        })
    }
}

/// Reads `KEY=value` lines and keeps the BARBORA_ settings. The first
/// definition wins. Values are literal: single quotes keep everything inside,
/// double quotes also allow `\n`, `\"` and `\\`, and unquoted values end at " #".
/// On error, returns the line number.
fn parse(text: &str) -> Result<HashMap<String, String>, usize> {
    let mut values = HashMap::new();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let (key, raw) = line.split_once('=').ok_or(index + 1)?;
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(index + 1);
        }
        let value = unquote(raw.trim_start()).ok_or(index + 1)?;
        if key.starts_with("BARBORA_") {
            values.entry(key.to_string()).or_insert(value);
        }
    }
    Ok(values)
}

fn unquote(raw: &str) -> Option<String> {
    let rest_is_comment = |rest: &str| rest.trim().is_empty() || rest.trim_start().starts_with('#');
    if let Some(inner) = raw.strip_prefix('\'') {
        let (value, rest) = inner.split_once('\'')?;
        return rest_is_comment(rest).then(|| value.into());
    }
    if let Some(inner) = raw.strip_prefix('"') {
        let mut value = String::new();
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return rest_is_comment(chars.as_str()).then_some(value),
                '\\' => match chars.next()? {
                    'n' => value.push('\n'),
                    other => value.push(other),
                },
                c => value.push(c),
            }
        }
        return None;
    }
    let value = raw.split(" #").next().unwrap_or_default();
    Some(value.trim_end().into())
}

pub struct HttpConfig {
    pub bind: String,
    pub public_host: Option<String>,
    pub access_key: Option<String>,
}

#[cfg(test)]
#[path = "../tests/unit/config.rs"]
mod tests;
