use thiserror::Error;

use super::import::Rejection;
use super::language::Language;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TranslationsError {
    #[error("translation not found")]
    NotFound,
    #[error("the translation changes only in the code")]
    Locked,
    #[error("unknown language")]
    UnknownLanguage,
    #[error("{language} message is empty")]
    EmptyMessage { language: Language },
    #[error("{language} message is not valid ICU MessageFormat")]
    InvalidMessage { language: Language },
    #[error("{language} message must have the plural forms {}", forms.join(", "))]
    IncompletePlural {
        language: Language,
        forms: &'static [&'static str],
    },
    #[error("{language} message uses unknown placeholder {name}")]
    UnknownPlaceholder { language: Language, name: String },
    #[error("the file is not a spreadsheet")]
    ImportInvalidFile,
    #[error("the sheet must have the columns {expected}")]
    ImportInvalidHeader { expected: String },
    #[error("the import was refused with {} errors", .0.len())]
    ImportRejected(Vec<Rejection>),
    #[error("export failure: {0}")]
    ExportFailure(String),
    #[error("persistence failure: {0}")]
    PersistenceFailure(String),
}
