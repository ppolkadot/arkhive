use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::config::EnvUser;
use argon2::password_hash::PasswordVerifier;
use argon2::password_hash::phc::PasswordHash;
use argon2::{Argon2, PasswordHasher};
use serde::{Deserialize, Serialize};
use shared::Role;
use thiserror::Error;

pub const GUEST_USERNAME: &str = "guest";
pub const GUEST_DISPLAY_NAME: &str = "Guest";

const DUMMY_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$28JH5JYmm8jtFAKbiKHiIg$DetoUJBcOzImzh+8ATBQUtr2JqYZGBp6vRoan137E2s";

#[derive(Debug, Error)]
pub enum UsersError {
    #[error("cannot read users file {}: {source}", .path.display())]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid users file {}: {source}", .path.display())]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("user with empty username")]
    EmptyUsername,
    #[error("username guest is reserved")]
    Reserved(String),
    #[error("duplicate username in users file or ARKHIVE_USERS")]
    Duplicate(String),
    #[error("user {0:?} has an invalid password hash")]
    InvalidHash(String),
    #[error("password hashing failed: {0}")]
    Hashing(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRecord {
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub password_hash: String,
    #[serde(default)]
    pub session_epoch: u64,
    #[serde(default)]
    pub disabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub session_epoch: u64,
    pub disabled: bool,
}

struct StoredUser {
    user: User,
    password_hash: String,
}

pub struct UserStore {
    users: HashMap<String, StoredUser>,
}

pub fn hash_password(password: &str) -> Result<String, UsersError> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|error| UsersError::Hashing(error.to_string()))
}

pub fn normalize_username(username: &str) -> String {
    username.trim().to_lowercase()
}

pub fn read_records(path: &Path) -> Result<Vec<UserRecord>, UsersError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(source) if source.kind() == ErrorKind::NotFound => {
            tracing::warn!(path = %path.display(), "users file not found, starting without file users");
            return Ok(Vec::new());
        }
        Err(source) => {
            return Err(UsersError::Read {
                path: path.to_owned(),
                source,
            });
        }
    };
    serde_json::from_str(&text).map_err(|source| UsersError::Parse {
        path: path.to_owned(),
        source,
    })
}

impl UserStore {
    pub fn load(path: &Path, env_users: Vec<EnvUser>) -> Result<UserStore, UsersError> {
        UserStore::build(read_records(path)?, env_users)
    }

    pub fn build(
        records: Vec<UserRecord>,
        env_users: Vec<EnvUser>,
    ) -> Result<UserStore, UsersError> {
        let mut users = HashMap::new();
        for record in records {
            PasswordHash::new(&record.password_hash)
                .map_err(|_| UsersError::InvalidHash(record.username.clone()))?;
            insert(
                &mut users,
                &record.username,
                record.display_name,
                record.role,
                record.password_hash,
                record.session_epoch,
                record.disabled,
            )?;
        }
        for env_user in env_users {
            let password_hash = hash_password(&env_user.password)?;
            insert(
                &mut users,
                &env_user.username,
                env_user.display_name,
                env_user.role,
                password_hash,
                0,
                false,
            )?;
        }
        Ok(UserStore { users })
    }

    pub fn len(&self) -> usize {
        self.users.len()
    }

    pub fn is_empty(&self) -> bool {
        self.users.is_empty()
    }

    pub fn get(&self, username: &str) -> Option<&User> {
        self.users
            .get(&normalize_username(username))
            .map(|stored| &stored.user)
    }

    pub fn authenticate(&self, username: &str, password: &str) -> Option<User> {
        let stored = self.users.get(&normalize_username(username));
        let hash = stored.map_or(DUMMY_HASH, |stored| stored.password_hash.as_str());
        let verified = Argon2::default()
            .verify_password(password.as_bytes(), hash)
            .is_ok();
        match stored {
            Some(stored) if verified && !stored.user.disabled => Some(stored.user.clone()),
            _ => None,
        }
    }
}

