use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use jiff::Timestamp;

use crate::translations::domain::{
    ImportedRow, Language, LocalizedText, Translation, TranslationRepository, TranslationStatus, TranslationsError,
    import,
};

/// How many rows of a spreadsheet changed a text, and how many did not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportResult {
    pub updated: usize,
    pub unchanged: usize,
}

#[derive(Clone)]
pub struct TranslationsService<R> {
    repository: R,
    defaults: Arc<BTreeMap<String, LocalizedText>>,
}

impl<R: TranslationRepository> TranslationsService<R> {
    pub fn new(repository: R, defaults: BTreeMap<String, LocalizedText>) -> Self {
        Self {
            repository,
            defaults: Arc::new(defaults),
        }
    }

    pub async fn catalogue(&self, language: Language) -> Result<BTreeMap<String, String>, TranslationsError> {
        let translations = self.repository.find_all().await?;
        Ok(translations
            .into_iter()
            .filter(|translation| translation.message.has(language))
            .map(|translation| (translation.key, translation.message.get(language).to_string()))
            .collect())
    }

    /// Every message whose key or text, in either language, holds `filter`,
    /// whatever the case, by key; with a `status`, only those in it.
    pub async fn list(
        &self,
        filter: &str,
        status: Option<TranslationStatus>,
    ) -> Result<Vec<Translation>, TranslationsError> {
        let filter = filter.trim().to_lowercase();
        let mut translations: Vec<Translation> = self
            .repository
            .find_all()
            .await?
            .into_iter()
            .filter(|translation| {
                translation.mentions(&filter) && status.is_none_or(|status| translation.is_in(status))
            })
            .collect();
        translations.sort_by(|left, right| left.key.cmp(&right.key));
        Ok(translations)
    }

    pub async fn customize(
        &self,
        key: &str,
        language: Language,
        message: &str,
    ) -> Result<Translation, TranslationsError> {
        let mut translation = self.find(key).await?;
        translation.customize(language, message, Timestamp::now())?;
        self.repository.update(&translation).await?;
        Ok(translation)
    }

    pub async fn reset(&self, key: &str, language: Language) -> Result<Translation, TranslationsError> {
        let mut translation = self.find(key).await?;
        translation.reset(language, Timestamp::now())?;
        self.repository.update(&translation).await?;
        Ok(translation)
    }

    /// Takes the texts of every row or, when anything in them is wrong, none.
    pub async fn import(&self, rows: Vec<ImportedRow>) -> Result<ImportResult, TranslationsError> {
        let stored: BTreeMap<String, Translation> = self
            .repository
            .find_all()
            .await?
            .into_iter()
            .map(|translation| (translation.key.clone(), translation))
            .collect();
        let rejections = import::rejections(&rows, &stored);
        if !rejections.is_empty() {
            return Err(TranslationsError::ImportRejected(rejections));
        }

        let now = Timestamp::now();
        let total = rows.len();
        let mut changed = Vec::new();
        for row in rows {
            let mut translation = stored.get(&row.key).cloned().ok_or(TranslationsError::NotFound)?;
            if translation.import(&row.message, now)? {
                changed.push(translation);
            }
        }
        self.repository.update_all(&changed).await?;
        Ok(ImportResult {
            updated: changed.len(),
            unchanged: total - changed.len(),
        })
    }

    /// Brings the stored catalogue in line with the shipped defaults: adds
    /// new keys, adopts changed defaults and drops keys the code no longer uses.
    pub async fn synchronize(&self) -> Result<(), TranslationsError> {
        let now = Timestamp::now();
        let stored = self.repository.find_all().await?;
        let stored_keys: BTreeSet<&str> = stored.iter().map(|translation| translation.key.as_str()).collect();

        for mut translation in stored.iter().cloned() {
            match self.defaults.get(&translation.key) {
                Some(default) => {
                    if translation.refresh_default(default, now) {
                        self.repository.update(&translation).await?;
                    }
                }
                None => self.repository.delete(&translation.key).await?,
            }
        }

        for (key, default) in self.defaults.iter() {
            if !stored_keys.contains(key.as_str()) {
                self.repository
                    .create(&Translation::new(key.clone(), default.clone(), now))
                    .await?;
            }
        }
        Ok(())
    }

