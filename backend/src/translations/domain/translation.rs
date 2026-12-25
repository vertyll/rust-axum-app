use std::collections::BTreeSet;

use jiff::Timestamp;

use super::error::TranslationsError;
use super::icu;
use super::language::Language;

/// A text in each language; an empty one is missing, and readers see its key
/// until somebody fills it in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalizedText {
    pub pl: String,
    pub en: String,
}

impl LocalizedText {
    pub const MAX_LENGTH: usize = 2000;

    #[must_use]
    pub fn trimmed(&self) -> Self {
        Self {
            pl: self.pl.trim().to_string(),
            en: self.en.trim().to_string(),
        }
    }

    #[must_use]
    pub fn get(&self, language: Language) -> &str {
        match language {
            Language::Pl => &self.pl,
            Language::En => &self.en,
        }
    }

    #[must_use]
    pub fn has(&self, language: Language) -> bool {
        !self.get(language).trim().is_empty()
    }

    /// The code fills in the same ones whatever the language, so those of both
    /// are known in each.
    #[must_use]
    pub fn placeholders(&self) -> BTreeSet<String> {
        Language::ALL
            .into_iter()
            .filter_map(|language| icu::placeholders(self.get(language)))
            .flatten()
            .collect()
    }

    #[must_use]
    fn replacing_defaults(&self, old: &Self, new: &Self) -> Self {
        let follow = |text: &String, old: &String, new: &String| if text == old { new } else { text }.clone();
        Self {
            pl: follow(&self.pl, &old.pl, &new.pl),
            en: follow(&self.en, &old.en, &new.en),
        }
    }
}

/// One catalogue entry: the message clients render and the shipped default
/// it falls back to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    pub key: String,
    pub message: LocalizedText,
    pub default: LocalizedText,
    pub customized: bool,
    pub updated_at: Timestamp,
}

/// The terms of use, the privacy policy and the dates of both, which change
/// only in the code.
const LEGAL_TEXTS: &str = "legal.";

impl Translation {
    /// Whether nobody may word the message differently, not even an admin.
    #[must_use]
    pub fn is_locked(&self) -> bool {
        self.key.starts_with(LEGAL_TEXTS)
    }

    /// Whether the key or the text in either language holds `needle`, which
    /// is lower case; an empty one is in every message.
    #[must_use]
    pub fn mentions(&self, needle: &str) -> bool {
        [&self.key, &self.message.pl, &self.message.en]
            .iter()
            .any(|text| text.to_lowercase().contains(needle))
    }

    #[must_use]
    pub fn lacks_a_text(&self) -> bool {
        Language::ALL.into_iter().any(|language| !self.message.has(language))
    }

    #[must_use]
    pub fn new(key: String, default: LocalizedText, now: Timestamp) -> Self {
        Self {
            key,
            message: default.clone(),
            default,
            customized: false,
            updated_at: now,
        }
    }

    /// Replaces the message after checking every language parses and uses
    /// only the arguments its defaults use. The default itself is no override,
    /// and only a text without a default may be left empty.
    pub fn customize(&mut self, message: LocalizedText, now: Timestamp) -> Result<(), TranslationsError> {
        self.require_unlocked()?;
        let known = self.default.placeholders();
        for language in Language::ALL {
            if self.default.has(language) && !message.has(language) {
                return Err(TranslationsError::EmptyMessage { language });
            }
            let used =
                icu::placeholders(message.get(language)).ok_or(TranslationsError::InvalidMessage { language })?;
            if let Some(forms) = icu::required_plural_forms(message.get(language), language) {
                return Err(TranslationsError::IncompletePlural { language, forms });
            }
            if let Some(name) = used.difference(&known).next() {
                return Err(TranslationsError::UnknownPlaceholder {
                    language,
                    name: name.clone(),
                });
            }
        }
        self.customized = message != self.default;
        self.message = message;
        self.updated_at = now;
        Ok(())
    }

    pub fn reset(&mut self, now: Timestamp) -> Result<(), TranslationsError> {
        self.require_unlocked()?;
        self.message = self.default.clone();
        self.customized = false;
        self.updated_at = now;
        Ok(())
    }

    /// Adopts a new shipped default; an admin's override survives it, in its
    /// language alone, unless the message has been locked since. Returns
    /// whether anything changed.
    pub fn refresh_default(&mut self, default: &LocalizedText, now: Timestamp) -> bool {
        let loses_override = self.customized && self.is_locked();
        if &self.default == default && !loses_override {
            return false;
        }
        self.message = if loses_override {
            default.clone()
        } else {
            self.message.replacing_defaults(&self.default, default)
        };
        self.default = default.clone();
        self.customized = self.message != self.default;
        self.updated_at = now;
        true
    }

