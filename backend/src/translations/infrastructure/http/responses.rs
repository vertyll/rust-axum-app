use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

use crate::translations::application::ImportResult;
use crate::translations::domain::{Language, LocalizedText, Rejection, RejectionReason, Translation};

#[derive(Debug, Serialize)]
pub struct LocalizedTextResponse {
    pub pl: String,
    pub en: String,
}

impl From<LocalizedText> for LocalizedTextResponse {
    fn from(text: LocalizedText) -> Self {
        Self {
            pl: text.pl,
            en: text.en,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct TranslationResponse {
    pub key: String,
    pub message: LocalizedTextResponse,
    pub default: LocalizedTextResponse,
    /// The languages an administrator has worded differently from the default.
    pub customized: Vec<&'static str>,
    /// Those of them whose default has changed since, each with the default it
    /// was written against.
    pub outdated: BTreeMap<&'static str, String>,
    pub locked: bool,
    pub updated_at: Timestamp,
}

impl From<Translation> for TranslationResponse {
    fn from(translation: Translation) -> Self {
        Self {
            customized: Language::ALL
                .into_iter()
                .filter(|language| translation.is_customized(*language))
                .map(Language::code)
                .collect(),
            outdated: Language::ALL
                .into_iter()
                .filter_map(|language| Some((language.code(), translation.outdated_default(language)?.to_owned())))
                .collect(),
            locked: translation.is_locked(),
            key: translation.key,
            message: translation.message.into(),
            default: translation.default.into(),
            updated_at: translation.updated_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ImportResponse {
    pub updated: usize,
    pub unchanged: usize,
}

impl From<ImportResult> for ImportResponse {
    fn from(result: ImportResult) -> Self {
        Self {
            updated: result.updated,
            unchanged: result.unchanged,
        }
    }
}

/// One entry of `args.rejections`, with a message key and its arguments.
#[must_use]
pub fn rejection(rejection: &Rejection) -> Value {
    let (code, args) = match &rejection.reason {
        RejectionReason::DuplicateKey => ("translations.errors.import_duplicate_key", json!({})),
        RejectionReason::UnknownKey => ("translations.errors.import_unknown_key", json!({})),
        RejectionReason::Locked => ("translations.errors.import_locked_key", json!({})),
        RejectionReason::EmptyMessage => ("translations.errors.import_empty_message", json!({})),
        RejectionReason::TooLong => (
            "translations.errors.import_too_long",
            json!({"max": LocalizedText::MAX_LENGTH}),
        ),
        RejectionReason::InvalidMessage => ("translations.errors.import_invalid_message", json!({})),
        RejectionReason::IncompletePlural { forms } => (
            "translations.errors.import_plural_forms",
            json!({"forms": forms.join(", ")}),
        ),
        RejectionReason::UnknownPlaceholders { names } => (
            "translations.errors.import_unknown_placeholders",
            json!({"placeholders": names.iter().map(String::as_str).collect::<Vec<_>>().join(", ")}),
        ),
    };
    json!({
        "row": rejection.row,
        "key": rejection.key,
        "language": rejection.language.map(Language::code),
        "code": code,
        "args": args,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::rejection;
    use crate::translations::domain::{Language, Rejection, RejectionReason};

    #[test]
    fn a_rejection_names_the_row_the_key_the_language_and_the_reason() {
        let refused = Rejection {
            row: 7,
            key: "greeting".to_string(),
            language: Some(Language::Pl),
            reason: RejectionReason::IncompletePlural {
                forms: &["one", "few", "many", "other"],
            },
        };

        assert_eq!(
            rejection(&refused),
            json!({
                "row": 7,
                "key": "greeting",
                "language": "pl",
                "code": "translations.errors.import_plural_forms",
                "args": {"forms": "one, few, many, other"},
            })
        );
    }
}
