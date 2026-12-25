use super::TranslationRecord;
use crate::translations::domain::{Language, Translation, TranslationRepository, TranslationsError};

#[derive(Clone)]
pub struct ToastyTranslationRepository {
    db: toasty::Db,
}

impl ToastyTranslationRepository {
    #[must_use]
    pub fn new(db: toasty::Db) -> Self {
        Self { db }
    }
}

impl TranslationRepository for ToastyTranslationRepository {
    async fn find_all(&self) -> Result<Vec<Translation>, TranslationsError> {
        let mut db = self.db.clone();

        let records = TranslationRecord::all().exec(&mut db).await.map_err(persistence)?;

        Ok(records.iter().map(TranslationRecord::to_domain).collect())
    }

    async fn find(&self, key: &str) -> Result<Option<Translation>, TranslationsError> {
        let mut db = self.db.clone();

        let record = TranslationRecord::filter_by_message_key(key)
            .first()
            .exec(&mut db)
            .await
            .map_err(persistence)?;

        Ok(record.as_ref().map(TranslationRecord::to_domain))
    }

    async fn create(&self, translation: &Translation) -> Result<(), TranslationsError> {
        let mut db = self.db.clone();

        toasty::create!(TranslationRecord {
            message_key: translation.key.clone(),
            message_pl: translation.message.pl.clone(),
            message_en: translation.message.en.clone(),
            default_pl: translation.default.pl.clone(),
            default_en: translation.default.en.clone(),
            overridden_default_pl: translation.overridden_defaults.get(&Language::Pl).cloned(),
            overridden_default_en: translation.overridden_defaults.get(&Language::En).cloned(),
        })
        .exec(&mut db)
        .await
        .map_err(persistence)?;

        Ok(())
    }

    async fn update(&self, translation: &Translation) -> Result<(), TranslationsError> {
        let mut db = self.db.clone();

        toasty::update!(TranslationRecord::filter_by_message_key(translation.key.clone()) {
            message_pl: translation.message.pl.clone(),
            message_en: translation.message.en.clone(),
            default_pl: translation.default.pl.clone(),
            default_en: translation.default.en.clone(),
            overridden_default_pl: translation.overridden_defaults.get(&Language::Pl).cloned(),
            overridden_default_en: translation.overridden_defaults.get(&Language::En).cloned(),
        })
        .exec(&mut db)
        .await
        .map_err(persistence)?;

        Ok(())
    }

    async fn update_all(&self, translations: &[Translation]) -> Result<(), TranslationsError> {
        let mut db = self.db.clone();
        let mut tx = db.transaction().await.map_err(persistence)?;

        for translation in translations {
            toasty::update!(TranslationRecord::filter_by_message_key(translation.key.clone()) {
                message_pl: translation.message.pl.clone(),
                message_en: translation.message.en.clone(),
                default_pl: translation.default.pl.clone(),
                default_en: translation.default.en.clone(),
                overridden_default_pl: translation.overridden_defaults.get(&Language::Pl).cloned(),
                overridden_default_en: translation.overridden_defaults.get(&Language::En).cloned(),
            })
            .exec(&mut tx)
            .await
            .map_err(persistence)?;
        }

        tx.commit().await.map_err(persistence)
    }

    async fn delete(&self, key: &str) -> Result<(), TranslationsError> {
        let mut db = self.db.clone();

        TranslationRecord::filter_by_message_key(key)
            .delete()
            .exec(&mut db)
            .await
            .map_err(persistence)?;

        Ok(())
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "passed to `map_err`, which hands over the error it maps"
)]
fn persistence(err: toasty::Error) -> TranslationsError {
    TranslationsError::PersistenceFailure(err.to_string())
}
