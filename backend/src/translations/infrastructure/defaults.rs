//! The default catalogue: the messages every module ships, merged. A key may
//! have a text in one language only, and an administrator fills in the other;
//! no key may be shipped twice.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, bail};

use crate::shared_kernel::messages::Messages;
use crate::translations::domain::{Language, LocalizedText, icu};

/// # Errors
///
/// When a file is not a JSON object of valid ICU messages, a key has no text in
/// any language, or two owners ship the same key.
pub fn shipped(all: &[Messages]) -> anyhow::Result<BTreeMap<String, LocalizedText>> {
    let mut catalogue = BTreeMap::new();
    let mut owners: BTreeMap<String, &str> = BTreeMap::new();
    for messages in all {
        for (key, text) in merge(messages)? {
            if let Some(first) = owners.insert(key.clone(), messages.owner) {
                bail!("{key} is shipped by both {first} and {}", messages.owner);
            }
            catalogue.insert(key, text);
        }
    }
    Ok(catalogue)
}

fn merge(messages: &Messages) -> anyhow::Result<BTreeMap<String, LocalizedText>> {
    let owner = messages.owner;
    let mut pl: BTreeMap<String, String> =
        serde_json::from_str(messages.pl).with_context(|| format!("{owner}: pl.json"))?;
    let mut en: BTreeMap<String, String> =
        serde_json::from_str(messages.en).with_context(|| format!("{owner}: en.json"))?;

    let keys: BTreeSet<String> = pl.keys().chain(en.keys()).cloned().collect();
    let mut merged = BTreeMap::new();
    for key in keys {
        let text = LocalizedText {
            pl: pl.remove(&key).unwrap_or_default(),
            en: en.remove(&key).unwrap_or_default(),
        };
        if !Language::ALL.into_iter().any(|language| text.has(language)) {
            bail!("{owner}: {key} has no text");
        }
        for language in Language::ALL {
            let message = text.get(language);
            if icu::placeholders(message).is_none() || icu::required_plural_forms(message, language).is_some() {
                bail!("{owner}: {key} is not valid ICU MessageFormat: {message}");
            }
        }
        merged.insert(key, text);
    }
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::shipped;
    use crate::shared_kernel::messages::Messages;

    const GREETING: Messages = Messages {
        owner: "greeting",
        pl: r#"{"greeting.hello": "Cześć {name}"}"#,
        en: r#"{"greeting.hello": "Hello {name}"}"#,
    };

    #[test]
    fn the_messages_of_every_owner_are_merged() {
        let other = Messages {
            owner: "other",
            pl: r#"{"other.bye": "Pa"}"#,
            en: r#"{"other.bye": "Bye"}"#,
        };

        let catalogue = shipped(&[GREETING, other]).unwrap();

        assert_eq!(catalogue.keys().collect::<Vec<_>>(), ["greeting.hello", "other.bye"]);
    }

    #[test]
    fn a_key_shipped_twice_is_refused() {
        let error = shipped(&[GREETING, GREETING]).unwrap_err();

        assert!(error.to_string().contains("shipped by both"), "{error}");
    }

    #[test]
    fn a_key_with_a_text_in_one_language_is_taken_with_the_other_empty() {
        let partial = Messages { pl: "{}", ..GREETING };

        let catalogue = shipped(&[partial]).unwrap();

        assert_eq!(catalogue["greeting.hello"].pl, "");
        assert_eq!(catalogue["greeting.hello"].en, "Hello {name}");
    }

    #[test]
    fn a_key_without_any_text_is_refused() {
        let blank = Messages {
            pl: r#"{"greeting.hello": ""}"#,
            en: "{}",
            ..GREETING
        };

        assert!(shipped(&[blank]).is_err());
    }
}
