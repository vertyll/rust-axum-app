use axum::extract::multipart::MultipartError;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use super::responses::rejection;
use crate::shared_http::problem::{self, Problem};
use crate::translations::domain::TranslationsError;

/// The field of a request that holds the message.
const TEXT: &str = "text";

#[derive(Debug)]
pub enum ApiError {
    Translations(TranslationsError),
    Validation(validator::ValidationErrors),
    Multipart(MultipartError),
}

impl From<TranslationsError> for ApiError {
    fn from(err: TranslationsError) -> Self {
        Self::Translations(err)
    }
}

impl From<validator::ValidationErrors> for ApiError {
    fn from(errors: validator::ValidationErrors) -> Self {
        Self::Validation(errors)
    }
}

impl From<MultipartError> for ApiError {
    fn from(err: MultipartError) -> Self {
        Self::Multipart(err)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            ApiError::Validation(errors) => Problem::validation(&errors),
            ApiError::Multipart(err) => {
                tracing::debug!("rejected form: {err}");
                Problem::new(err.status(), problem::BAD_REQUEST)
            }
            ApiError::Translations(err) => translations_problem(err),
        }
        .into_response()
    }
}

fn translations_problem(err: TranslationsError) -> Problem {
    use TranslationsError as E;

    match err {
        E::NotFound => Problem::new(StatusCode::NOT_FOUND, "translations.errors.not_found"),
        E::Locked => Problem::new(StatusCode::CONFLICT, "translations.errors.locked"),
        E::UnknownLanguage => Problem::new(StatusCode::NOT_FOUND, "translations.errors.unknown_language"),
        E::EmptyMessage { .. } => Problem::field(TEXT, "translations.errors.empty_message"),
        E::InvalidMessage { .. } => Problem::field(TEXT, "translations.errors.invalid_message"),
        E::IncompletePlural { forms, .. } => {
            Problem::field(TEXT, "translations.errors.plural_forms").with_field_arg(TEXT, "forms", forms.join(", "))
        }
        E::UnknownPlaceholder { name, .. } => {
            Problem::field(TEXT, "translations.errors.unknown_placeholder").with_field_arg(TEXT, "name", name)
        }
        E::ImportInvalidFile => Problem::new(StatusCode::BAD_REQUEST, "translations.errors.import_invalid_file"),
        E::ImportInvalidHeader { expected } => {
            Problem::new(StatusCode::BAD_REQUEST, "translations.errors.import_invalid_header")
                .with_arg("expected", expected)
        }
        E::ImportRejected(rejections) => Problem::new(StatusCode::BAD_REQUEST, "translations.errors.import_rejected")
            .with_arg("count", rejections.len())
            .with_arg("rejections", rejections.iter().map(rejection).collect::<Vec<_>>()),
        E::ExportFailure(detail) => {
            tracing::error!("export failure: {detail}");
            Problem::new(StatusCode::INTERNAL_SERVER_ERROR, problem::INTERNAL)
        }
        E::PersistenceFailure(detail) => {
            tracing::error!("persistence failure: {detail}");
            Problem::new(StatusCode::INTERNAL_SERVER_ERROR, problem::INTERNAL)
        }
    }
}
