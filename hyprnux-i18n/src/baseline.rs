//! A `locale.conf` read as an environment: the next-login baseline the
//! `"auto"` language and region follow (never the process environment).
//!
//! The values are **not validated**: they are whatever the file says
//! (quotes removed), and only ever reach [`crate::locale`]'s tag parser
//! inside this crate. A caller that writes one anywhere checks it first.

use std::collections::BTreeMap;

/// The variables a `locale.conf` may carry (and `locale.lua`, the
/// hyprnux-config contract): `LC_ALL` is not one of them, so a baseline
/// never has it.
pub const LOCALE_CONF_KEYS: [&str; 14] = [
    "LANG",
    "LANGUAGE",
    "LC_ADDRESS",
    "LC_COLLATE",
    "LC_CTYPE",
    "LC_IDENTIFICATION",
    "LC_MEASUREMENT",
    "LC_MESSAGES",
    "LC_MONETARY",
    "LC_NAME",
    "LC_NUMERIC",
    "LC_PAPER",
    "LC_TELEPHONE",
    "LC_TIME",
];

/// The env a `locale.conf` sets: only the keys the account file may carry
/// ([`LOCALE_CONF_KEYS`]), values with the quotes removed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Baseline(BTreeMap<String, String>);

impl Baseline {
    /// `KEY=VALUE` lines, `#` comments, optional single/double quotes.
    pub fn parse(text: &str) -> Self {
        let mut vars = BTreeMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = unquote(value.trim());
            if LOCALE_CONF_KEYS.contains(&key) && !value.is_empty() {
                vars.insert(key.to_string(), value.to_string());
            }
        }
        Self(vars)
    }

    /// `true` when the file sets none of the accepted variables.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    /// The locale messages are shown in: `LC_MESSAGES`, else `LANG`.
    pub fn message_locale(&self) -> Option<&str> {
        self.get("LC_MESSAGES").or_else(|| self.get("LANG"))
    }

    /// The first locale of `LANGUAGE`, else [`Self::message_locale`]: the
    /// baseline's message language, for display.
    pub fn language_locale(&self) -> Option<&str> {
        self.get("LANGUAGE")
            .and_then(|list| list.split(':').find(|item| !item.is_empty()))
            .or_else(|| self.message_locale())
    }

    /// The locale formats follow: `LC_NUMERIC`, `LC_TIME`, else `LANG`.
    pub fn region_locale(&self) -> Option<&str> {
        self.get("LC_NUMERIC")
            .or_else(|| self.get("LC_TIME"))
            .or_else(|| self.get("LANG"))
    }
}

fn unquote(value: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = value
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
        {
            return inner;
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_parses_quotes_comments_and_ignores_other_keys() {
        let baseline = Baseline::parse(
            "# hi\nLANG=\"fr_FR.UTF-8\"\nLC_MESSAGES='en_US.UTF-8'\nPATH=/x\nLC_ALL=C\nLANGUAGE=\n",
        );
        assert_eq!(baseline.get("LANG"), Some("fr_FR.UTF-8"));
        assert_eq!(baseline.get("LC_MESSAGES"), Some("en_US.UTF-8"));
        assert_eq!(baseline.get("PATH"), None);
        assert_eq!(baseline.get("LC_ALL"), None);
        assert_eq!(baseline.message_locale(), Some("en_US.UTF-8"));
        assert_eq!(baseline.region_locale(), Some("fr_FR.UTF-8"));
        assert_eq!(baseline.language_locale(), Some("en_US.UTF-8"));
    }

    #[test]
    fn language_wins_over_lc_messages_in_the_display_language() {
        let baseline = Baseline::parse("LANG=fr_FR.UTF-8\nLANGUAGE=de_DE:en\n");
        assert_eq!(baseline.language_locale(), Some("de_DE"));
    }
}
