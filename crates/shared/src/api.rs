pub const API_PREFIX: &str = "/api/v1";

pub const HEALTH: &str = "/health";
pub const LOGIN: &str = "/auth/login";
pub const GUEST: &str = "/auth/guest";
pub const ME: &str = "/auth/me";
pub const PROFILE: &str = "/me";
pub const PASSWORD: &str = "/me/password";
pub const USERS: &str = "/users";
pub const DOCUMENTS: &str = "/documents";
pub const DEPARTMENTS: &str = "/departments";
pub const RELOAD: &str = "/admin/reload";
pub const SEARCH: &str = "/search";
pub const FILES: &str = "files";
pub const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_ATTACHMENT_REQUEST_BYTES: usize = 11 * 1024 * 1024;
pub const MAX_ATTACHMENTS: usize = 10;
pub const ATTACHMENT_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "pdf", "txt", "csv"];

pub const MAX_DOCUMENT_REQUEST_BYTES: usize = 1024 * 1024;
pub const MAX_DOCUMENT_TITLE: usize = 160;
pub const MAX_DEPARTMENT_NAME: usize = 80;
pub const MAX_TAGS: usize = 20;
pub const MAX_TAG_LEN: usize = 40;

pub const MAX_QUERY_LEN: usize = 200;
pub const MAX_SEARCH_LIMIT: usize = 50;
pub const DEFAULT_SEARCH_LIMIT: usize = 20;
