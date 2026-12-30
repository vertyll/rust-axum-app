//! Error presentation of the files HTTP adapter: the single place mapping
//! `FilesError` and validation failures to statuses and problem documents.

use axum::response::{IntoResponse, Response};

use crate::files::domain::FilesError;
use crate::shared_http::problem::{Problem, problem_kinds};

problem_kinds! {
    /// The refusals of the files module.
    pub enum FilesProblem {
        NotFound => (NOT_FOUND, "files.errors.not_found"),
        NotPending => (CONFLICT, "files.errors.not_pending"),
        NotUploaded => (CONFLICT, "files.errors.not_uploaded"),
        InvalidLink => (FORBIDDEN, "files.errors.invalid_link"),
    }
}

#[derive(Debug)]
pub enum ApiError {
    Files(FilesError),
    Validation(validator::ValidationErrors),
}

impl From<FilesError> for ApiError {
    fn from(err: FilesError) -> Self {
        Self::Files(err)
    }
}

impl From<validator::ValidationErrors> for ApiError {
    fn from(errors: validator::ValidationErrors) -> Self {
        Self::Validation(errors)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            ApiError::Validation(errors) => Problem::validation(&errors),
            ApiError::Files(err) => files_problem(err),
        }
        .into_response()
    }
}

const MEBIBYTE: u64 = 1024 * 1024;

fn files_problem(err: FilesError) -> Problem {
    use FilesError as E;

    match err {
        E::NotFound => Problem::new(FilesProblem::NotFound),
        E::NoFileUploaded => Problem::field("file", "files.errors.no_file"),
        E::TooLarge { max } => {
            Problem::field("size", "files.errors.too_large").with_field_arg("size", "max", max / MEBIBYTE)
        }
        E::NotPending => Problem::new(FilesProblem::NotPending),
        E::NotUploaded => Problem::new(FilesProblem::NotUploaded),
        E::InvalidLink => Problem::new(FilesProblem::InvalidLink),
        E::InvalidStorageType => Problem::field("storage_type", "files.validators.file.storage_type.invalid"),
        E::PersistenceFailure(detail) => {
            tracing::error!("persistence failure: {detail}");
            Problem::internal()
        }
        E::CorruptData(detail) => {
            tracing::error!("corrupt data: {detail}");
            Problem::internal()
        }
        E::StorageFailure(detail) => {
            tracing::error!("storage failure: {detail}");
            Problem::internal()
        }
    }
}
