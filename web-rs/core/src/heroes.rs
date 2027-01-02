//! Hero reference data (portraits, universe colours) shared by the overlay and the pages.

use serde::Deserialize;

use crate::i18n;

/// Hero reference data (`GET /api/dim/heroes`, replicated from HotsPatchNotes).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct DimHero {
    pub icon: Option<String>,
    pub universe: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default, rename = "hyperlinkId")]
    pub hyperlink_id: Option<String>,
    #[serde(default, rename = "displayName")]
    pub display_name: Option<String>,
}

impl DimHero {
    #[must_use]
    pub fn map_from_json(v: &serde_json::Value) -> std::collections::HashMap<String, DimHero> {
        let mut out = std::collections::HashMap::new();
        if let Some(obj) = v.as_object() {
            for (k, val) in obj {
                let s = |key: &str| {
                    val.get(key)
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                };
                out.insert(
                    k.clone(),
                    DimHero {
                        // i18n-ignore
                        icon: s("icon"),
                        // i18n-ignore
                        universe: s("universe"),
                        // i18n-ignore
                        role: s("role"),
                        // i18n-ignore
                        hyperlink_id: s("hyperlinkId"),
                        // i18n-ignore
                        display_name: s("displayName"),
                    },
                );
            }
        }
        out
    }
}

/// Tolerant join key between parser hero names and reference names (`Li-Ming` / `LiMing`, `The Lost Vikings`
/// / `LostVikings`): accents folded, alphanumerics only, lower case, leading "the" dropped. Accent folding
/// is a small Latin-1 table.
pub fn hero_key(s: &str) -> String {
    let folded: String = s
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' => {
                'a'
            }
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ñ' | 'Ñ' => 'n',
            'ç' | 'Ç' => 'c',
            c => c,
        })
        .collect();
    let k: String = folded
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    // i18n-ignore
    k.strip_prefix("the").map(str::to_string).unwrap_or(k)
}

/// Localized display label for a canonical hero role (`Tank`, `Bruiser`, `Healer`, `Support`,
/// `Melee Assassin`, `Ranged Assassin`, etc.), preserving unknown roles as-is.
pub fn role_label(role: &str) -> String {
    let one = |r: &str| match r.trim() {
        // i18n-ignore
        "Tank" => i18n::t("role.tank"),
        // i18n-ignore
        "Bruiser" => i18n::t("role.bruiser"),
        // i18n-ignore
        "Healer" => i18n::t("role.healer"),
        // i18n-ignore
        "Support" => i18n::t("role.support"),
        // i18n-ignore
        "Melee Assassin" => i18n::t("role.melee_assassin"),
        // i18n-ignore
        "Ranged Assassin" => i18n::t("role.ranged_assassin"),
        // i18n-ignore
        "Assassin" => i18n::t("role.assassin"),
        // i18n-ignore
        "Specialist" => i18n::t("role.specialist"),
        // i18n-ignore
        "Warrior" => i18n::t("role.warrior"),
        other => other.to_string(),
    };
    if role.contains(',') {
        role.split(',').map(one).collect::<Vec<_>>().join(", ")
    } else {
        one(role)
    }
}

/// Reference data indexed both by exact name and by `hero_key`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dim {
    exact: std::collections::HashMap<String, DimHero>,
    by_key: std::collections::HashMap<String, DimHero>,
    canonical_by_key: std::collections::HashMap<String, String>,
}

impl Dim {
    pub fn new(exact: std::collections::HashMap<String, DimHero>) -> Dim {
        let by_key = exact
            .iter()
            .map(|(k, v)| (hero_key(k), v.clone()))
            .collect();
        let canonical_by_key = exact.keys().map(|k| (hero_key(k), k.clone())).collect();
        Dim {
            exact,
            by_key,
            canonical_by_key,
        }
    }

    pub fn get(&self, hero: &str) -> Option<&DimHero> {
        self.exact
            .get(hero)
            .or_else(|| self.by_key.get(&hero_key(hero)))
    }

    /// Canonical parser hero name matching `hero` (e.g. `"Lúcio"` -> `"Lucio"`), falling back to `hero`.
    pub fn canonical_name(&self, hero: &str) -> String {
        if self.exact.contains_key(hero) {
            return hero.to_string();
        }
        self.canonical_by_key
            .get(&hero_key(hero))
            .cloned()
            .unwrap_or_else(|| hero.to_string())
    }

