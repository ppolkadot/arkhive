use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use tokio::sync::{Mutex, Semaphore};

use crate::atomic;
use crate::auth::AuthUser;
use crate::config::EnvUser;
use crate::error::AppError;
use argon2::password_hash::PasswordVerifier;
use argon2::password_hash::phc::PasswordHash;
use argon2::{Argon2, PasswordHasher};
use serde::{Deserialize, Serialize};
use shared::{Role, UserSummary};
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
    #[error("admin account {0:?} must have the staff role")]
    InvalidAdmin(String),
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
    #[serde(default)]
    pub admin: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub session_epoch: u64,
    pub disabled: bool,
    pub admin: bool,
    pub managed_by_env: bool,
}

#[derive(Clone)]
pub(crate) struct StoredUser {
    pub(crate) user: User,
    pub(crate) password_hash: String,
}

type Users = HashMap<String, StoredUser>;

pub struct UserStore {
    users: RwLock<Arc<Users>>,
    path: PathBuf,
    writes: Arc<Mutex<()>>,
    hashing: Arc<Semaphore>,
    default_password: AtomicBool,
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
        let mut store = Self::build(read_records(path)?, env_users)?;
        store.path = path.to_owned();
        let in_use = default_passwords_in_use(&store.snapshot());
        for username in &in_use {
            tracing::warn!(user = username, "bundled password is still configured");
        }
        store.default_password = AtomicBool::new(!in_use.is_empty());
        Ok(store)
    }

    pub fn build(records: Vec<UserRecord>, env_users: Vec<EnvUser>) -> Result<Self, UsersError> {
        let mut users = HashMap::new();
        for record in records {
            PasswordHash::new(&record.password_hash)
                .map_err(|_| UsersError::InvalidHash(record.username.clone()))?;
            insert(&mut users, record, false)?;
        }
        for env_user in env_users {
            let password_hash = hash_password(&env_user.password)?;
            let record = UserRecord {
                username: env_user.username,
                display_name: env_user.display_name,
                role: env_user.role,
                admin: env_user.admin,
                password_hash,
                session_epoch: 0,
                disabled: false,
            };
            insert(&mut users, record, true)?;
        }
        Ok(Self {
            users: RwLock::new(Arc::new(users)),
            path: PathBuf::new(),
            writes: Arc::new(Mutex::new(())),
            hashing: Arc::new(Semaphore::new(4)),
            default_password: AtomicBool::new(false),
        })
    }

    fn snapshot(&self) -> Arc<Users> {
        self.users.read().expect("user store lock poisoned").clone()
    }

    pub fn len(&self) -> usize {
        self.snapshot().len()
    }

    pub fn is_empty(&self) -> bool {
        self.snapshot().is_empty()
    }

    pub fn get(&self, username: &str) -> Option<User> {
        self.snapshot()
            .get(&normalize_username(username))
            .map(|stored| stored.user.clone())
    }

    pub(crate) fn current(&self, actor: &AuthUser) -> Result<User, AppError> {
        self.get(&actor.username)
            .filter(|user| !user.disabled && user.session_epoch == actor.session_epoch)
            .ok_or(AppError::Unauthorized)
    }

    pub(crate) fn summaries(&self) -> Vec<UserSummary> {
        let mut users: Vec<_> = self
            .snapshot()
            .values()
            .map(|entry| entry.user.summary())
            .collect();
        users.sort_by(|a, b| a.username.cmp(&b.username));
        users
    }

    pub fn authenticate(&self, username: &str, password: &str) -> Option<User> {
        let users = self.snapshot();
        let stored = users.get(&normalize_username(username));
        let hash = stored.map_or(DUMMY_HASH, |stored| stored.password_hash.as_str());
        let verified = Argon2::default()
            .verify_password(password.as_bytes(), hash)
            .is_ok();
        stored
            .filter(|entry| verified && !entry.user.disabled)
            .map(|entry| entry.user.clone())
    }

    pub(crate) async fn hash_work<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, AppError> {
        let permit = self
            .hashing
            .clone()
            .acquire_owned()
            .await
            .map_err(|error| AppError::internal(error.to_string()))?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work()
        })
        .await
        .map_err(|error| AppError::internal(format!("password task failed: {error}")))
    }

    pub(crate) async fn change(
        self: &Arc<Self>,
        actor: AuthUser,
        admin_only: bool,
        target: String,
        kind: &'static str,
        apply: impl FnOnce(&mut Users, &str) -> Result<(), AppError> + Send + 'static,
    ) -> Result<User, AppError> {
        let guard = self.writes.clone().lock_owned().await;
        let store = self.clone();
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            let current = store.current(&actor)?;
            if admin_only && !current.admin {
                return Err(AppError::Forbidden);
            }
            let mut users = (*store.snapshot()).clone();
            let had_admin = users.values().any(active_admin);
            apply(&mut users, &target)?;
            if had_admin && !users.values().any(active_admin) {
                return Err(AppError::Conflict(
                    "At least one active admin is required".to_owned(),
                ));
            }
            let updated = users.get(&target).ok_or(AppError::NotFound)?.user.clone();
            store.persist(&users)?;
            if BUNDLED_LOGINS
                .iter()
                .any(|(username, _)| *username == target)
            {
                let in_use = !default_passwords_in_use(&users).is_empty();
                store.default_password.store(in_use, Ordering::Relaxed);
            }
            *store.users.write().expect("user store lock poisoned") = Arc::new(users);
            tracing::info!(
                target: "audit",
                actor = %actor.username,
                target = %target,
                action = kind
            );
            Ok(updated)
        })
        .await
        .map_err(|error| AppError::internal(format!("account task failed: {error}")))?
    }

    fn persist(&self, users: &Users) -> Result<(), AppError> {
        let mut records: Vec<_> = users
            .values()
            .filter(|entry| !entry.user.managed_by_env)
            .map(StoredUser::record)
            .collect();
        records.sort_by(|a, b| a.username.cmp(&b.username));
        let bytes = serde_json::to_vec_pretty(&records)
            .map_err(|error| AppError::internal(error.to_string()))?;
        let temp = atomic::stage(&self.path, &bytes)
            .map_err(|error| AppError::internal(error.to_string()))?;
        atomic::commit(temp, &self.path, true)
            .map_err(|error| AppError::internal(error.to_string()))
    }

    pub fn default_password(&self) -> bool {
        self.default_password.load(Ordering::Relaxed)
    }
}

