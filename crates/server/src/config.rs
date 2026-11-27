use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use serde::Deserialize;
use shared::Role;
use thiserror::Error;
use zeroize::Zeroizing;

pub const MIN_TOKEN_SECRET_BYTES: usize = 32;

const TOKEN_SECRET_VAR: &str = "ARKHIVE_TOKEN_SECRET";
const USERS_VAR: &str = "ARKHIVE_USERS";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("config file {} not found, copy config.example.json to config.json", .0.display())]
    Missing(PathBuf),
    #[error("cannot read config file {}: {source}", .path.display())]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid config file {}: {source}", .path.display())]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("invalid config: {0}")]
    Invalid(&'static str),
    #[error("{TOKEN_SECRET_VAR} is not set, see .env.example")]
    MissingTokenSecret,
    #[error("{TOKEN_SECRET_VAR} must be hex or base64 encoded")]
    BadTokenSecretEncoding,
    #[error("{TOKEN_SECRET_VAR} must decode to at least {MIN_TOKEN_SECRET_BYTES} bytes")]
    ShortTokenSecret,
    #[error("{USERS_VAR} entry {index} is invalid: {reason}")]
    BadUserEntry { index: usize, reason: &'static str },
    #[error("cannot parse .env file, wrap values that contain spaces in double quotes")]
    DotEnv,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub server: ServerConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub cert_path: PathBuf,
    pub key_path: PathBuf,
    pub documents_dir: PathBuf,
    pub users_path: PathBuf,
    pub token_ttl_minutes: u32,
    pub login_attempts_per_minute: u32,
}

impl Config {
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        let text = fs::read_to_string(path).map_err(|source| match source.kind() {
            ErrorKind::NotFound => ConfigError::Missing(path.to_owned()),
            _ => ConfigError::Read {
                path: path.to_owned(),
                source,
            },
        })?;
        let config: Config = serde_json::from_str(&text).map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source,
        })?;
        config.server.validate()?;
        Ok(config)
    }
}

impl ServerConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.token_ttl_minutes == 0 {
            return Err(ConfigError::Invalid("token_ttl_minutes must be at least 1"));
        }
        if self.login_attempts_per_minute == 0 {
            return Err(ConfigError::Invalid(
                "login_attempts_per_minute must be at least 1",
            ));
        }
        Ok(())
    }
}

pub struct EnvUser {
    pub username: String,
    pub password: Zeroizing<String>,
    pub role: Role,
    pub display_name: String,
}

pub struct Secrets {
    pub token_secret: Zeroizing<Vec<u8>>,
    pub env_users: Vec<EnvUser>,
}

impl Secrets {
    pub fn from_env() -> Result<Secrets, ConfigError> {
        let token_secret = std::env::var(TOKEN_SECRET_VAR).ok().map(Zeroizing::new);
        let users = std::env::var(USERS_VAR).ok().map(Zeroizing::new);
        Secrets::parse(
            token_secret.as_deref().map(String::as_str),
            users.as_deref().map(String::as_str),
        )
    }

    pub fn parse(token_secret: Option<&str>, users: Option<&str>) -> Result<Secrets, ConfigError> {
        let raw = token_secret
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or(ConfigError::MissingTokenSecret)?;
        let token_secret = decode_secret(raw)?;
        if token_secret.len() < MIN_TOKEN_SECRET_BYTES {
            return Err(ConfigError::ShortTokenSecret);
        }
        let env_users = match users {
            Some(value) => parse_env_users(value)?,
            None => Vec::new(),
        };
        Ok(Secrets {
            token_secret,
            env_users,
        })
    }
}

pub fn load_dotenv() -> Result<(), ConfigError> {
    match dotenvy::dotenv() {
        Ok(_) => Ok(()),
        Err(error) if error.not_found() => Ok(()),
        Err(_) => Err(ConfigError::DotEnv),
    }
}

fn decode_secret(raw: &str) -> Result<Zeroizing<Vec<u8>>, ConfigError> {
    if raw.len().is_multiple_of(2) && raw.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return hex::decode(raw)
            .map(Zeroizing::new)
            .map_err(|_| ConfigError::BadTokenSecretEncoding);
    }
    [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD]
        .iter()
        .find_map(|engine| engine.decode(raw).ok())
        .map(Zeroizing::new)
        .ok_or(ConfigError::BadTokenSecretEncoding)
}

fn parse_env_users(value: &str) -> Result<Vec<EnvUser>, ConfigError> {
    let mut users = Vec::new();
    for (position, entry) in value.split(';').enumerate() {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        users.push(parse_env_user(position + 1, entry)?);
    }
    Ok(users)
}

