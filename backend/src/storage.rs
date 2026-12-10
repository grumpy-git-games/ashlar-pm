use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
};

use uuid::Uuid;

use crate::error::{AppError, AppResult};

pub type StorageFuture<'a, T> = Pin<Box<dyn Future<Output = AppResult<T>> + Send + 'a>>;

/// Thin storage boundary for self-hosted attachments.
/// Milestone 5 uses `LocalFsStorage` backed by `UPLOAD_DIR`; object-storage adapters
/// (e.g., S3/MinIO) can plug in later without modifying route handlers.
pub trait AttachmentStorage: Send + Sync {
    fn put<'a>(&'a self, storage_key: &'a str, bytes: &'a [u8]) -> StorageFuture<'a, ()>;
    fn get<'a>(&'a self, storage_key: &'a str) -> StorageFuture<'a, Vec<u8>>;
    fn delete<'a>(&'a self, storage_key: &'a str) -> StorageFuture<'a, ()>;
    fn delete_org_prefix<'a>(&'a self, organization_id: Uuid) -> StorageFuture<'a, ()>;
}

#[derive(Debug, Clone)]
pub struct LocalFsStorage {
    root_dir: PathBuf,
}

impl LocalFsStorage {
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    /// Resolves a storage key strictly constrained to `<org_uuid>/<attachment_uuid>`.
    /// Never accepts user-supplied filenames or path traversal segments.
    fn resolve_safe_path(&self, storage_key: &str) -> AppResult<PathBuf> {
        let mut parts = storage_key.split('/');
        let org_part = parts
            .next()
            .ok_or_else(|| AppError::Internal("invalid attachment storage key".to_string()))?;
        let file_part = parts
            .next()
            .ok_or_else(|| AppError::Internal("invalid attachment storage key".to_string()))?;
        if parts.next().is_some() {
            return Err(AppError::Internal(
                "invalid attachment storage key".to_string(),
            ));
        }

        let org_uuid = Uuid::parse_str(org_part)
            .map_err(|_| AppError::Internal("invalid attachment storage key".to_string()))?;
        let att_uuid = Uuid::parse_str(file_part)
            .map_err(|_| AppError::Internal("invalid attachment storage key".to_string()))?;

        Ok(self
            .root_dir
            .join(org_uuid.to_string())
            .join(att_uuid.to_string()))
    }
}

impl AttachmentStorage for LocalFsStorage {
    fn put<'a>(&'a self, storage_key: &'a str, bytes: &'a [u8]) -> StorageFuture<'a, ()> {
        Box::pin(async move {
            let full_path = self.resolve_safe_path(storage_key)?;
            if let Some(parent) = full_path.parent() {
                tokio::fs::create_dir_all(parent).await.map_err(|e| {
                    AppError::Internal(format!("failed to create attachment directory: {e}"))
                })?;
            }
            tokio::fs::write(&full_path, bytes)
                .await
                .map_err(|e| AppError::Internal(format!("failed to write attachment blob: {e}")))?;
            Ok(())
        })
    }

    fn get<'a>(&'a self, storage_key: &'a str) -> StorageFuture<'a, Vec<u8>> {
        Box::pin(async move {
            let full_path = self.resolve_safe_path(storage_key)?;
            match tokio::fs::read(&full_path).await {
                Ok(bytes) => Ok(bytes),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Err(AppError::NotFound(
                    "attachment content not found".to_string(),
                )),
                Err(err) => Err(AppError::Internal(format!(
                    "failed to read attachment blob: {err}"
                ))),
            }
        })
    }

    fn delete<'a>(&'a self, storage_key: &'a str) -> StorageFuture<'a, ()> {
        Box::pin(async move {
            let full_path = self.resolve_safe_path(storage_key)?;
            match tokio::fs::remove_file(&full_path).await {
                Ok(()) => Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(err) => Err(AppError::Internal(format!(
                    "failed to remove attachment blob: {err}"
                ))),
            }
        })
    }

    fn delete_org_prefix<'a>(&'a self, organization_id: Uuid) -> StorageFuture<'a, ()> {
        Box::pin(async move {
            let org_dir = self.root_dir.join(organization_id.to_string());
            match tokio::fs::remove_dir_all(&org_dir).await {
                Ok(()) => Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(err) => Err(AppError::Internal(format!(
                    "failed to remove org attachments directory: {err}"
                ))),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal_storage_keys() {
        let storage = LocalFsStorage::new("./uploads");
        assert!(storage.resolve_safe_path("../etc/passwd").is_err());
        assert!(storage.resolve_safe_path("/etc/passwd").is_err());
        assert!(storage
            .resolve_safe_path(&format!("{}/../secret", Uuid::new_v4()))
            .is_err());

        let ok_key = format!("{}/{}", Uuid::new_v4(), Uuid::new_v4());
        assert!(storage.resolve_safe_path(&ok_key).is_ok());
    }
}
