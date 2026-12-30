use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use crate::translations::application::ImportResult;
use crate::translations::domain::{Language, LocalizedText, Rejection, RejectionReason, Translation};

/// The messages of one language by their keys, in an object so that a field can
/// be added without breaking a client.
#[derive(Debug, Serialize, ToSchema)]
pub struct CatalogueResponse {
    pub language: &'static str,
    pub entries: BTreeMap<String, String>,
}

impl CatalogueResponse {
    #[must_use]
    pub fn new(language: Language, entries: BTreeMap<String, String>) -> Self {
        Self {
            language: language.code(),
            entries,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TranslationResponse {
    pub key: String,
    /// One for each language of the application.
    pub translations: Vec<KeyTranslationResponse>,
    pub locked: bool,
    pub updated_at: Timestamp,
}

/// What a key says in one language.
#[derive(Debug, Serialize, ToSchema)]
pub struct KeyTranslationResponse {
    pub language: &'static str,
    pub text: String,
    pub default_text: String,
    /// Whether an administrator has worded it differently from the default.
    pub customized: bool,
    /// The default it was written against, once there is another; it may have
    /// been empty.
    pub overridden_default: Option<String>,
}

impl From<Translation> for TranslationResponse {
    fn from(translation: Translation) -> Self {
        Self {
            translations: Language::ALL
                .into_iter()
                .map(|language| KeyTranslationResponse::of(&translation, language))
                .collect(),
            locked: translation.is_locked(),
            key: translation.key,
            updated_at: translation.updated_at,
        }
    }
}

impl KeyTranslationResponse {
    fn of(translation: &Translation, language: Language) -> Self {
        Self {
            language: language.code(),
            text: translation.message.get(language).to_owned(),
            default_text: translation.default.get(language).to_owned(),
            customized: translation.is_customized(language),
            overridden_default: translation.outdated_default(language).map(str::to_owned),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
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
    use std::collections::BTreeMap;

    use jiff::Timestamp;
    use serde_json::json;

    use super::{TranslationResponse, rejection};
    use crate::translations::domain::{Language, LocalizedText, Rejection, RejectionReason, Translation};

    fn text(pl: &str, en: &str) -> LocalizedText {
        LocalizedText {
            pl: pl.to_string(),
            en: en.to_string(),
        }
    }

    #[test]
    fn a_translation_gives_each_language_with_the_default_an_override_was_written_against() {
        let translation = Translation {
            key: "common.save".to_string(),
            message: text("Zachowaj", ""),
            default: text("Zapisz zmiany", ""),
            overridden_defaults: BTreeMap::from([(Language::Pl, "Zapisz".to_string())]),
            updated_at: Timestamp::UNIX_EPOCH,
        };

        assert_eq!(
            serde_json::to_value(TranslationResponse::from(translation)).unwrap(),
            json!({
                "key": "common.save",
                "translations": [
                    {
                        "language": "pl",
                        "text": "Zachowaj",
                        "default_text": "Zapisz zmiany",
                        "customized": true,
                        "overridden_default": "Zapisz",
                    },
                    {
                        "language": "en",
                        "text": "",
                        "default_text": "",
                        "customized": false,
                        "overridden_default": null,
                    },
                ],
                "locked": false,
                "updated_at": "1970-01-01T00:00:00Z",
            })
        );
    }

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
