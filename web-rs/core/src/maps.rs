//! Battleground reference data (`GET /api/dim/maps`), shared by the app and the OBS bundles.

use std::collections::HashMap;

use serde::Deserialize;

/// One battleground of the reference data (`GET /api/dim/maps`, keyed by its English name).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct DimMap {
    pub slug: Option<String>,
    #[serde(rename = "displayName")]
    pub display_name: Option<String>,
}

impl DimMap {
    /// Validated image slug (plain file-stem characters only, never path traversal).
    pub fn safe_slug(&self) -> Option<&str> {
        self.slug.as_deref().filter(|s| {
            !s.is_empty()
                && *s != "."
                && *s != ".."
                && s.bytes().all(|b| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || matches!(b, b'-' | b'_' | b'.' | b'(' | b')')
                })
        })
    }
}

/// Battleground labels indexed by English map name (`matches.map`, cast pools, the draft `map`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapLabels(HashMap<String, DimMap>);

impl MapLabels {
    pub fn new(map: HashMap<String, DimMap>) -> Self {
        Self(map)
    }

    /// Localized battleground name, falling back to the English key when absent or empty.
    pub fn label(&self, map: &str) -> String {
        self.0
            .get(map)
            .and_then(|d| d.display_name.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or(map)
            .to_string()
    }

    /// Validated image slug for `map`, if present in refdata.
    pub fn slug(&self, map: &str) -> Option<&str> {
        self.0.get(map).and_then(DimMap::safe_slug)
    }
}

/// Resolves text typed into a `(key, label)` typeahead back to its English key.
/// Matches an exact label or key first (then case-insensitively), passing partial text through unchanged.
pub fn resolve_option_key(typed: &str, options: &[(String, String)]) -> String {
    if typed.is_empty() {
        return String::new();
    }
    if let Some((k, _)) = options.iter().find(|(k, l)| l == typed || k == typed) {
        return k.clone();
    }
    let low = typed.to_lowercase();
    if let Some((k, _)) = options
        .iter()
        .find(|(k, l)| l.to_lowercase() == low || k.to_lowercase() == low)
    {
        return k.clone();
    }
    typed.to_string()
}

/// Localized label to display in a `(key, label)` typeahead for the stored English key.
pub fn display_option_label(key: &str, options: &[(String, String)]) -> String {
    if key.is_empty() {
        return String::new();
    }
    options
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, l)| l.clone())
        .unwrap_or_else(|| key.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_labels_fall_back_to_key() {
        let empty = MapLabels::default();
        assert_eq!(empty.label("Sky Temple"), "Sky Temple");

        let raw = r#"{
            "Alterac Pass": {"slug": "alterac-pass", "displayName": "La passe d’Alterac"},
            "Sky Temple": {"slug": "sky-temple", "displayName": ""},
            "Cursed Hollow": {"slug": "cursed-hollow"}
        }"#;
        let parsed: HashMap<String, DimMap> = serde_json::from_str(raw).unwrap();
        let labels = MapLabels::new(parsed);
        assert_eq!(labels.label("Alterac Pass"), "La passe d’Alterac");
        assert_eq!(labels.label("Sky Temple"), "Sky Temple");
        assert_eq!(labels.label("Cursed Hollow"), "Cursed Hollow");
        assert_eq!(labels.label("Braxis Holdout"), "Braxis Holdout");
    }

    #[test]
    fn dim_map_slug_rejects_traversal() {
        for bad in ["", ".", "..", "../etc/passwd", "a/b", "a\\b", "Upper"] {
            let d = DimMap {
                slug: Some(bad.into()),
                display_name: None,
            };
            assert_eq!(d.safe_slug(), None, "rejected {bad}");
        }
        let ok = DimMap {
            slug: Some("alterac-pass".into()),
            display_name: None,
        };
        assert_eq!(ok.safe_slug(), Some("alterac-pass"));
    }

    #[test]
    fn option_helpers_round_trip_localized_label_and_english_key() {
        let opts = vec![
            (
                "The Lost Vikings".to_string(),
                "Les Vikings perdus".to_string(),
            ),
            ("Cursed Hollow".to_string(), "Val Maudit".to_string()),
        ];
        assert_eq!(resolve_option_key("", &opts), "");
        assert_eq!(
            resolve_option_key("Les Vikings perdus", &opts),
            "The Lost Vikings"
        );
        assert_eq!(resolve_option_key("val maudit", &opts), "Cursed Hollow");
        assert_eq!(
            resolve_option_key("the lost vikings", &opts),
            "The Lost Vikings"
        );
        assert_eq!(resolve_option_key("Les Vik", &opts), "Les Vik");

        assert_eq!(display_option_label("", &opts), "");
        assert_eq!(
            display_option_label("The Lost Vikings", &opts),
            "Les Vikings perdus"
        );
        assert_eq!(display_option_label("Les Vik", &opts), "Les Vik");
    }
}
