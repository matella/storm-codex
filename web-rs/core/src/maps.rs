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
    #[must_use]
    pub fn map_from_json(v: &serde_json::Value) -> HashMap<String, DimMap> {
        let mut out = HashMap::new();
        if let Some(obj) = v.as_object() {
            for (k, val) in obj {
                let s = |key: &str| {
                    val.get(key)
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                };
                out.insert(
                    k.clone(),
                    DimMap {
                        // i18n-ignore
                        slug: s("slug"),
                        // i18n-ignore
                        display_name: s("displayName"),
                    },
                );
            }
        }
        out
    }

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

/// One point from `GET /api/maps/{map}/deaths` (already divided by 4096 into map tile coords).
#[derive(Clone, Debug, PartialEq)]
pub struct MapDeathPoint {
    pub x: f64,
    pub y: f64,
    pub team: i64,
    pub hero: String,
    pub time_s: f64,
    /// Optional cluster weight emitted when raw deaths exceed the server bucketing threshold.
    pub weight: Option<u32>,
}

/// Smoothly scaled SVG circle radius (in `0..100` viewBox units) for a single death or weighted cluster.
#[must_use]
pub fn death_cluster_radius(weight: Option<u32>) -> f64 {
    match weight {
        Some(w) if w > 1 => (3.0 + (f64::from(w)).ln() * 2.0).min(10.0) / 3.0,
        _ => 1.1,
    }
}

/// Response of `GET /api/maps/{map}/deaths`, decoded from `serde_json::Value` to avoid
/// generating extra `serde::Deserialize` code in the WASM bundle.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapDeaths {
    pub map: String,
    pub matches: usize,
    pub total_deaths: i64,
    pub bounds: crate::matchdetail::DeathBounds,
    pub points: Vec<MapDeathPoint>,
}

impl MapDeaths {
    #[must_use]
    pub fn from_json(v: &serde_json::Value) -> MapDeaths {
        // i18n-ignore
        let b = v.get("bounds");
        let num = |obj: Option<&serde_json::Value>, key: &str| {
            obj.and_then(|o| o.get(key))
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0)
        };
        let points = v
            // i18n-ignore
            .get("points")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| {
                        // i18n-ignore
                        let x = p.get("x")?.as_f64()?;
                        // i18n-ignore
                        let y = p.get("y")?.as_f64()?;
                        Some(MapDeathPoint {
                            x,
                            y,
                            team: p
                                // i18n-ignore
                                .get("team")
                                .and_then(serde_json::Value::as_i64)
                                .unwrap_or(0),
                            hero: p
                                // i18n-ignore
                                .get("hero")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            time_s: p
                                // i18n-ignore
                                .get("time_s")
                                .and_then(serde_json::Value::as_f64)
                                .unwrap_or(0.0),
                            weight: p
                                // i18n-ignore
                                .get("weight")
                                .and_then(serde_json::Value::as_u64)
                                .and_then(|n| u32::try_from(n).ok()),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        MapDeaths {
            map: v
                // i18n-ignore
                .get("map")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string(),
            matches: v
                // i18n-ignore
                .get("matches")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as usize,
            total_deaths: v
                // i18n-ignore
                .get("total_deaths")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
            bounds: crate::matchdetail::DeathBounds {
                // i18n-ignore
                min_x: num(b, "min_x"),
                // i18n-ignore
                max_x: num(b, "max_x"),
                // i18n-ignore
                min_y: num(b, "min_y"),
                // i18n-ignore
                max_y: num(b, "max_y"),
            },
            points,
        }
    }
}

/// Builds the list of selectable battlegrounds from played maps followed by the curated pool,
/// deduplicated while preserving order.
pub fn heatmap_map_options(played: &[String], curated: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for m in played {
        if !m.is_empty() && !out.iter().any(|x| x == m) {
            out.push(m.clone());
        }
    }
    for m in curated {
        if !out.iter().any(|x| x == m) {
            out.push((*m).to_string());
        }
    }
    out
}

/// Query string for `GET /api/maps/{map}/deaths`, appending optional `hero` and `mine` flags
/// onto an existing `agg_params` query string.
pub fn deaths_query(agg_qs: &str, hero: &str, mine: bool) -> String {
    let mut parts: Vec<String> = agg_qs
        .split('&')
        // i18n-ignore
        .filter(|p| !(p.is_empty() || (mine && p.starts_with("mine="))))
        .map(str::to_string)
        .collect();
    if mine {
        // i18n-ignore
        parts.push("mine=true".into());
    }
    if !hero.is_empty() {
        // i18n-ignore
        parts.push(format!("hero={}", crate::aggregates::form_encode(hero)));
    }
    parts.join("&")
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

    #[test]
    fn map_deaths_decodes_value_and_builds_query() {
        let raw = serde_json::json!({
            "map": "Cursed Hollow",
            "matches": 12,
            "total_deaths": 98,
            "bounds": {"min_x": 10.5, "max_x": 200.5, "min_y": 20.0, "max_y": 180.0},
            "points": [
                {"x": 100.0, "y": 90.0, "team": 0, "hero": "Jaina", "time_s": 145.2},
                {"x": 120.0, "y": 80.0, "team": 1, "hero": "Muradin", "time_s": 210.0, "weight": 7}
            ]
        });
        let parsed = MapDeaths::from_json(&raw);
        assert_eq!(parsed.map, "Cursed Hollow");
        assert_eq!(parsed.matches, 12);
        assert_eq!(parsed.total_deaths, 98);
        assert_eq!(parsed.bounds.min_x, 10.5);
        assert_eq!(parsed.points.len(), 2);
        assert_eq!(parsed.points[0].hero, "Jaina");
        assert_eq!(parsed.points[0].weight, None);
        assert_eq!(parsed.points[1].weight, Some(7));
        assert!((death_cluster_radius(None) - 1.1).abs() < 1e-6);
        assert!((death_cluster_radius(Some(1)) - 1.1).abs() < 1e-6);
        assert!(death_cluster_radius(Some(7)) > 1.1 && death_cluster_radius(Some(7)) < 3.4);
        assert!((death_cluster_radius(Some(1000)) - (10.0 / 3.0)).abs() < 1e-6);

        let opts = heatmap_map_options(
            &["Sky Temple".into(), "Lost Cavern".into()],
            &["Sky Temple", "Cursed Hollow"],
        );
        assert_eq!(opts, vec!["Sky Temple", "Lost Cavern", "Cursed Hollow"]);

        assert_eq!(
            deaths_query("mode=50091&mine=true", "Li-Ming", true),
            "mode=50091&mine=true&hero=Li-Ming"
        );
        assert_eq!(
            deaths_query("mode=50091", "The Lost Vikings", false),
            "mode=50091&hero=The+Lost+Vikings"
        );
    }
}
