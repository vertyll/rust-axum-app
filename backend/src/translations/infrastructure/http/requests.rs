use serde::Deserialize;
use validator::Validate;

use crate::translations::domain::LocalizedText;

#[derive(Debug, Deserialize, Validate)]
pub struct TranslationRequest {
    #[validate(length(max = 2000, message = "translations.validators.message.length"))]
    pub pl: String,
    #[validate(length(max = 2000, message = "translations.validators.message.length"))]
    pub en: String,
}

impl TranslationRequest {
    #[must_use]
    pub fn into_text(self) -> LocalizedText {
        LocalizedText {
            pl: self.pl,
            en: self.en,
        }
    }
}

#[cfg(test)]
mod tests {
    use validator::Validate;

    use super::TranslationRequest;

    #[test]
    fn a_text_longer_than_the_limit_is_refused() {
        let request = TranslationRequest {
            pl: "a".repeat(2001),
            en: "ok".to_string(),
        };

        assert!(request.validate().is_err());
    }
}
