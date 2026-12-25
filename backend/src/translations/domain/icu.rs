//! ICU `MessageFormat` syntax checks. Messages are rendered by clients; the
//! server only makes sure an edited message parses and asks for no argument
//! the code never supplies.

use std::collections::BTreeSet;

use formatjs_icu_messageformat_parser::types::{PluralType, ValidPluralRule};
use formatjs_icu_messageformat_parser::{
    ArgumentKind, MessageFormatElement, Parser, ParserOptions, PluralElement, message_arguments,
};

use super::language::Language;

/// The argument names `message` refers to, or `None` when it does not parse.
#[must_use]
pub fn placeholders(message: &str) -> Option<BTreeSet<String>> {
    let names = message_arguments(&parse(message)?)
        .into_iter()
        .filter(|(_, kinds)| kinds.iter().any(|kind| *kind != ArgumentKind::Tag))
        .map(|(name, _)| name)
        .collect();
    Some(names)
}

/// The forms a plural of `message` must have, when it has others, such as
/// `few` without `many` in Polish. A plural of `other` alone is right too: its
/// wording does not depend on the number.
#[must_use]
pub fn required_plural_forms(message: &str, language: Language) -> Option<&'static [&'static str]> {
    incomplete_plural(&parse(message)?, language)
}

fn parse(message: &str) -> Option<Vec<MessageFormatElement>> {
    let options = ParserOptions {
        requires_other_clause: true,
        ..ParserOptions::default()
    };
    Parser::new(message, options).parse().ok()
}

fn incomplete_plural(elements: &[MessageFormatElement], language: Language) -> Option<&'static [&'static str]> {
    elements.iter().find_map(|element| match element {
        MessageFormatElement::Plural(plural) => {
            let required = match plural.plural_type {
                PluralType::Cardinal => language.plural_forms(),
                PluralType::Ordinal => language.ordinal_forms(),
            };
            if has_forms(plural, required) || has_forms(plural, &["other"]) {
                plural
                    .options
                    .values()
                    .find_map(|option| incomplete_plural(&option.value, language))
            } else {
                Some(required)
            }
        }
        MessageFormatElement::Select(select) => select
            .options
            .values()
            .find_map(|option| incomplete_plural(&option.value, language)),
        MessageFormatElement::Tag(tag) => incomplete_plural(&tag.children, language),
        _ => None,
    })
}

/// Whether the plural has exactly these forms, whatever exact numbers, such as
/// `=0`, it has beside them.
fn has_forms(plural: &PluralElement, forms: &[&str]) -> bool {
    let used: BTreeSet<&str> = plural
        .options
        .keys()
        .map(ValidPluralRule::as_str)
        .filter(|form| !form.starts_with('='))
        .collect();
    used == forms.iter().copied().collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{placeholders, required_plural_forms};
    use crate::translations::domain::Language;

    fn names(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn collects_arguments_including_nested_plural_branches() {
        let message = "{min, plural, one {# znak} few {# znaki} many {# znaków} other {# znaku}} dla {name}";

        assert_eq!(placeholders(message), Some(names(&["min", "name"])));
        assert_eq!(placeholders("Plain text"), Some(names(&[])));
    }

    #[test]
    fn asks_for_every_plural_form_of_the_language_or_for_other_alone() {
        let polish: Option<&[&str]> = Some(&["one", "few", "many", "other"]);
        let english: Option<&[&str]> = Some(&["one", "other"]);
        let half_inflected = "{count, plural, one {#} other {#}}";

        assert_eq!(required_plural_forms(half_inflected, Language::Pl), polish);
        assert_eq!(required_plural_forms(half_inflected, Language::En), None);
        assert_eq!(
            required_plural_forms(&format!("{{sex, select, other {{{half_inflected}}}}}"), Language::Pl),
            polish
        );
        assert_eq!(
            required_plural_forms("{count, plural, one {#} fwe {#} other {#}}", Language::En),
            english
        );
        assert_eq!(
            required_plural_forms("{count, plural, =0 {none} other {(#)}}", Language::Pl),
            None
        );
    }

    #[test]
    fn rejects_broken_syntax_and_plural_without_other() {
        assert_eq!(placeholders("{min, plural, one {# znak}"), None);
        assert_eq!(placeholders("{min, plural, one {# znak}}"), None);
    }
}