    async fn find(&self, key: &str) -> Result<Translation, TranslationsError> {
        self.repository.find(key).await?.ok_or(TranslationsError::NotFound)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{ImportResult, TranslationsService};
    use crate::translations::application::testing::InMemoryTranslations;
    use crate::translations::domain::{ImportedRow, Language, LocalizedText, TranslationStatus, TranslationsError};

    fn text(pl: &str, en: &str) -> LocalizedText {
        LocalizedText {
            pl: pl.to_string(),
            en: en.to_string(),
        }
    }

    fn service(
        defaults: &[(&str, LocalizedText)],
        repository: InMemoryTranslations,
    ) -> TranslationsService<InMemoryTranslations> {
        let defaults: BTreeMap<String, LocalizedText> = defaults
            .iter()
            .map(|(key, text)| ((*key).to_string(), text.clone()))
            .collect();
        TranslationsService::new(repository, defaults)
    }

    fn row(number: u32, key: &str, pl: &str, en: &str) -> ImportedRow {
        ImportedRow {
            number,
            key: key.to_string(),
            message: text(pl, en),
        }
    }

    #[tokio::test]
    async fn an_import_changes_the_texts_that_differ() {
        let defaults = [("a", text("A", "A")), ("b", text("B", "B"))];
        let service = service(&defaults, InMemoryTranslations::default());
        service.synchronize().await.unwrap();

        let result = service
            .import(vec![row(2, "a", "Aa", "A"), row(3, "b", "B", "B")])
            .await
            .unwrap();

        assert_eq!(
            result,
            ImportResult {
                updated: 1,
                unchanged: 1
            }
        );
        let translations = service.list("", None).await.unwrap();
        assert_eq!(translations[0].message, text("Aa", "A"));
        assert!(translations[0].is_customized(Language::Pl) && !translations[0].is_customized(Language::En));
        assert!(!translations[1].is_in(TranslationStatus::Overridden));
    }

    #[tokio::test]
    async fn one_error_keeps_the_whole_import_out() {
        let defaults = [("a", text("A", "A")), ("b", text("B", "B"))];
        let service = service(&defaults, InMemoryTranslations::default());
        service.synchronize().await.unwrap();

        let refused = service
            .import(vec![row(2, "a", "Aa", "Aa"), row(3, "b", "{b", "B")])
            .await;

        assert!(matches!(refused, Err(TranslationsError::ImportRejected(rejections)) if rejections.len() == 1));
        assert!(
            service
                .list("", None)
                .await
                .unwrap()
                .iter()
                .all(|translation| !translation.is_in(TranslationStatus::Overridden))
        );
    }

    #[tokio::test]
    async fn synchronize_adds_updates_and_removes_keys() {
        let repository = InMemoryTranslations::default();
        service(&[("a", text("A", "A")), ("old", text("O", "O"))], repository.clone())
            .synchronize()
            .await
            .unwrap();

        let current = service(&[("a", text("A2", "A2")), ("b", text("B", "B"))], repository.clone());
        current.synchronize().await.unwrap();

        let catalogue = current.catalogue(Language::Pl).await.unwrap();
        assert_eq!(catalogue.keys().collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(catalogue["a"], "A2");
    }

    #[tokio::test]
    async fn override_survives_synchronization_until_reset() {
        let repository = InMemoryTranslations::default();
        let translations = service(&[("greeting", text("Cześć {name}", "Hi {name}"))], repository);
        translations.synchronize().await.unwrap();

        translations
            .customize("greeting", Language::Pl, "Witaj {name}")
            .await
            .unwrap();
        translations.synchronize().await.unwrap();
        assert_eq!(
            translations.catalogue(Language::Pl).await.unwrap()["greeting"],
            "Witaj {name}"
        );

        translations.reset("greeting", Language::Pl).await.unwrap();
        assert_eq!(
            translations.catalogue(Language::Pl).await.unwrap()["greeting"],
            "Cześć {name}"
        );
    }

    #[tokio::test]
    async fn a_text_a_language_lacks_is_left_out_of_its_catalogue_and_found_by_the_list() {
        let defaults = [("both", text("Oba", "Both")), ("one", text("", "One"))];
        let translations = service(&defaults, InMemoryTranslations::default());
        translations.synchronize().await.unwrap();

        assert_eq!(translations.catalogue(Language::Pl).await.unwrap().len(), 1);
        assert_eq!(translations.catalogue(Language::En).await.unwrap().len(), 2);
        let missing = translations.list("", Some(TranslationStatus::Missing)).await.unwrap();
        assert_eq!(
            missing.iter().map(|found| found.key.as_str()).collect::<Vec<_>>(),
            ["one"]
        );
    }

    #[tokio::test]
    async fn unknown_key_is_not_found() {
        let translations = service(&[], InMemoryTranslations::default());

        assert_eq!(
            translations.customize("missing", Language::Pl, "a").await,
            Err(TranslationsError::NotFound)
        );
    }
}
