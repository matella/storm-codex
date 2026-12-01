//! Runtime message catalogs.
//!
//! English is compiled in (`include_str!`) and is the always-present fallback, so the app renders with no
//! network. Another language is a JSON catalog fetched at startup and installed with [`set_active`]; a
//! language change reloads the page, which is why [`t`] returns a plain `String` with no reactive context.
//! Lookup order is active catalog, then English, then the key itself.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

/// A supported UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    Fr,
}

/// The locales a release build ships.
pub const RELEASE_LOCALES: &[Locale] = &[Locale::En, Locale::Fr];

impl Locale {
    /// Short code, also the catalog file stem (`"en"`, `"fr"`).
    pub fn code(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Fr => "fr",
        }
    }

    /// BCP 47 tag used for number and date formatting.
    pub fn bcp47(self) -> &'static str {
        match self {
            Locale::En => "en-GB",
            Locale::Fr => "fr-FR",
        }
    }
}

/// Why a catalog could not be loaded.
#[derive(Debug, PartialEq, Eq)]
pub enum CatalogError {
    /// The text is not valid JSON.
    Json(String),
    /// The JSON is valid but is not a flat object of string values.
    Shape(String),
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CatalogError::Json(e) => write!(f, "catalog is not valid JSON: {e}"),
            CatalogError::Shape(e) => write!(f, "catalog has the wrong shape: {e}"),
        }
    }
}

impl std::error::Error for CatalogError {}

/// A flat key to message map for one locale.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    messages: HashMap<String, String>,
}

impl Catalog {
    /// Parses a flat JSON object whose values are all strings.
    pub fn from_json(s: &str) -> Result<Catalog, CatalogError> {
        let value: serde_json::Value =
            serde_json::from_str(s).map_err(|e| CatalogError::Json(e.to_string()))?;
        let serde_json::Value::Object(map) = value else {
            return Err(CatalogError::Shape("top level is not an object".into()));
        };
        let mut messages = HashMap::with_capacity(map.len());
        for (key, v) in map {
            match v {
                serde_json::Value::String(text) => {
                    messages.insert(key, text);
                }
                _ => return Err(CatalogError::Shape(format!("value of `{key}` is not a string"))),
            }
        }
        Ok(Catalog { messages })
    }

    /// The translation for `key`. An empty string counts as missing.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.messages.get(key).map(String::as_str).filter(|v| !v.is_empty())
    }
}

fn english_catalog() -> &'static Catalog {
    static EN: OnceLock<Catalog> = OnceLock::new();
    EN.get_or_init(|| {
        // The bundled file is validated by the unit tests; an invalid one degrades to keys rendering as themselves.
        Catalog::from_json(include_str!("../i18n/en.json")).unwrap_or_default()
    })
}

/// The English text for `key`, or the key itself when English lacks it.
fn english(key: &str) -> &str {
    english_catalog().get(key).unwrap_or(key)
}

struct Active {
    locale: Locale,
    catalog: Option<Catalog>,
}

thread_local! {
    // wasm is single-threaded, so a thread-local cell is the whole story.
    static ACTIVE: RefCell<Active> = const { RefCell::new(Active { locale: Locale::En, catalog: None }) };
}

/// Installs the active locale and its catalog (`None` means English only).
pub fn set_active(locale: Locale, catalog: Option<Catalog>) {
    ACTIVE.with(|a| *a.borrow_mut() = Active { locale, catalog });
}

/// The active locale.
pub fn active() -> Locale {
    ACTIVE.with(|a| a.borrow().locale)
}

/// Translates `key`: active catalog, then English, then the key itself.
pub fn t(key: &str) -> String {
    ACTIVE.with(|a| {
        let a = a.borrow();
        a.catalog
            .as_ref()
            .and_then(|c| c.get(key))
            .unwrap_or_else(|| english(key))
            .to_string()
    })
}

/// Like [`t`], then replaces each `{name}` with the matching argument's value. Unmatched placeholders
/// stay as written; values are copied verbatim and never rescanned for further placeholders.
pub fn t_args(key: &str, args: &[(&str, &str)]) -> String {
    let template = t(key);
    let mut out = String::with_capacity(template.len());
    let mut rest = template.as_str();
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let hit = after.find('}').and_then(|close| {
            let name = &after[..close];
            args.iter().find(|(n, _)| *n == name).map(|(_, v)| (close, *v))
        });
        match hit {
            Some((close, value)) => {
                out.push_str(value);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// CLDR plural category for `n`: `"one"` or `"other"`. French treats 0 as singular, English does not.
pub fn plural(n: i64, locale: Locale) -> &'static str {
    let one = match locale {
        Locale::En => n == 1,
        Locale::Fr => n == 0 || n == 1,
    };
    if one {
        "one"
    } else {
        "other"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_english_per_key() {
        set_active(Locale::Fr, Some(Catalog::from_json(r#"{"a":"Aa"}"#).unwrap()));
        assert_eq!(t("a"), "Aa");
        assert_eq!(t("nav.live"), english("nav.live")); // present in en.json, absent from fr
    }

    #[test]
    fn empty_translation_counts_as_missing() {
        set_active(Locale::Fr, Some(Catalog::from_json(r#"{"nav.live":""}"#).unwrap()));
        assert_eq!(t("nav.live"), english("nav.live"));
    }

    #[test]
    fn unknown_key_renders_the_key_itself() {
        assert_eq!(t("no.such.key"), "no.such.key");
    }

    #[test]
    fn substitutes_named_placeholders() {
        assert_eq!(
            t_args("matches.other", &[("count", "12"), ("map", "Braxis")]),
            "12 matches on Braxis"
        );
    }

    #[test]
    fn missing_arg_leaves_the_placeholder_and_keeps_surrounding_text() {
        assert_eq!(t_args("matches.other", &[("count", "12")]), "12 matches on {map}");
    }

    #[test]
    fn extra_args_are_ignored_and_values_are_not_rescanned() {
        assert_eq!(
            t_args("matches.other", &[("count", "{map}"), ("map", "Braxis"), ("zz", "x")]),
            "{map} matches on Braxis"
        );
    }

    #[test]
    fn french_plural_puts_zero_and_one_in_one() {
        for (n, want) in [(0, "one"), (1, "one"), (2, "other")] {
            assert_eq!(plural(n, Locale::Fr), want);
        }
    }

    #[test]
    fn english_plural_puts_zero_in_other() {
        for (n, want) in [(0, "other"), (1, "one"), (2, "other")] {
            assert_eq!(plural(n, Locale::En), want);
        }
    }

    #[test]
    fn malformed_catalog_json_is_an_error_not_a_panic() {
        assert!(Catalog::from_json("{").is_err());
        assert!(Catalog::from_json("[]").is_err()); // not an object
        assert!(Catalog::from_json(r#"{"a":1}"#).is_err()); // value not a string
    }

    #[test]
    fn bundled_english_catalog_parses_and_has_the_pinned_keys() {
        assert!(Catalog::from_json(include_str!("../i18n/en.json")).is_ok());
        assert_eq!(english("matches.one"), "{count} match on {map}");
        assert_eq!(english("error.generic"), "Something went wrong ({code})");
        assert_eq!(english("lang.fr"), "Français");
    }
}
