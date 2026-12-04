//! CLDR plural categories, from ICU4X's compiled plural rules.

use icu_locale::Locale;
use icu_plurals::{PluralCategory, PluralRules};

use crate::locale::plural_locale;

/// The CLDR plural categories, as used in key suffixes.
pub const PLURAL_CATEGORIES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

/// The suffix of a CLDR plural category (`one`, `many`…).
pub fn category_name(category: PluralCategory) -> &'static str {
    match category {
        PluralCategory::Zero => "zero",
        PluralCategory::One => "one",
        PluralCategory::Two => "two",
        PluralCategory::Few => "few",
        PluralCategory::Many => "many",
        PluralCategory::Other => "other",
    }
}

/// The plural categories `locale` distinguishes (`fr`: one, many, other;
/// `pl`: one, few, many, other), cardinal or ordinal. Looked up under
/// [`plural_locale`] (script/region stripped, deprecated aliases
/// canonicalized), so `sr-Latn` gets `sr`'s categories rather than always
/// falling back to `other`. A language ICU4X's compiled data doesn't ship
/// at all still falls back to `["other"]` — a known gap (see
/// `packages/hyprnux-settings/docs/internals/known-gaps.md`).
pub fn plural_categories(locale: &Locale, ordinal: bool) -> Vec<&'static str> {
    let locale = plural_locale(locale);
    let rules = if ordinal {
        PluralRules::try_new_ordinal((&locale).into())
    } else {
        PluralRules::try_new_cardinal((&locale).into())
    };
    match rules {
        Ok(rules) => rules.categories().map(category_name).collect(),
        Err(_) => vec!["other"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::parse_tag;

    #[test]
    fn plural_categories_come_from_cldr() {
        let tag = |t: &str| parse_tag(t).unwrap();
        assert_eq!(plural_categories(&tag("en"), false), ["one", "other"]);
        assert_eq!(
            plural_categories(&tag("fr"), false),
            ["one", "many", "other"]
        );
        assert_eq!(
            plural_categories(&tag("pl"), false),
            ["one", "few", "many", "other"]
        );
        assert_eq!(
            plural_categories(&tag("en"), true),
            ["one", "two", "few", "other"]
        );
    }
}
