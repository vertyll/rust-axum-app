use std::fmt;
use std::str::FromStr;

use super::error::TranslationsError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Language {
    Pl,
    En,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::Pl, Language::En];

    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Language::Pl => "pl",
            Language::En => "en",
        }
    }

    /// The forms a counted noun takes, as the plural rules of the Unicode
    /// CLDR name them.
    #[must_use]
    pub fn plural_forms(self) -> &'static [&'static str] {
        match self {
            Language::Pl => &["one", "few", "many", "other"],
            Language::En => &["one", "other"],
        }
    }

    /// The forms an ordinal number takes, such as 1st, 2nd and 3rd.
    #[must_use]
    pub fn ordinal_forms(self) -> &'static [&'static str] {
        match self {
            Language::Pl => &["other"],
            Language::En => &["one", "two", "few", "other"],
        }
    }
}

impl FromStr for Language {
    type Err = TranslationsError;

    fn from_str(code: &str) -> Result<Self, Self::Err> {
        Language::ALL
            .into_iter()
            .find(|language| language.code() == code)
            .ok_or(TranslationsError::UnknownLanguage)
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[cfg(test)]
mod tests {
    use super::Language;
    use crate::translations::domain::TranslationsError;

    #[test]
    fn parses_exact_codes_only() {
        assert_eq!("pl".parse::<Language>(), Ok(Language::Pl));
        assert_eq!("en".parse::<Language>(), Ok(Language::En));
        assert_eq!("PL".parse::<Language>(), Err(TranslationsError::UnknownLanguage));
    }
}
