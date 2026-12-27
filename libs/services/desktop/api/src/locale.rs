//! Message locale used to pick localized `Name[de]`-style keys.

use std::env;

/// A message locale such as `de_DE.UTF-8@euro`; encoding is ignored.
///
/// ```text
/// use stilra_desktop_api::Locale;
///
/// let locale = Locale::parse("sr_RS.UTF-8@latin");
///
/// assert_eq!(
///     locale.candidates(),
///     ["sr_RS@latin", "sr_RS", "sr@latin", "sr"]
/// );
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Locale {
    language: String,
    country: Option<String>,
    modifier: Option<String>,
}

impl Locale {
    /// First non-empty of `LC_ALL`, `LC_MESSAGES`, `LANG`; neutral when none is set.
    pub fn from_env() -> Self {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|name| env::var(name).ok())
            .find(|value| !value.is_empty())
            .map(|value| Self::parse(&value))
            .unwrap_or_default()
    }

    /// Parses `lang[_COUNTRY][.ENCODING][@MODIFIER]`. `C` and `POSIX` give the neutral locale.
    pub fn parse(tag: &str) -> Self {
        let (rest, modifier) = match tag.split_once('@') {
            Some((rest, modifier)) => (rest, Some(modifier.to_owned())),
            None => (tag, None),
        };

        let without_encoding = rest.split('.').next().unwrap_or_default();

        let (language, country) = match without_encoding.split_once('_') {
            Some((language, country)) => (language, Some(country.to_owned())),
            None => (without_encoding, None),
        };

        if matches!(language, "C" | "POSIX") {
            return Self::default();
        }

        Self {
            language: language.to_owned(),
            country,
            modifier,
        }
    }

    /// Key-file tags to try, best first: `lang_COUNTRY@MODIFIER`, `lang_COUNTRY`,
    /// `lang@MODIFIER`, `lang`.
    pub fn candidates(&self) -> Vec<String> {
        if self.language.is_empty() {
            return Vec::new();
        }

        let mut tags = Vec::new();
        let modifier = self.modifier.as_deref();

        if let Some(country) = &self.country {
            let base = format!("{}_{country}", self.language);

            if let Some(modifier) = modifier {
                tags.push(format!("{base}@{modifier}"));
            }

            tags.push(base);
        }

        if let Some(modifier) = modifier {
            tags.push(format!("{}@{modifier}", self.language));
        }

        tags.push(self.language.clone());

        tags
    }
}
