use std::cmp::Reverse;

use jiff::Timestamp;

use super::records::FileRecord;
use crate::files::domain::{FileId, FileRepository, FileStatus, FilesError, NewStoredFile, StoredFile};
use crate::shared_kernel::pagination::{Cursor, PageRequest, PageResult};

#[derive(Clone)]
pub struct ToastyFileRepository {
    db: toasty::Db,
}

impl ToastyFileRepository {
    #[must_use]
    pub fn new(db: toasty::Db) -> Self {
        Self { db }
    }

    /// The uploaded files nearest to a place, from the newest; a later file
    /// has a higher identifier.
    async fn uploaded_from(&self, from: Cursor<i64>, limit: usize) -> Result<Vec<StoredFile>, FilesError> {
        let mut db = self.db.clone();
        let id = || FileRecord::fields().id();
        let order = if from.is_backward() { id().asc() } else { id().desc() };
        let found = match from {
            Cursor::First | Cursor::Last => FileRecord::filter(uploaded()),
            Cursor::After(key) => FileRecord::filter(uploaded().and(id().lt(key))),
            Cursor::Before(key) => FileRecord::filter(uploaded().and(id().gt(key))),
        };

        let mut records = found
            .order_by(order)
            .limit(limit)
            .exec(&mut db)
            .await
            .map_err(persistence)?;
        records.sort_by_key(|record| Reverse(record.id));
        records.iter().map(FileRecord::to_domain).collect()
    }
}

/// Uploaded and not deleted.
fn uploaded() -> toasty::stmt::Expr<bool> {
    FileRecord::fields()
        .deleted_at()
        .is_none()
        .and(FileRecord::fields().status().eq(FileStatus::Uploaded.as_str()))
}

impl FileRepository for ToastyFileRepository {
    async fn create(&self, file: NewStoredFile) -> Result<StoredFile, FilesError> {
        let mut db = self.db.clone();

        let record = toasty::create!(FileRecord {
            object_key: file.object_key,
            original_name: file.original_name,
            mime_type: file.mime_type,
            encoding: "binary",
            size: file.size,
            storage_type: file.storage.as_str(),
            status: FileStatus::Pending.as_str(),
        })
        .exec(&mut db)
        .await
        .map_err(persistence)?;

        record.to_domain()
    }

    async fn find_active_by_id(&self, id: FileId) -> Result<Option<StoredFile>, FilesError> {
        let mut db = self.db.clone();

        let record = FileRecord::filter_by_id(id.0)
            .filter(FileRecord::fields().deleted_at().is_none())
            .first()
            .exec(&mut db)
            .await
            .map_err(persistence)?;

        record.map(|record| record.to_domain()).transpose()
    }

    async fn page_uploaded(&self, request: PageRequest<i64>) -> Result<PageResult<StoredFile, i64>, FilesError> {
        let total = async {
            FileRecord::filter(uploaded())
                .count()
                .exec(&mut self.db.clone())
                .await
                .map_err(persistence)
        };
        request
            .read(
                total,
                |file: &StoredFile| file.id.0,
                |from, limit| self.uploaded_from(from, limit),
            )
            .await
    }

    async fn pending_before(&self, before: Timestamp) -> Result<Vec<StoredFile>, FilesError> {
        let mut db = self.db.clone();

        let records = FileRecord::filter(
            FileRecord::fields()
                .status()
                .eq(FileStatus::Pending.as_str())
                .and(FileRecord::fields().created_at().lt(before)),
        )
        .exec(&mut db)
        .await
        .map_err(persistence)?;

        records.iter().map(FileRecord::to_domain).collect()
    }

    async fn update(&self, file: &StoredFile) -> Result<(), FilesError> {
        let mut db = self.db.clone();

        toasty::update!(FileRecord::filter_by_id(file.id.0) {
            original_name: file.original_name.clone(),
            mime_type: file.mime_type.clone(),
            encoding: file.encoding.clone(),
            status: file.status.as_str(),
            deleted_at: file.deleted_at,
            deleted_by_user_id: file.deleted_by_user_id,
        })
        .exec(&mut db)
        .await
        .map_err(persistence)?;

        Ok(())
    }

    async fn delete(&self, id: FileId) -> Result<(), FilesError> {
        let mut db = self.db.clone();

        FileRecord::filter_by_id(id.0)
            .delete()
            .exec(&mut db)
            .await
            .map_err(persistence)?;

        Ok(())
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "passed to `map_err`, which hands over the error it maps"
)]
fn persistence(err: toasty::Error) -> FilesError {
    FilesError::PersistenceFailure(err.to_string())
}
