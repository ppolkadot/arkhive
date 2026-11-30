use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{post, put};
use axum::{Json, Router};
use chrono::Utc;
use shared::api::{DOCUMENTS, MAX_DEPARTMENT_NAME, MAX_DOCUMENT_TITLE, MAX_TAG_LEN, MAX_TAGS};
use shared::{Document, DocumentDraft, DocumentMeta, DocumentUpdate, Role, parse_iso_date};
use std::sync::{Arc, RwLock};

use tokio::sync::Mutex;

use crate::auth::{AuthUser, StaffUser};
use crate::error::AppError;
use crate::index::{Index, IndexError, normalize, parse_document};
use crate::routes::{ApiJson, ApiPath};
use crate::users::UserStore;
use crate::{AppState, atomic};

pub struct DocumentStore {
    dir: PathBuf,
    index: RwLock<Arc<Index>>,
    writes: Arc<Mutex<()>>,
}

impl DocumentStore {
    pub fn new(dir: PathBuf, index: Index) -> Self {
        Self {
            dir,
            index: RwLock::new(Arc::new(index)),
            writes: Arc::new(Mutex::new(())),
        }
    }

    pub fn snapshot(&self) -> Arc<Index> {
        self.index
            .read()
            .expect("document index lock poisoned")
            .clone()
    }

    fn publish(&self, index: Index) {
        *self.index.write().expect("document index lock poisoned") = Arc::new(index);
    }

    pub async fn reload(
        self: &Arc<Self>,
        users: Arc<UserStore>,
        actor: AuthUser,
    ) -> Result<(), AppError> {
        self.write(move |store| {
            require_current_staff(&users, &actor)?;
            let index = Index::load_dir(&store.dir).map_err(index_error)?;
            store.publish(index);
            Ok(())
        })
        .await
    }

    async fn save(
        self: &Arc<Self>,
        users: Arc<UserStore>,
        actor: AuthUser,
        target: Option<(String, String)>,
        draft: DocumentDraft,
    ) -> Result<Document, AppError> {
        let draft = validate(draft)?;
        self.write(move |store| {
            require_current_staff(&users, &actor)?;
            let mut index = Index::load_dir(&store.dir)
                .map_err(|error| AppError::internal(format!("cannot index documents: {error}")))?;
            let (id, path, replace, previous_review_due) = match target {
                Some((id, expected)) => {
                    let (document, path) = index.source(&id).ok_or(AppError::NotFound)?;
                    if document.revision != expected {
                        return Err(AppError::Conflict(
                            "Document revision has changed".to_owned(),
                        ));
                    }
                    (id, path.to_owned(), true, document.meta.review_due)
                }
                None => {
                    let id = slug(&draft.title);
                    if index.get(Role::Staff, &id).is_some() {
                        return Err(AppError::Conflict("Document ID already exists".to_owned()));
                    }
                    let path = store.dir.join(format!("{id}.md"));
                    (id, path, false, None)
                }
            };
            let meta = DocumentMeta {
                id,
                title: draft.title,
                department: draft.department,
                tags: draft.tags,
                access: draft.access,
                updated: Utc::now().date_naive(),
                review_due: draft.review_due.unwrap_or(previous_review_due),
            };
            let text = format!(
                "---\n{}\n---\n{}",
                serde_json::to_string(&meta)
                    .map_err(|error| AppError::internal(error.to_string()))?,
                draft.body
            );
            let document =
                parse_document(&text).map_err(|error| AppError::bad_request(error.to_string()))?;
            index.put(document.clone(), path.clone());
            let temp =
                atomic::stage(&path, text.as_bytes()).map_err(|error| file_error(&path, error))?;
            require_current_staff(&users, &actor)?;
            atomic::commit(temp, &path, replace).map_err(|error| file_error(&path, error))?;
            store.publish(index);
            if !replace {
                tracing::info!(target: "audit", actor = %actor.username, doc = %document.meta.id, action = "create");
            }
            Ok(document)
        })
        .await
    }