const BUNDLED_LOGINS: [(&str, &str); 2] = [
    ("staff", "Arkhive@Staff2026"),
    ("visitor", "Arkhive@Visitor2026"),
];

fn default_passwords_in_use(users: &Users) -> Vec<&'static str> {
    BUNDLED_LOGINS
        .into_iter()
        .filter(|(username, password)| {
            users.get(*username).is_some_and(|entry| {
                !entry.user.disabled
                    && Argon2::default()
                        .verify_password(password.as_bytes(), entry.password_hash.as_str())
                        .is_ok()
            })
        })
        .map(|(username, _)| username)
        .collect()
}

impl User {
    pub(crate) fn summary(&self) -> UserSummary {
        UserSummary {
            username: self.username.clone(),
            display_name: self.display_name.clone(),
            role: self.role,
            admin: self.admin,
            disabled: self.disabled,
            managed_by_env: self.managed_by_env,
        }
    }

    pub(crate) fn bump_epoch(&mut self) -> Result<(), AppError> {
        self.session_epoch = self
            .session_epoch
            .checked_add(1)
            .ok_or_else(|| AppError::internal("session epoch exhausted"))?;
        Ok(())
    }
}

impl StoredUser {
    fn record(&self) -> UserRecord {
        UserRecord {
            username: self.user.username.clone(),
            display_name: self.user.display_name.clone(),
            role: self.user.role,
            admin: self.user.admin,
            disabled: self.user.disabled,
            session_epoch: self.user.session_epoch,
            password_hash: self.password_hash.clone(),
        }
    }
}

fn active_admin(entry: &StoredUser) -> bool {
    entry.user.admin && !entry.user.disabled
}

fn insert(users: &mut Users, record: UserRecord, managed_by_env: bool) -> Result<(), UsersError> {
    let username = normalize_username(&record.username);
    if username.is_empty() {
        return Err(UsersError::EmptyUsername);
    }
    if username == GUEST_USERNAME {
        return Err(UsersError::Reserved(username));
    }
    if users.contains_key(&username) {
        return Err(UsersError::Duplicate(username));
    }
    if record.admin && record.role != Role::Staff {
        return Err(UsersError::InvalidAdmin(username));
    }
    let user = User {
        username: username.clone(),
        display_name: record.display_name,
        role: record.role,
        session_epoch: record.session_epoch,
        disabled: record.disabled,
        admin: record.admin,
        managed_by_env,
    };
    users.insert(
        username,
        StoredUser {
            user,
            password_hash: record.password_hash,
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
            admin: false,
        }
    }

    fn env_user(username: &str, password: &str, role: Role) -> EnvUser {
        EnvUser {
            username: username.to_owned(),
            password: Zeroizing::new(password.to_owned()),
            admin: false,
            role,
            display_name: "Env User".to_owned(),
        }
    }

    #[test]
    fn counts_only_enabled_bundled_logins_using_original_passwords() {
        let mut staff = record(BUNDLED_LOGINS[0].0, BUNDLED_LOGINS[0].1, Role::Staff);
        let visitor = record(BUNDLED_LOGINS[1].0, "rotated-password", Role::Guest);
        let enabled = UserStore::build(vec![staff.clone(), visitor.clone()], vec![]).unwrap();
        assert_eq!(default_passwords_in_use(&enabled.snapshot()), ["staff"]);

        staff.disabled = true;
        let disabled = UserStore::build(vec![staff, visitor], vec![]).unwrap();
        assert!(default_passwords_in_use(&disabled.snapshot()).is_empty());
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
