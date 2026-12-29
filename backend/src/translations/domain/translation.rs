use std::collections::{BTreeMap, BTreeSet};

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

    fn set(&mut self, language: Language, text: String) {
        match language {
            Language::Pl => self.pl = text,
            Language::En => self.en = text,
        }
    }
}

/// What an administrator looks for in the catalogue; a translation is in a
/// status when any of its languages is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranslationStatus {
    /// Without a message, so readers see the key.
    Missing,
    /// Worded differently from the default.
    Overridden,
    /// Worded differently from a default that has changed since.
    Outdated,
}

/// One catalogue entry: the message clients render and the shipped default
/// it falls back to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    pub key: String,
    pub message: LocalizedText,
    pub default: LocalizedText,
    /// The default each override was written against; a language that follows
    /// its default has none.
    pub overridden_defaults: BTreeMap<Language, String>,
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
    pub fn is_customized(&self, language: Language) -> bool {
        self.overridden_defaults.contains_key(&language)
    }

    /// The default an override was written against, once the application ships
    /// another one.
    #[must_use]
    pub fn outdated_default(&self, language: Language) -> Option<&str> {
        self.overridden_defaults
            .get(&language)
            .map(String::as_str)
            .filter(|overridden| *overridden != self.default.get(language))
    }

    #[must_use]
    pub fn is_in(&self, status: TranslationStatus) -> bool {
        Language::ALL.into_iter().any(|language| match status {
            TranslationStatus::Missing => !self.message.has(language),
            TranslationStatus::Overridden => self.is_customized(language),
            TranslationStatus::Outdated => self.outdated_default(language).is_some(),
        })
    }

    #[must_use]
    pub fn new(key: String, default: LocalizedText, now: Timestamp) -> Self {
        Self {
            key,
            message: default.clone(),
            default,
            overridden_defaults: BTreeMap::new(),
            updated_at: now,
        }
    }

    /// Words one language after checking the message parses and uses only the
    /// arguments the defaults use. The same message again is one written
    /// against the present default, and the default itself is no override; an
    /// empty one is refused, since a message is given up by resetting it.
    pub fn customize(&mut self, language: Language, message: &str, now: Timestamp) -> Result<(), TranslationsError> {
        self.require_unlocked()?;
        if message.trim().is_empty() {
            return Err(TranslationsError::EmptyMessage { language });
        }
        let used = icu::placeholders(message).ok_or(TranslationsError::InvalidMessage { language })?;
        if let Some(forms) = icu::required_plural_forms(message, language) {
            return Err(TranslationsError::IncompletePlural { language, forms });
        }
        if let Some(name) = used.difference(&self.default.placeholders()).next() {
            return Err(TranslationsError::UnknownPlaceholder {
                language,
                name: name.clone(),
            });
        }
        self.word(language, message);
        self.updated_at = now;
        Ok(())
    }

    pub fn reset(&mut self, language: Language, now: Timestamp) -> Result<(), TranslationsError> {
        self.require_unlocked()?;
        self.follow_default(language);
        self.updated_at = now;
        Ok(())
    }

    /// Takes the texts of an imported row that differ; an outdated one left as
    /// it is stays outdated. Returns whether anything changed.
    pub fn import(&mut self, message: &LocalizedText, now: Timestamp) -> Result<bool, TranslationsError> {
        let current = self.message.trimmed();
        let mut changed = false;
        for language in Language::ALL {
            let text = message.get(language);
            if text == current.get(language) {
                continue;
            }
            if text.is_empty() && !self.default.has(language) {
                self.reset(language, now)?;
            } else {
                self.customize(language, text, now)?;
            }
            changed = true;
        }
        Ok(changed)
    }

    /// Adopts a new shipped default. A message nobody has worded differently
    /// follows it, in its language alone; an override stays, against the old
    /// default, unless the message has been locked since. Returns whether
    /// anything changed.
    pub fn refresh_default(&mut self, default: &LocalizedText, now: Timestamp) -> bool {
        let loses_override = !self.overridden_defaults.is_empty() && self.is_locked();
        if &self.default == default && !loses_override {
            return false;
        }
        self.default = default.clone();
        for language in Language::ALL {
            let follows = self.is_locked()
                || !self.is_customized(language)
                || self.message.get(language) == default.get(language);
            if follows {
                self.follow_default(language);
            }
        }
        self.updated_at = now;
        true
    }

    fn word(&mut self, language: Language, message: &str) {
        if message == self.default.get(language) {
            self.overridden_defaults.remove(&language);
        } else {
            self.overridden_defaults
                .insert(language, self.default.get(language).to_owned());
        }
        self.message.set(language, message.to_owned());
    }

    fn follow_default(&mut self, language: Language) {
        let default = self.default.get(language).to_owned();
        self.word(language, &default);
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
    use std::collections::BTreeMap;

    use jiff::Timestamp;

    use super::{LocalizedText, Translation, TranslationStatus};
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

    const NOW: Timestamp = Timestamp::UNIX_EPOCH;

    #[test]
    fn customize_accepts_a_message_using_known_arguments_in_one_language() {
        let mut translation = password_rule();

        translation
            .customize(Language::Pl, "Za krótkie (min. {min})", NOW)
            .unwrap();

        assert!(translation.is_customized(Language::Pl));
        assert!(!translation.is_customized(Language::En));
        assert_eq!(translation.message.pl, "Za krótkie (min. {min})");
    }

    #[test]
    fn a_message_equal_to_the_default_is_no_override() {
        let mut translation = password_rule();
        let default = translation.default.pl.clone();

        translation.customize(Language::Pl, "Za krótkie", NOW).unwrap();
        translation.customize(Language::Pl, &default, NOW).unwrap();

        assert!(!translation.is_in(TranslationStatus::Overridden));
    }

    #[test]
    fn customize_rejects_broken_syntax_and_unknown_arguments() {
        let mut translation = password_rule();

        assert_eq!(
            translation.customize(Language::Pl, "{min, plural,", NOW),
            Err(TranslationsError::InvalidMessage { language: Language::Pl })
        );
        assert_eq!(
            translation.customize(Language::En, "Hi {user}", NOW),
            Err(TranslationsError::UnknownPlaceholder {
                language: Language::En,
                name: "user".to_string()
            })
        );
        assert!(!translation.is_in(TranslationStatus::Overridden));
    }

    #[test]
    fn a_text_without_a_default_is_filled_in_with_the_arguments_of_the_other_language() {
        let mut greeting = Translation::new("greeting".to_string(), text("", "Hi {name}"), NOW);
        assert!(greeting.is_in(TranslationStatus::Missing));

        assert_eq!(
            greeting.customize(Language::Pl, "Cześć {imie}", NOW),
            Err(TranslationsError::UnknownPlaceholder {
                language: Language::Pl,
                name: "imie".to_string()
            })
        );
        assert_eq!(
            greeting.customize(Language::Pl, " ", NOW),
            Err(TranslationsError::EmptyMessage { language: Language::Pl })
        );
        greeting.customize(Language::Pl, "Cześć {name}", NOW).unwrap();

        assert!(greeting.refresh_default(&text("", "Hello {name}"), NOW));
        assert_eq!(greeting.message, text("Cześć {name}", "Hello {name}"));
        assert!(greeting.is_customized(Language::Pl));
        assert!(!greeting.is_in(TranslationStatus::Missing));

        greeting.reset(Language::Pl, NOW).unwrap();
        assert!(greeting.is_in(TranslationStatus::Missing));
    }

    #[test]
    fn a_legal_text_is_changed_by_nobody() {
        let default = text("Regulamin", "Terms");
        let mut terms = Translation::new("legal.terms.title".to_string(), default.clone(), NOW);

        assert_eq!(
            terms.customize(Language::Pl, "Inny", NOW),
            Err(TranslationsError::Locked)
        );
        assert_eq!(terms.reset(Language::Pl, NOW), Err(TranslationsError::Locked));
        assert_eq!(terms.message, default);
    }

    #[test]
    fn a_text_locked_since_it_was_changed_goes_back_to_its_default() {
        let default = text("Regulamin", "Terms");
        let mut terms = Translation {
            message: text("Inny", "Terms"),
            overridden_defaults: BTreeMap::from([(Language::Pl, "Regulamin".to_string())]),
            ..Translation::new("legal.terms.title".to_string(), default.clone(), NOW)
        };

        assert!(terms.refresh_default(&default, NOW));
        assert_eq!(terms.message, default);
        assert!(!terms.is_in(TranslationStatus::Overridden));
        assert!(!terms.refresh_default(&default, NOW));
    }

    #[test]
    fn an_override_is_outdated_once_its_default_has_changed_until_it_is_kept_or_given_up() {
        let mut save = Translation::new("save".to_string(), text("Zapisz", "Save"), NOW);
        save.customize(Language::Pl, "Zachowaj", NOW).unwrap();

        assert!(save.refresh_default(&text("Zapisz zmiany", "Save changes"), NOW));
        assert_eq!(save.message, text("Zachowaj", "Save changes"));
        assert_eq!(save.outdated_default(Language::Pl), Some("Zapisz"));
        assert_eq!(save.outdated_default(Language::En), None);

        let mut kept = save.clone();
        kept.customize(Language::Pl, "Zachowaj", NOW).unwrap();
        assert!(!kept.is_in(TranslationStatus::Outdated));
        assert!(kept.is_customized(Language::Pl));

        save.reset(Language::Pl, NOW).unwrap();
        assert_eq!(save.message, text("Zapisz zmiany", "Save changes"));
        assert!(!save.is_in(TranslationStatus::Overridden));
    }

    #[test]
    fn an_override_the_new_default_says_too_is_none() {
        let mut save = Translation::new("save".to_string(), text("Zapisz", "Save"), NOW);
        save.customize(Language::Pl, "Zachowaj", NOW).unwrap();

        save.refresh_default(&text("Zachowaj", "Save"), NOW);

        assert!(!save.is_in(TranslationStatus::Overridden));
    }

    #[test]
    fn an_import_leaves_an_outdated_text_it_does_not_change_outdated() {
        let mut save = Translation::new("save".to_string(), text("Zapisz", "Save"), NOW);
        save.customize(Language::Pl, "Zachowaj", NOW).unwrap();
        save.refresh_default(&text("Zapisz zmiany", "Save"), NOW);

        assert_eq!(save.import(&text("Zachowaj", "Save"), NOW), Ok(false));
        assert_eq!(save.import(&text("Zachowaj", "Keep"), NOW), Ok(true));

        assert!(save.is_in(TranslationStatus::Outdated));
        assert!(save.is_customized(Language::En));
    }
}