    async fn write<T: Send + 'static>(
        self: &Arc<Self>,
        action: impl FnOnce(&Self) -> Result<T, AppError> + Send + 'static,
    ) -> Result<T, AppError> {
        let guard = self.writes.clone().lock_owned().await;
        let store = self.clone();
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            action(&store)
        })
        .await
        .map_err(|error| AppError::internal(format!("document task failed: {error}")))?
    }
}

fn index_error(error: IndexError) -> AppError {
    let file = |path: &std::path::Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    match error {
        IndexError::Invalid { path, .. } | IndexError::Read { path, .. } => {
            AppError::Conflict(format!("Cannot index {}", file(&path)))
        }
        IndexError::DuplicateId { first, second, .. } => AppError::Conflict(format!(
            "Duplicate document ID in {} and {}",
            file(first.as_ref()),
            file(second.as_ref())
        )),
        error => AppError::internal(error.to_string()),
    }
}

pub(crate) fn write_routes() -> Router<AppState> {
    Router::new()
        .route(DOCUMENTS, post(create))
        .route(&format!("{DOCUMENTS}/{{id}}"), put(update))
}

async fn create(
    StaffUser(actor): StaffUser,
    State(state): State<AppState>,
    ApiJson(draft): ApiJson<DocumentDraft>,
) -> Result<(StatusCode, Json<Document>), AppError> {
    let document = state
        .documents
        .save(state.users, actor, None, draft)
        .await?;
    Ok((StatusCode::CREATED, Json(document)))
}

async fn update(
    StaffUser(actor): StaffUser,
    State(state): State<AppState>,
    ApiPath(id): ApiPath<String>,
    ApiJson(update): ApiJson<DocumentUpdate>,
) -> Result<Json<Document>, AppError> {
    state
        .documents
        .save(
            state.users,
            actor,
            Some((id, update.revision)),
            update.draft,
        )
        .await
        .map(Json)
}

fn require_current_staff(users: &UserStore, actor: &AuthUser) -> Result<(), AppError> {
    if users.current(actor)?.role == Role::Staff {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

fn validate(mut draft: DocumentDraft) -> Result<DocumentDraft, AppError> {
    let text = |value: &mut String, limit, field| {
        *value = value.trim().to_owned();
        if value.is_empty() || value.chars().count() > limit || value.chars().any(char::is_control)
        {
            return Err(AppError::bad_request(format!("Invalid {field}")));
        }
        Ok(())
    };
    text(&mut draft.title, MAX_DOCUMENT_TITLE, "title")?;
    text(&mut draft.department, MAX_DEPARTMENT_NAME, "department")?;
    if draft.tags.len() > MAX_TAGS {
        return Err(AppError::bad_request("Too many tags"));
    }
    if draft
        .review_due
        .flatten()
        .is_some_and(|date| parse_iso_date(&date.to_string()).is_none())
    {
        return Err(AppError::bad_request("review_due must use YYYY-MM-DD"));
    }
    for tag in &mut draft.tags {
        text(tag, MAX_TAG_LEN, "tag")?;
    }
    Ok(draft)
}

fn slug(title: &str) -> String {
    let normalized = normalize(title);
    let parts = normalized
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty());
    let slug = parts.collect::<Vec<_>>().join("-");
    let slug = slug[..slug.len().min(80)].trim_end_matches('-');
    match slug {
        "" => "document".to_owned(),
        "con" | "prn" | "aux" | "nul" => format!("doc-{slug}"),
        _ if slug.len() == 4
            && (slug.starts_with("com") || slug.starts_with("lpt"))
            && slug.as_bytes()[3].is_ascii_digit() =>
        {
            format!("doc-{slug}")
        }
        _ => slug.to_owned(),
    }
}

fn file_error(path: &Path, error: std::io::Error) -> AppError {
    if error.kind() == ErrorKind::AlreadyExists {
        AppError::Conflict("Document file already exists".to_owned())
    } else {
        AppError::internal(format!("cannot write {}: {error}", path.display()))
    }
}
