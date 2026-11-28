use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use tokio::sync::Mutex;

use crate::error::AppError;
use crate::index::{Index, IndexError};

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

    pub async fn reload(self: &Arc<Self>) -> Result<(), AppError> {
        self.write(|store| {
            let index = Index::load_dir(&store.dir).map_err(index_error)?;
            store.publish(index);
            Ok(())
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
