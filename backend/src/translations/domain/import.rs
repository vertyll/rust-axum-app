//! What is wrong with the rows of an imported spreadsheet. Everything is found
//! before anything is stored, so the file is corrected once, not row by row.

use std::collections::{BTreeMap, BTreeSet};

use super::icu;
use super::language::Language;
use super::translation::{LocalizedText, Translation};

/// One row of a spreadsheet; a text left out is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedRow {
    pub number: u32,
    pub key: String,
    pub message: LocalizedText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    pub row: u32,
    pub key: String,
    /// `None` when the reason concerns the whole row.
    pub language: Option<Language>,
    pub reason: RejectionReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RejectionReason {
    DuplicateKey,
    UnknownKey,
    Locked,
    EmptyMessage,
    TooLong,
    InvalidMessage,
    IncompletePlural { forms: &'static [&'static str] },
    UnknownPlaceholders { names: BTreeSet<String> },
}

#[must_use]
pub fn rejections(rows: &[ImportedRow], stored: &BTreeMap<String, Translation>) -> Vec<Rejection> {
    let mut seen = BTreeSet::new();
    rows.iter()
        .flat_map(|row| {
            let whole_row = |reason| {
                vec![Rejection {
                    row: row.number,
                    key: row.key.clone(),
                    language: None,
                    reason,
                }]
            };
            if !seen.insert(row.key.as_str()) {
                return whole_row(RejectionReason::DuplicateKey);
            }
            match stored.get(&row.key) {
                Some(translation) => row_rejections(row, translation),
                None => whole_row(RejectionReason::UnknownKey),
            }
        })
        .collect()
}

/// A text the row leaves as it is stored is not checked, so an exported file
/// can always be imported.
fn row_rejections(row: &ImportedRow, translation: &Translation) -> Vec<Rejection> {
    Language::ALL
        .into_iter()
        .filter(|language| row.message.get(*language) != translation.message.get(*language).trim())
        .flat_map(|language| {
            reasons(translation, language, row.message.get(language))
                .into_iter()
                .map(move |reason| Rejection {
                    row: row.number,
                    key: row.key.clone(),
                    language: Some(language),
                    reason,
                })
        })
        .collect()
}

fn reasons(translation: &Translation, language: Language, message: &str) -> Vec<RejectionReason> {
    if translation.is_locked() {
        return vec![RejectionReason::Locked];
    }
    if message.is_empty() {
        return if translation.default.has(language) {
            vec![RejectionReason::EmptyMessage]
        } else {
            Vec::new()
        };
    }
    if message.chars().count() > LocalizedText::MAX_LENGTH {
        return vec![RejectionReason::TooLong];
    }
    let Some(used) = icu::placeholders(message) else {
        return vec![RejectionReason::InvalidMessage];
    };
    let names: BTreeSet<String> = used.difference(&translation.default.placeholders()).cloned().collect();
    let plural = icu::required_plural_forms(message, language).map(|forms| RejectionReason::IncompletePlural { forms });
    let unknown = (!names.is_empty()).then_some(RejectionReason::UnknownPlaceholders { names });
    plural.into_iter().chain(unknown).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use jiff::Timestamp;

    use super::{ImportedRow, RejectionReason, rejections};
    use crate::translations::domain::{Language, LocalizedText, Translation};

    fn text(pl: &str, en: &str) -> LocalizedText {
        LocalizedText {
            pl: pl.to_string(),
            en: en.to_string(),
        }
    }

    fn stored() -> BTreeMap<String, Translation> {
        [
            ("greeting", text("Cześć {name}", "Hi {name}")),
            ("farewell", text("Pa", "Bye")),
            ("legal.terms.title", text("Regulamin", "Terms of use")),
        ]
        .into_iter()
        .map(|(key, default)| {
            let translation = Translation::new(key.to_string(), default, Timestamp::UNIX_EPOCH);
            (key.to_string(), translation)
        })
        .collect()
    }

    fn row(number: u32, key: &str, pl: &str, en: &str) -> ImportedRow {
        ImportedRow {
            number,
            key: key.to_string(),
            message: text(pl, en),
        }
    }

    #[test]
    fn a_text_left_as_it_is_needs_no_check_even_when_it_is_locked() {
        let rows = [
            row(2, "greeting", "Cześć {name}", "Hello {name}"),
            row(3, "legal.terms.title", "Regulamin", "Terms of use"),
        ];

        assert_eq!(rejections(&rows, &stored()), []);
    }

    #[test]
    fn a_text_without_a_default_may_be_filled_in_or_left_empty() {
        let greeting = Translation::new("greeting".to_string(), text("", "Hi {name}"), Timestamp::UNIX_EPOCH);
        let stored = BTreeMap::from([(greeting.key.clone(), greeting)]);

        assert_eq!(rejections(&[row(2, "greeting", "", "Hi {name}")], &stored), []);
        assert_eq!(
            rejections(&[row(2, "greeting", "Cześć {name}", "Hi {name}")], &stored),
            []
        );
        assert_eq!(
            rejections(&[row(2, "greeting", "Cześć {imie}", "Hi {name}")], &stored)[0].reason,
            RejectionReason::UnknownPlaceholders {
                names: BTreeSet::from(["imie".to_string()])
            }
        );
    }

    #[test]
    fn every_error_is_listed_with_its_row_and_language() {
        let too_long = "a".repeat(LocalizedText::MAX_LENGTH + 1);
        let rows = [
            row(2, "greeting", "Witaj {name", "{n, plural, one {#} few {#} other {#}}"),
            row(3, "farewell", "", &too_long),
            row(4, "legal.terms.title", "Zasady", "Terms of use"),
            row(5, "no.such.key", "Nowy", "New"),
            row(6, "farewell", "Pa", "Bye"),
        ];

        let found: Vec<_> = rejections(&rows, &stored())
            .into_iter()
            .map(|rejection| (rejection.row, rejection.language, rejection.reason))
            .collect();

        assert_eq!(
            found,
            [
                (2, Some(Language::Pl), RejectionReason::InvalidMessage),
                (
                    2,
                    Some(Language::En),
                    RejectionReason::IncompletePlural {
                        forms: &["one", "other"]
                    }
                ),
                (
                    2,
                    Some(Language::En),
                    RejectionReason::UnknownPlaceholders {
                        names: BTreeSet::from(["n".to_string()])
                    }
                ),
                (3, Some(Language::Pl), RejectionReason::EmptyMessage),
                (3, Some(Language::En), RejectionReason::TooLong),
                (4, Some(Language::Pl), RejectionReason::Locked),
                (5, None, RejectionReason::UnknownKey),
                (6, None, RejectionReason::DuplicateKey),
            ]
        );
    }
}
