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
}
