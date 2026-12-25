use jiff::Timestamp;

use crate::translations::domain::{Language, LocalizedText, Translation};

#[derive(Debug, toasty::Model)]
#[table = "translation"]
pub struct TranslationRecord {
    #[key]
    #[auto]
    pub id: i64,
    #[unique]
    pub message_key: String,
    pub message_pl: String,
    pub message_en: String,
    pub default_pl: String,
    pub default_en: String,
    pub overridden_default_pl: Option<String>,
    pub overridden_default_en: Option<String>,
    #[auto]
    pub created_at: Timestamp,
    #[auto]
    pub updated_at: Timestamp,
}

impl TranslationRecord {
    #[must_use]
    pub fn to_domain(&self) -> Translation {
        Translation {
            key: self.message_key.clone(),
            message: LocalizedText {
                pl: self.message_pl.clone(),
                en: self.message_en.clone(),
            },
            default: LocalizedText {
                pl: self.default_pl.clone(),
                en: self.default_en.clone(),
            },
            overridden_defaults: [
                (Language::Pl, &self.overridden_default_pl),
                (Language::En, &self.overridden_default_en),
            ]
            .into_iter()
            .filter_map(|(language, default)| Some((language, default.clone()?)))
            .collect(),
            updated_at: self.updated_at,
        }
    }
}
