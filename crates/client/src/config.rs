use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::i18n::Key;

#[derive(Debug, Deserialize)]
pub struct ClientConfig {
    pub server_url: String,
    pub ca_path: PathBuf,
    pub locale: Option<String>,
    #[serde(default = "guest_button_default")]
    pub allow_guest_button: bool,
}

fn guest_button_default() -> bool {
    true
}

#[derive(Debug)]
pub enum ConfigError {
    Read(PathBuf),
    Invalid(PathBuf),
}

impl ConfigError {
    pub fn key(&self) -> Key {
        match self {
            Self::Read(_) => Key::ConfigRead,
            Self::Invalid(_) => Key::ConfigInvalid,
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Read(path) | Self::Invalid(path) => path,
        }
    }
}

#[derive(Deserialize)]
struct ConfigFile {
    client: ClientConfig,
}

impl ClientConfig {
    pub fn load(explicit: Option<&Path>, cwd: &Path, exe_dir: &Path) -> Result<Self, ConfigError> {
        if let Some(path) = explicit {
            return Self::read(&cwd.join(path));
        }
        for dir in [cwd, exe_dir] {
            let path = dir.join("config.json");
            match path.try_exists() {
                Ok(true) => return Self::read(&path),
                Ok(false) => {}
                Err(_) => return Err(ConfigError::Read(path)),
            }
        }
        Ok(Self {
            server_url: "https://localhost:8443".into(),
            ca_path: exe_dir.join("certs/ca.pem"),
            locale: None,
            allow_guest_button: guest_button_default(),
        })
    }

    fn read(path: &Path) -> Result<Self, ConfigError> {
        let bytes = fs::read(path).map_err(|_| ConfigError::Read(path.to_owned()))?;
        let mut file: ConfigFile =
            serde_json::from_slice(&bytes).map_err(|_| ConfigError::Invalid(path.to_owned()))?;
        if let Some(dir) = path.parent() {
            file.client.ca_path = dir.join(file.client.ca_path);
        }
        Ok(file.client)
    }
}

#[cfg(test)]
mod tests {
    use crate::config::{ClientConfig, ConfigError};
    use std::fs;

    #[test]
    fn config_uses_explicit_then_working_then_executable_path() {
        let dir = tempfile::tempdir().unwrap();
        let working = dir.path().join("working");
        let executable = dir.path().join("bin");
        let custom = dir.path().join("custom");
        for path in [&working, &executable, &custom] {
            fs::create_dir(path).unwrap();
        }
        let explicit = custom.join("settings.json");
        for (path, host) in [
            (explicit.clone(), "explicit"),
            (working.join("config.json"), "working"),
            (executable.join("config.json"), "executable"),
        ] {
            fs::write(path, format!(r#"{{"server":{{}},"client":{{"server_url":"https://{host}:8443","ca_path":"pki/root.pem"}}}}"#)).unwrap();
        }

        let config = ClientConfig::load(Some(&explicit), &working, &executable).unwrap();
        assert_eq!(config.server_url, "https://explicit:8443");
        assert_eq!(config.ca_path, custom.join("pki/root.pem"));
        assert!(config.allow_guest_button);
        assert_eq!(config.locale, None);
        let config = ClientConfig::load(None, &working, &executable).unwrap();
        assert_eq!(config.server_url, "https://working:8443");
        assert_eq!(config.ca_path, working.join("pki/root.pem"));
        fs::remove_file(working.join("config.json")).unwrap();
        let config = ClientConfig::load(None, &working, &executable).unwrap();
        assert_eq!(config.server_url, "https://executable:8443");
        assert_eq!(config.ca_path, executable.join("pki/root.pem"));
        fs::remove_file(executable.join("config.json")).unwrap();
        let config = ClientConfig::load(None, &working, &executable).unwrap();
        assert_eq!(config.server_url, "https://localhost:8443");
        assert_eq!(config.ca_path, executable.join("certs/ca.pem"));
        assert!(config.allow_guest_button);
    }

    #[test]
    fn explicit_missing_config_does_not_fall_back() {
        let dir = tempfile::tempdir().unwrap();
        let explicit = dir.path().join("absent.json");
        assert!(matches!(
            ClientConfig::load(Some(&explicit), dir.path(), dir.path()),
            Err(ConfigError::Read(path)) if path == explicit
        ));
    }

    #[test]
    fn malformed_config_and_absolute_ca_paths_are_handled() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, "{broken").unwrap();
        assert!(matches!(
            ClientConfig::load(None, dir.path(), dir.path()),
            Err(ConfigError::Invalid(invalid)) if invalid == path
        ));
        let ca = dir.path().join("external/root.pem");
        fs::write(
            &path,
            serde_json::json!({
                "client": {
                    "server_url": "https://localhost:8443", "ca_path": ca,
                    "allow_guest_button": false, "locale": "pt-BR"
                }
            })
            .to_string(),
        )
        .unwrap();
        let config = ClientConfig::load(None, dir.path(), dir.path()).unwrap();
        assert_eq!(config.ca_path, ca);
        assert!(!config.allow_guest_button);
        assert_eq!(config.locale.as_deref(), Some("pt-BR"));
    }
}
