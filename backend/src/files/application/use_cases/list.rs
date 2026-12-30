use crate::files::application::ports::FileStorage;
use crate::files::application::service::FilesService;
use crate::files::domain::{FileRepository, FilesError, StoredFile};
use crate::shared_kernel::pagination::{PageRequest, PageResult};

impl<R: FileRepository, S: FileStorage> FilesService<R, S> {
    pub async fn list(&self, request: PageRequest<i64>) -> Result<PageResult<StoredFile, i64>, FilesError> {
        self.repository.page_uploaded(request).await
    }
}
#[cfg(test)]
mod tests {
    use crate::files::application::testing::{files_harness, request, uploaded};
    use crate::shared_kernel::pagination::{Cursor, PageRequest};

    #[tokio::test]
    async fn lists_neither_soft_deleted_files_nor_pending_uploads() {
        let (service, _, _) = files_harness();
        let kept = uploaded(&service, "keep.txt").await;
        let gone = uploaded(&service, "gone.txt").await;
        service.soft_delete(gone.id, 7).await.unwrap();
        service.request_upload(request("pending.txt", 5)).await.unwrap();

        let listed = service
            .list(PageRequest::new(Cursor::First, 20).unwrap().counted(true))
            .await
            .unwrap();

        assert_eq!(listed.total, Some(1));
        assert_eq!(listed.items[0].id, kept.id);
    }

    #[tokio::test]
    async fn lists_the_newest_files_first_a_page_at_a_time() {
        let (service, _, _) = files_harness();
        for name in ["a.txt", "b.txt", "c.txt"] {
            uploaded(&service, name).await;
        }

        let first = service
            .list(PageRequest::new(Cursor::First, 2).unwrap().counted(true))
            .await
            .unwrap();
        let next = first.next.unwrap();
        let second = service
            .list(PageRequest::new(next, 2).unwrap().counted(true))
            .await
            .unwrap();

        assert_eq!(
            second
                .items
                .iter()
                .map(|file| file.original_name.as_str())
                .collect::<Vec<_>>(),
            ["a.txt"]
        );
        assert_eq!((second.total, second.next), (Some(3), None));
    }
}
