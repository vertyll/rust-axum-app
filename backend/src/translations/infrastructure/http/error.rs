use axum::extract::multipart::MultipartError;
use axum::response::{IntoResponse, Response};

use super::responses::rejection;
use crate::shared_http::problem::{Problem, StatusProblem, problem_kinds};
use crate::translations::domain::TranslationsError;

/// The field of a request that holds the message.
const TEXT: &str = "text";

problem_kinds! {
    /// The refusals of the translations module.
    pub enum TranslationsProblem {
        NotFound => (NOT_FOUND, "translations.errors.not_found"),
        Locked => (CONFLICT, "translations.errors.locked"),
        UnknownLanguage => (NOT_FOUND, "translations.errors.unknown_language"),
        ImportInvalidFile => (BAD_REQUEST, "translations.errors.import_invalid_file"),
        ImportInvalidHeader => (BAD_REQUEST, "translations.errors.import_invalid_header"),
        ImportRejected => (BAD_REQUEST, "translations.errors.import_rejected"),
    }
}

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
                Problem::of_status(err.status(), StatusProblem::BadRequest)
            }
            ApiError::Translations(err) => translations_problem(err),
        }
        .into_response()
    }
}

fn translations_problem(err: TranslationsError) -> Problem {
    use TranslationsError as E;

    match err {
        E::NotFound => Problem::new(TranslationsProblem::NotFound),
        E::Locked => Problem::new(TranslationsProblem::Locked),
        E::UnknownLanguage => Problem::new(TranslationsProblem::UnknownLanguage),
        E::EmptyMessage { .. } => Problem::field(TEXT, "translations.errors.empty_message"),
        E::InvalidMessage { .. } => Problem::field(TEXT, "translations.errors.invalid_message"),
        E::IncompletePlural { forms, .. } => {
            Problem::field(TEXT, "translations.errors.plural_forms").with_field_arg(TEXT, "forms", forms.join(", "))
        }
        E::UnknownPlaceholder { name, .. } => {
            Problem::field(TEXT, "translations.errors.unknown_placeholder").with_field_arg(TEXT, "name", name)
        }
        E::ImportInvalidFile => Problem::new(TranslationsProblem::ImportInvalidFile),
        E::ImportInvalidHeader { expected } => {
            Problem::new(TranslationsProblem::ImportInvalidHeader).with_arg("expected", expected)
        }
        E::ImportRejected(rejections) => Problem::new(TranslationsProblem::ImportRejected)
            .with_arg("count", rejections.len())
            .with_arg("rejections", rejections.iter().map(rejection).collect::<Vec<_>>()),
        E::ExportFailure(detail) => {
            tracing::error!("export failure: {detail}");
            Problem::internal()
        }
        E::PersistenceFailure(detail) => {
            tracing::error!("persistence failure: {detail}");
            Problem::internal()
        }
    }
}