fn insert(
    users: &mut HashMap<String, StoredUser>,
    username: &str,
    display_name: String,
    role: Role,
    password_hash: String,
    session_epoch: u64,
    disabled: bool,
) -> Result<(), UsersError> {
    let username = normalize_username(username);
    if username.is_empty() {
        return Err(UsersError::EmptyUsername);
    }
    if username == GUEST_USERNAME {
        return Err(UsersError::Reserved(username));
    }
    if users.contains_key(&username) {
        return Err(UsersError::Duplicate(username));
    }
    let user = User {
        username: username.clone(),
        display_name,
        role,
        session_epoch,
        disabled,
    };
    users.insert(
        username,
        StoredUser {
            user,
            password_hash,
        },
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use zeroize::Zeroizing;

    use super::*;

    fn record(username: &str, password: &str, role: Role) -> UserRecord {
        UserRecord {
            username: username.to_owned(),
            display_name: format!("{username} display"),
            role,
            password_hash: hash_password(password).unwrap(),
            session_epoch: 0,
            disabled: false,
        }
    }

    fn env_user(username: &str, password: &str, role: Role) -> EnvUser {
        EnvUser {
            username: username.to_owned(),
            password: Zeroizing::new(password.to_owned()),
            role,
            display_name: "Env User".to_owned(),
        }
    }

    #[test]
    fn hashes_are_argon2id_with_random_salt() {
        let first = hash_password("same").unwrap();
        let second = hash_password("same").unwrap();
        assert!(first.starts_with("$argon2id$"));
        assert_ne!(first, second);
    }

    #[test]
    fn merges_file_and_env_users() {
        let store = UserStore::build(
            vec![record("ada", "pw-ada", Role::Staff)],
            vec![env_user("bob", "pw-bob", Role::Guest)],
        )
        .unwrap();
        assert_eq!(store.len(), 2);
        assert_eq!(store.get("ada").unwrap().role, Role::Staff);
        assert_eq!(store.get("bob").unwrap().role, Role::Guest);
        assert_eq!(store.get("bob").unwrap().display_name, "Env User");
    }

    #[test]
    fn usernames_are_stored_lowercase_and_matched_case_insensitively() {
        let store = UserStore::build(vec![record("Ada", "pw", Role::Staff)], vec![]).unwrap();
        assert_eq!(store.get("ADA").unwrap().username, "ada");
        assert!(store.authenticate("aDa", "pw").is_some());
    }

    #[test]
    fn duplicate_across_sources_is_refused() {
        let error = UserStore::build(
            vec![record("ada", "pw", Role::Staff)],
            vec![env_user("ADA", "other", Role::Staff)],
        )
        .err()
        .unwrap();
        assert!(matches!(error, UsersError::Duplicate(name) if name == "ada"));
    }

    #[test]
    fn duplicate_inside_file_is_refused() {
        let error = UserStore::build(
            vec![
                record("ada", "pw", Role::Staff),
                record("Ada", "pw", Role::Staff),
            ],
            vec![],
        )
        .err()
        .unwrap();
        assert!(matches!(error, UsersError::Duplicate(_)));
    }

    #[test]
    fn guest_username_is_reserved() {
        for name in ["guest", "Guest", " GUEST "] {
            let from_file = UserStore::build(vec![record(name, "pw", Role::Guest)], vec![]);
            assert!(matches!(from_file, Err(UsersError::Reserved(_))), "{name}");
            let from_env = UserStore::build(vec![], vec![env_user(name, "pw", Role::Guest)]);
            assert!(matches!(from_env, Err(UsersError::Reserved(_))), "{name}");
        }
    }

    #[test]
    fn empty_username_is_refused() {
        let result = UserStore::build(vec![record("  ", "pw", Role::Staff)], vec![]);
        assert!(matches!(result, Err(UsersError::EmptyUsername)));
    }

    #[test]
    fn invalid_hash_is_refused() {
        let mut bad = record("ada", "pw", Role::Staff);
        bad.password_hash = "plaintext".to_owned();
        let result = UserStore::build(vec![bad], vec![]);
        assert!(matches!(result, Err(UsersError::InvalidHash(_))));
    }

    #[test]
    fn authenticate_checks_password() {
        let store = UserStore::build(vec![record("ada", "right", Role::Staff)], vec![]).unwrap();
        assert!(store.authenticate("ada", "right").is_some());
        assert!(store.authenticate("ada", "wrong").is_none());
        assert!(store.authenticate("ada", "").is_none());
        assert!(store.authenticate("nobody", "right").is_none());
    }

    #[test]
    fn guest_cannot_authenticate_with_password() {
        let store = UserStore::build(vec![], vec![]).unwrap();
        assert!(store.authenticate("guest", "").is_none());
        assert!(store.authenticate("guest", "guest").is_none());
    }

    #[test]
    fn missing_users_file_yields_no_records() {
        let records = read_records(Path::new("no-such-users.json")).unwrap();
        assert!(records.is_empty());
    }

    #[test]
    fn committed_users_file_has_two_working_accounts() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/users.json");
        let store = UserStore::load(&path, vec![]).unwrap();
        assert_eq!(store.len(), 2);
        for (username, password, role, display_name) in [
            ("staff", "Arkhive@Staff2026", Role::Staff, "Staff User"),
            ("visitor", "Arkhive@Visitor2026", Role::Guest, "Visitor"),
        ] {
            let user = store.authenticate(username, password).unwrap();
            assert_eq!(user.role, role);
            assert_eq!(user.display_name, display_name);
            assert!(store.authenticate(username, "wrong").is_none());
        }
    }
}
