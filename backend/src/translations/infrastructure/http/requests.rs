use serde::Deserialize;
use utoipa::ToSchema;
use validator::Validate;

use crate::translations::domain::TranslationStatus;

#[derive(Debug, Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct TranslationRequest {
    #[validate(length(max = 2000, message = "translations.validators.message.length"))]
    pub text: String,
}

#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatusFilter {
    Missing,
    Overridden,
    Outdated,
}

impl From<StatusFilter> for TranslationStatus {
    fn from(filter: StatusFilter) -> Self {
        match filter {
            StatusFilter::Missing => Self::Missing,
            StatusFilter::Overridden => Self::Overridden,
            StatusFilter::Outdated => Self::Outdated,
        }
    }
}

#[cfg(test)]
mod tests {
    use validator::Validate;

    use super::TranslationRequest;

    #[test]
    fn a_text_longer_than_the_limit_is_refused() {
        let request = TranslationRequest { text: "a".repeat(2001) };

        assert!(request.validate().is_err());
    }
}
