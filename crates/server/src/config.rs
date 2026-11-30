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
    #[serde(default = "guest_allowed_by_default")]
    pub allow_guest: bool,
}

fn guest_allowed_by_default() -> bool {
    true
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
        let mut config: Config =
            serde_json::from_str(&text).map_err(|source| ConfigError::Parse {
                path: path.to_owned(),
                source,
            })?;
        config.server.validate()?;
        let absolute = std::path::absolute(path).map_err(|source| ConfigError::Read {
            path: path.to_owned(),
            source,
        })?;
        let dir = config_dir(&absolute);
        for relative in [
            &mut config.server.cert_path,
            &mut config.server.key_path,
            &mut config.server.documents_dir,
            &mut config.server.users_path,
        ] {
            if !relative.is_absolute() {
                *relative = dir.join(&*relative);
            }
        }
        Ok(config)
    }
}

fn config_dir(path: &Path) -> &Path {
    path.parent().unwrap_or_else(|| Path::new("."))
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
    pub admin: bool,
    pub display_name: String,
}

pub struct Secrets {
    pub token_secret: Zeroizing<Vec<u8>>,
    pub env_users: Vec<EnvUser>,
}

impl Secrets {
    pub fn from_env(config_path: &Path) -> Result<Secrets, ConfigError> {
        let (file_secret, file_users) = dotenv_values(config_dir(config_path), Path::new("."))?;
        let token_secret = std::env::var(TOKEN_SECRET_VAR)
            .ok()
            .map(Zeroizing::new)
            .or(file_secret);
        let users = std::env::var(USERS_VAR)
            .ok()
            .map(Zeroizing::new)
            .or(file_users);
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

type DotenvValues = (Option<Zeroizing<String>>, Option<Zeroizing<String>>);

fn dotenv_values(config_dir: &Path, working_dir: &Path) -> Result<DotenvValues, ConfigError> {
    let mut secret = None;
    let mut users = None;
    for dir in [config_dir, working_dir] {
        let entries = match dotenvy::from_path_iter(dir.join(".env")) {
            Ok(entries) => entries,
            Err(error) if error.not_found() => continue,
            Err(_) => return Err(ConfigError::DotEnv),
        };
        for entry in entries {
            let (key, value) = entry.map_err(|_| ConfigError::DotEnv)?;
            let value = Zeroizing::new(value);
            match key.as_str() {
                TOKEN_SECRET_VAR if secret.is_none() => secret = Some(value),
                USERS_VAR if users.is_none() => users = Some(value),
                _ => {}
            }
        }
        break;
    }
    Ok((secret, users))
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
    let (role, admin) = match role.to_ascii_lowercase().as_str() {
        "guest" => (Role::Guest, false),
        "staff" => (Role::Staff, false),
        "admin" => (Role::Staff, true),
        _ => return Err(bad("role must be guest, staff or admin")),
    };
    if display_name.is_empty() {
        return Err(bad("empty display name"));
    }
    Ok(EnvUser {
        username: username.to_owned(),
        password: Zeroizing::new(password.to_owned()),
        role,
        admin,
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
    fn env_admin_is_staff_with_account_permissions() {
        let secrets =
            Secrets::parse(Some(HEX_SECRET), Some("operator:temporary:admin:Operator")).unwrap();
        assert_eq!(secrets.env_users[0].role, Role::Staff);
        assert!(secrets.env_users[0].admin);
    }

    #[test]
    fn bad_user_entries_are_refused_without_echoing_them() {
        for raw in [
            "alice:pw:staff",
            ":pw:staff:Alice",
            "alice::staff:Alice",
            "alice:pw:owner:Alice",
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
        assert!(secrets.env_users.is_empty());
    }

    #[test]
    fn env_users_keep_display_names_with_spaces() {
        let file = "ARKHIVE_USERS='a:p$1:staff:Shift Lead;b:q:guest:Front Desk'";
        let pairs: Vec<(String, String)> = dotenvy::from_read_iter(file.as_bytes())
            .collect::<Result<_, _>>()
            .unwrap();
        let secrets = Secrets::parse(Some(HEX_SECRET), Some(&pairs[0].1)).unwrap();
        let users: Vec<_> = secrets
            .env_users
            .iter()
            .map(|user| {
                (
                    user.password.as_str(),
                    user.role,
                    user.display_name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            users,
            [
                ("p$1", Role::Staff, "Shift Lead"),
                ("q", Role::Guest, "Front Desk")
            ]
        );
    }

    #[test]
    fn missing_config_file_points_to_example() {
        let error = Config::load(Path::new("definitely-missing-config.json"))
            .err()
            .unwrap();
        assert!(error.to_string().contains("config.example.json"));
    }

    #[test]
    fn config_resolves_relative_paths_and_keeps_absolute_paths() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut config: serde_json::Value =
            serde_json::from_str(include_str!("../../../config.example.json")).unwrap();
        let paths = [
            ("cert_path", "certs/server.pem"),
            ("key_path", "certs/server.key"),
            ("documents_dir", "data/documents"),
            ("users_path", "data/users.json"),
        ];
        let absolute = dir.path().join("external");
        for keep_absolute in [false, true] {
            for (key, relative) in paths {
                let value = if keep_absolute {
                    absolute.join(relative)
                } else {
                    PathBuf::from(relative)
                };
                config["server"][key] = serde_json::json!(value);
            }
            let base = if keep_absolute { &absolute } else { dir.path() };
            let expected = paths.map(|(_, relative)| base.join(relative));
            fs::write(&path, config.to_string()).unwrap();
            let config = Config::load(&path).unwrap().server;
            assert_eq!(
                [
                    config.cert_path,
                    config.key_path,
                    config.documents_dir,
                    config.users_path
                ],
                expected
            );
        }
    }

    #[test]
    fn dotenv_prefers_config_directory_and_falls_back_only_when_missing() {
        let config_dir = tempfile::tempdir().unwrap();
        let working_dir = tempfile::tempdir().unwrap();
        let config_env = config_dir.path().join(".env");
        fs::write(
            working_dir.path().join(".env"),
            format!("{TOKEN_SECRET_VAR}=working"),
        )
        .unwrap();
        fs::write(&config_env, format!("{TOKEN_SECRET_VAR}=config")).unwrap();
        let read = || dotenv_values(config_dir.path(), working_dir.path());
        assert_eq!(
            read().unwrap().0.as_deref().map(String::as_str),
            Some("config")
        );
        fs::write(&config_env, "BROKEN=\"missing quote").unwrap();
        assert!(matches!(read(), Err(ConfigError::DotEnv)));
        fs::remove_file(config_env).unwrap();
        assert_eq!(
            read().unwrap().0.as_deref().map(String::as_str),
            Some("working")
        );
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