    fn require_unlocked(&self) -> Result<(), TranslationsError> {
        if self.is_locked() {
            return Err(TranslationsError::Locked);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::{LocalizedText, Translation};
    use crate::translations::domain::{Language, TranslationsError};

    fn text(pl: &str, en: &str) -> LocalizedText {
        LocalizedText {
            pl: pl.to_string(),
            en: en.to_string(),
        }
    }

    fn password_rule() -> Translation {
        Translation::new(
            "users.validators.password.too_short".to_string(),
            text(
                "Hasło musi mieć co najmniej {min, plural, one {# znak} few {# znaki} many {# znaków} other {# znaku}}.",
                "Password must be at least {min, plural, one {# character} other {# characters}} long.",
            ),
            Timestamp::UNIX_EPOCH,
        )
    }

    #[test]
    fn customize_accepts_a_message_using_known_arguments() {
        let mut translation = password_rule();

        translation
            .customize(text("Za krótkie (min. {min})", "Too short"), Timestamp::UNIX_EPOCH)
            .unwrap();

        assert!(translation.customized);
        assert_eq!(translation.message.pl, "Za krótkie (min. {min})");
    }

    #[test]
    fn a_message_equal_to_the_default_is_no_override() {
        let mut translation = password_rule();

        translation
            .customize(text("Za krótkie", "Too short"), Timestamp::UNIX_EPOCH)
            .unwrap();
        translation
            .customize(translation.default.clone(), Timestamp::UNIX_EPOCH)
            .unwrap();

        assert!(!translation.customized);
    }

    #[test]
    fn customize_rejects_broken_syntax_and_unknown_arguments() {
        let mut translation = password_rule();

        assert_eq!(
            translation.customize(text("{min, plural,", "ok"), Timestamp::UNIX_EPOCH),
            Err(TranslationsError::InvalidMessage { language: Language::Pl })
        );
        assert_eq!(
            translation.customize(text("ok", "Hi {user}"), Timestamp::UNIX_EPOCH),
            Err(TranslationsError::UnknownPlaceholder {
                language: Language::En,
                name: "user".to_string()
            })
        );
        assert!(!translation.customized);
    }

    #[test]
    fn a_text_without_a_default_is_filled_in_with_the_arguments_of_the_other_language() {
        let mut greeting = Translation::new("greeting".to_string(), text("", "Hi {name}"), Timestamp::UNIX_EPOCH);

        assert_eq!(
            greeting.customize(text("Cześć {imie}", "Hi {name}"), Timestamp::UNIX_EPOCH),
            Err(TranslationsError::UnknownPlaceholder {
                language: Language::Pl,
                name: "imie".to_string()
            })
        );
        assert_eq!(
            greeting.customize(text("Cześć {name}", " "), Timestamp::UNIX_EPOCH),
            Err(TranslationsError::EmptyMessage { language: Language::En })
        );
        greeting
            .customize(text("Cześć {name}", "Hi {name}"), Timestamp::UNIX_EPOCH)
            .unwrap();

        assert!(greeting.refresh_default(&text("", "Hello {name}"), Timestamp::UNIX_EPOCH));
        assert_eq!(greeting.message, text("Cześć {name}", "Hello {name}"));
        assert!(greeting.customized);
    }

    #[test]
    fn a_legal_text_is_changed_by_nobody() {
        let default = text("Regulamin", "Terms");
        let mut terms = Translation::new("legal.terms.title".to_string(), default.clone(), Timestamp::UNIX_EPOCH);

        assert_eq!(
            terms.customize(text("Inny", "Other"), Timestamp::UNIX_EPOCH),
            Err(TranslationsError::Locked)
        );
        assert_eq!(terms.reset(Timestamp::UNIX_EPOCH), Err(TranslationsError::Locked));
        assert_eq!(terms.message, default);
    }

    #[test]
    fn a_text_locked_since_it_was_changed_goes_back_to_its_default() {
        let default = text("Regulamin", "Terms");
        let mut terms = Translation {
            message: text("Inny", "Other"),
            customized: true,
            ..Translation::new("legal.terms.title".to_string(), default.clone(), Timestamp::UNIX_EPOCH)
        };

        assert!(terms.refresh_default(&default, Timestamp::UNIX_EPOCH));
        assert_eq!(terms.message, default);
        assert!(!terms.customized);
        assert!(!terms.refresh_default(&default, Timestamp::UNIX_EPOCH));
    }

    #[test]
    fn new_default_keeps_an_override_and_reset_restores_the_default() {
        let mut translation = password_rule();
        translation.customize(text("A", "B"), Timestamp::UNIX_EPOCH).unwrap();

        assert!(translation.refresh_default(&text("C", "D"), Timestamp::UNIX_EPOCH));
        assert_eq!(translation.message, text("A", "B"));

        translation.reset(Timestamp::UNIX_EPOCH).unwrap();
        assert_eq!(translation.message, text("C", "D"));
        assert!(!translation.customized);
    }
}
