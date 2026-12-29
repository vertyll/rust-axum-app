use jiff::Timestamp;
use serde::Serialize;
use utoipa::ToSchema;

use crate::files::domain::{StorageKind, StoredFile};

/// A file's description. Where its bytes are is never part of it: a client
/// exchanges the id for a link at the moment it needs one.
#[derive(Debug, Serialize, ToSchema)]
pub struct FileResponse {
    pub id: String,
    pub original_name: String,
    pub mime_type: String,
    pub encoding: String,
    pub size: i64,
    /// Extensible enum.
    #[schema(value_type = String, examples("LOCAL", "S3"))]
    pub storage_type: StorageKind,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl From<StoredFile> for FileResponse {
    fn from(file: StoredFile) -> Self {
        Self {
            id: file.id.to_string(),
            original_name: file.original_name,
            mime_type: file.mime_type,
            encoding: file.encoding,
            size: file.size,
            storage_type: file.storage,
            created_at: file.created_at,
            updated_at: file.updated_at,
        }
    }
}