fn parse_env_user(index: usize, entry: &str) -> Result<EnvUser, ConfigError> {
    let bad = |reason| ConfigError::BadUserEntry { index, reason };
    let mut parts = entry.splitn(4, ':');
    let username = parts.next().map(str::trim).unwrap_or_default();
    let password = parts.next().unwrap_or_default();
    let role = parts.next().map(str::trim).unwrap_or_default();
    let display_name = parts.next().map(str::trim).unwrap_or_default();

    if username.is_empty() {
        return Err(bad("empty username"));
    }
    if password.is_empty() {
        return Err(bad("empty password"));
    }
    let role = match role.to_ascii_lowercase().as_str() {
        "guest" => Role::Guest,
        "staff" => Role::Staff,
        _ => return Err(bad("role must be guest or staff")),
    };
    if display_name.is_empty() {
        return Err(bad("empty display name"));
    }
    Ok(EnvUser {
        username: username.to_owned(),
        password: Zeroizing::new(password.to_owned()),
        role,
        display_name: display_name.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX_SECRET: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    #[test]
    fn hex_secret_decodes() {
        let secrets = Secrets::parse(Some(HEX_SECRET), None).unwrap();
        assert_eq!(secrets.token_secret.len(), 32);
        assert_eq!(secrets.token_secret[1], 0x11);
    }

    #[test]
    fn base64_secret_decodes() {
        let encoded = STANDARD.encode([7u8; 32]);
        let secrets = Secrets::parse(Some(&encoded), None).unwrap();
        assert_eq!(*secrets.token_secret, vec![7u8; 32]);
    }

    #[test]
    fn secret_is_trimmed() {
        let padded = format!("  {HEX_SECRET}\n");
        assert!(Secrets::parse(Some(&padded), None).is_ok());
    }

    #[test]
    fn short_secret_is_refused() {
        let short = hex::encode([1u8; 31]);
        assert!(matches!(
            Secrets::parse(Some(&short), None),
            Err(ConfigError::ShortTokenSecret)
        ));
    }

    #[test]
    fn missing_or_blank_secret_is_refused() {
        assert!(matches!(
            Secrets::parse(None, None),
            Err(ConfigError::MissingTokenSecret)
        ));
        assert!(matches!(
            Secrets::parse(Some("   "), None),
            Err(ConfigError::MissingTokenSecret)
        ));
    }

    #[test]
    fn garbage_secret_is_refused() {
        assert!(matches!(
            Secrets::parse(Some("not hex, not base64!"), None),
            Err(ConfigError::BadTokenSecretEncoding)
        ));
    }

    #[test]
    fn users_are_split_and_trimmed() {
        let raw = " alice:pw1:staff:Alice Example ; ;bob:pw2:GUEST:Bob: The Second ;";
        let secrets = Secrets::parse(Some(HEX_SECRET), Some(raw)).unwrap();
        assert_eq!(secrets.env_users.len(), 2);
        let alice = &secrets.env_users[0];
        assert_eq!(alice.username, "alice");
        assert_eq!(alice.password.as_str(), "pw1");
        assert_eq!(alice.role, Role::Staff);
        assert_eq!(alice.display_name, "Alice Example");
        let bob = &secrets.env_users[1];
        assert_eq!(bob.role, Role::Guest);
        assert_eq!(bob.display_name, "Bob: The Second");
    }

    #[test]
    fn bad_user_entries_are_refused_without_echoing_them() {
        for raw in [
            "alice:pw:staff",
            ":pw:staff:Alice",
            "alice::staff:Alice",
            "alice:pw:admin:Alice",
            "alice:pw:staff: ",
        ] {
            let error = Secrets::parse(Some(HEX_SECRET), Some(raw)).err().unwrap();
            assert!(matches!(error, ConfigError::BadUserEntry { index: 1, .. }));
            assert!(!error.to_string().contains("pw"));
        }
    }

    #[test]
    fn env_example_is_valid_dotenv() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.env.example");
        let file = fs::File::open(path).unwrap();
        let pairs: Vec<(String, String)> = dotenvy::from_read_iter(file)
            .collect::<Result<_, _>>()
            .unwrap();
        let users = pairs.iter().find(|(key, _)| key == USERS_VAR).unwrap();
        let secrets = Secrets::parse(Some(HEX_SECRET), Some(&users.1)).unwrap();
        assert_eq!(secrets.env_users.len(), 2);
        assert_eq!(secrets.env_users[0].display_name, "Alice Example");
    }

    #[test]
    fn missing_config_file_points_to_example() {
        let error = Config::load(Path::new("definitely-missing-config.json"))
            .err()
            .unwrap();
        assert!(error.to_string().contains("config.example.json"));
    }

    #[test]
    fn config_parses_example_shape() {
        let text = r#"{
            "server": {
                "host": "0.0.0.0", "port": 8443,
                "cert_path": "certs/server.pem", "key_path": "certs/server.key",
                "documents_dir": "data/documents", "users_path": "data/users.json",
                "token_ttl_minutes": 60, "login_attempts_per_minute": 10
            },
            "client": { "server_url": "https://localhost:8443", "ca_path": "certs/ca.pem" }
        }"#;
        let config: Config = serde_json::from_str(text).unwrap();
        assert_eq!(config.server.port, 8443);
        assert!(config.server.validate().is_ok());
    }

    #[test]
    fn zero_limits_are_refused() {
        let text = r#"{ "server": {
            "host": "h", "port": 1, "cert_path": "c", "key_path": "k",
            "documents_dir": "d", "users_path": "u",
            "token_ttl_minutes": 0, "login_attempts_per_minute": 10 } }"#;
        let config: Config = serde_json::from_str(text).unwrap();
        assert!(config.server.validate().is_err());
    }
}