    /// Portrait ring colour: the universe colour, Nexus when unknown.
    pub fn ring(&self, hero: Option<&str>) -> &'static str {
        match hero
            .and_then(|h| self.get(h))
            .and_then(|d| d.universe.as_deref())
        {
            // i18n-ignore
            Some("Warcraft") => "#ef9f27",
            // i18n-ignore
            Some("StarCraft") => "#378add",
            // i18n-ignore
            Some("Diablo") => "#e24b4a",
            // i18n-ignore
            Some("Overwatch") => "#d85a30",
            // i18n-ignore
            _ => "#afa9ec",
        }
    }

    /// Same colour as a CSS variable of the Nexus Codex theme (`var(--u-warcraft)`), for the session sources.
    pub fn ring_var(&self, hero: Option<&str>) -> &'static str {
        match hero
            .and_then(|h| self.get(h))
            .and_then(|d| d.universe.as_deref())
        {
            // i18n-ignore
            Some("Warcraft") => "var(--u-warcraft)",
            // i18n-ignore
            Some("StarCraft") => "var(--u-starcraft)",
            // i18n-ignore
            Some("Diablo") => "var(--u-diablo)",
            // i18n-ignore
            Some("Overwatch") => "var(--u-overwatch)",
            // i18n-ignore
            _ => "var(--u-nexus)",
        }
    }

    /// Role of a hero (`Tank`, `Bruiser`... or several joined by a comma); `None` when unknown.
    pub fn role(&self, hero: &str) -> Option<&str> {
        self.get(hero)
            .and_then(|d| d.role.as_deref())
            .filter(|r| !r.is_empty())
    }

    /// Every hero name of the reference data, sorted.
    pub fn names(&self) -> Vec<String> {
        let mut n: Vec<String> = self.exact.keys().cloned().collect();
        n.sort();
        n
    }

    pub fn icon(&self, hero: &str) -> Option<&str> {
        self.get(hero)
            .and_then(|d| d.icon.as_deref())
            .filter(|i| !i.is_empty())
    }

    /// In-game HotS hyperlink identifier for `[T...,Hero]` clipboard codes.
    pub fn hyperlink_id(&self, hero: &str) -> String {
        self.get(hero)
            .and_then(|d| d.hyperlink_id.as_deref())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| hero.chars().filter(char::is_ascii_alphanumeric).collect())
    }

    /// Localized hero name, falling back to the English key when unknown or absent.
    pub fn label(&self, hero: &str) -> String {
        self.get(hero)
            .and_then(|d| d.display_name.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or(hero)
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hero_lookup_is_tolerant_like_the_react_one() {
        let mut m = std::collections::HashMap::new();
        m.insert(
            "LiMing".to_string(),
            DimHero {
                icon: Some("/i/liming.png".into()),
                universe: Some("Warcraft".into()),
                role: Some("Ranged Assassin".into()),
                hyperlink_id: Some("LiMing".into()),
                display_name: None,
            },
        );
        m.insert(
            "LostVikings".to_string(),
            DimHero {
                icon: Some("".into()),
                universe: Some("Nexus".into()),
                role: None,
                hyperlink_id: None,
                display_name: None,
            },
        );
        let d = Dim::new(m);
        assert_eq!(hero_key("Lúcio"), "lucio");
        assert_eq!(hero_key("The Lost Vikings"), "lostvikings");
        assert_eq!(d.icon("Li-Ming"), Some("/i/liming.png"));
        assert_eq!(d.ring(Some("Li-Ming")), "#ef9f27");
        assert_eq!(d.icon("The Lost Vikings"), None); // empty icon -> initials
        assert_eq!(d.ring(Some("Unknown")), "#afa9ec");
        assert_eq!(d.ring(None), "#afa9ec");
        assert_eq!(d.ring_var(Some("Li-Ming")), "var(--u-warcraft)");
        assert_eq!(d.ring_var(Some("Unknown")), "var(--u-nexus)");
        assert_eq!(d.role("Li-Ming"), Some("Ranged Assassin"));
        assert_eq!(d.role("The Lost Vikings"), None);
        assert_eq!(d.hyperlink_id("Li-Ming"), "LiMing");
        assert_eq!(d.hyperlink_id("Lt. Morales"), "LtMorales");
    }

    #[test]
    fn dim_label_falls_back_to_key() {
        let raw = r#"{
            "The Lost Vikings": {"icon": "/images/heroes/thelostvikings.png", "universe": "Nexus", "role": "Support", "displayName": "Les Vikings perdus"},
            "Gul'dan": {"icon": "/images/heroes/guldan.png", "universe": "Warcraft", "role": "Assassin", "displayName": ""},
            "Abathur": {"icon": "/images/heroes/abathur.png", "universe": "StarCraft", "role": "Support"}
        }"#;
        let parsed: std::collections::HashMap<String, DimHero> = serde_json::from_str(raw).unwrap();
        let dim = Dim::new(parsed);
        assert_eq!(dim.label("The Lost Vikings"), "Les Vikings perdus");
        assert_eq!(dim.label("Gul'dan"), "Gul'dan");
        assert_eq!(dim.label("Abathur"), "Abathur");
        assert_eq!(dim.label("Unknown Hero"), "Unknown Hero");
        assert_eq!(dim.canonical_name("The Lost Vikings"), "The Lost Vikings");
        assert_eq!(dim.canonical_name("Lost Vikings"), "The Lost Vikings");
        assert_eq!(dim.canonical_name("Guldan"), "Gul'dan");
        assert_eq!(dim.canonical_name("Unknown Hero"), "Unknown Hero");
    }
}
