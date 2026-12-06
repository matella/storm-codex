//! Import of the LLM analysis (spec part E). Pure module: raw text pasted by the operator →
//! extracted JSON → validated (lenient) structure → evidence resolved against the facts index.
//!
//! The LLM step is manual and local models readily wrap their JSON in prose: we
//! first extract a ```json block, otherwise the first balanced JSON object that parses.

use super::facts::FactRef;
use serde::{Deserialize, Serialize};
use serde_json::Value as J;
use std::collections::BTreeMap;

/// Version of the expected response format. v2 (2026-09-26): map-by-map draft plan — v1
/// (player notes + general game plan) is no longer accepted on import.
pub const FORMAT_VERSION: i64 = 2;

/// A hero to ban, to pick, or expected on the other side. `phase` (bans): `first` / `mid`;
/// `player` (expected opposing picks): `pN`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HeroCall {
    #[serde(default)]
    pub hero: String,
    #[serde(default)]
    pub phase: Option<String>,
    #[serde(default)]
    pub player: Option<String>,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    #[serde(default)]
    pub point: String,
    #[serde(default)]
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MapCall {
    #[serde(default)]
    pub map: String,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub evidence: Vec<String>,
}

/// Maps to choose / to avoid when we have the map choice.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MapChoice {
    #[serde(default)]
    pub pick: Vec<MapCall>,
    #[serde(default)]
    pub avoid: Vec<MapCall>,
}

/// Draft plan for one map.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MapPlan {
    #[serde(default)]
    pub map: String,
    #[serde(default)]
    pub confidence: Option<String>,
    /// What we expect from them on this map (evidence in `evidence`).
    #[serde(default)]
    pub overview: String,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub bans: Vec<HeroCall>,
    #[serde(default)]
    pub picks: Vec<HeroCall>,
    #[serde(default)]
    pub their_picks: Vec<HeroCall>,
    #[serde(default)]
    pub considerations: Vec<Point>,
}

/// Plan valid on any map (maps missing from the replays included).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct General {
    #[serde(default)]
    pub bans: Vec<HeroCall>,
    #[serde(default)]
    pub picks: Vec<HeroCall>,
    #[serde(default)]
    pub considerations: Vec<Point>,
}

/// Normalised analysis, as stored in `scouting_reports.analysis`. Unknown fields
/// are ignored, missing sections are empty.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub map_choice: MapChoice,
    #[serde(default)]
    pub maps: Vec<MapPlan>,
    #[serde(default)]
    pub general: General,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ImportError {
    #[error("no JSON object found in the pasted text")]
    NoJson,
    #[error("the JSON does not match the expected format: {0}")]
    Invalid(String),
    #[error("unsupported format_version {0} (expected 2 — copy the pack again: the response format changed)")]
    FormatVersion(String),
    #[error("this analysis is for report {got}, not report {expected}")]
    WrongReport { expected: i64, got: i64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub analysis: Analysis,
    pub facts_version: Option<i64>,
    /// Non-fatal notices as `{"code", args…}` (see `api_error::warning`).
    pub warnings: Vec<J>,
}

/// First ```json … ``` block (or ``` … ``` whose content starts with `{`).
fn fenced(text: &str) -> Option<&str> {
    let mut rest = text;
    while let Some(start) = rest.find("```") {
        let after = &rest[start + 3..];
        let body_start = after.find('\n').map_or(after.len(), |i| i + 1);
        let lang = after[..body_start].trim().to_ascii_lowercase();
        let body = &after[body_start..];
        let end = body.find("```")?;
        let inner = body[..end].trim();
        if (lang.is_empty() || lang == "json") && inner.starts_with('{') {
            return Some(inner);
        }
        rest = &body[end + 3..];
    }
    None
}

/// Finds balanced `{...}` spans in a single O(N) pass (respecting JSON string escapes), ordered
/// outermost-earliest first so `extract` matches the first valid top-level object without
/// quadratic rescanning on unmatched `'{'` runs.
fn balanced_spans(text: &str) -> Vec<(usize, usize)> {
    let mut stack: Vec<usize> = Vec::new();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let (mut in_str, mut esc) = (false, false);
    for (i, c) in text.char_indices() {
        if in_str {
            match (esc, c) {
                (true, _) => esc = false,
                (false, '\\') => esc = true,
                (false, '"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => stack.push(i),
            '}' => {
                if let Some(start) = stack.pop() {
                    spans.push((start, i + 1));
                }
            }
            _ => {}
        }
    }
    // Earliest start first, outermost (largest end) first for equal starts.
    spans.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    spans
}

/// Extracts the JSON value from the response: fenced block, otherwise the first balanced object that parses.
pub fn extract(text: &str) -> Result<J, ImportError> {
    if let Some(block) = fenced(text) {
        return serde_json::from_str(block).map_err(|e| ImportError::Invalid(e.to_string()));
    }
    const MAX_JSON_ATTEMPTS: usize = 64;
    let mut last_err = None;
    for (start, end) in balanced_spans(text).into_iter().take(MAX_JSON_ATTEMPTS) {
        match serde_json::from_str::<J>(&text[start..end]) {
            Ok(v) if v.is_object() => return Ok(v),
            Ok(_) => {}
            Err(e) => last_err = Some(e.to_string()),
        }
    }
    Err(last_err.map_or(ImportError::NoJson, ImportError::Invalid))
}

/// Lenient integer: `12` or `"12"`.
fn int(v: Option<&J>) -> Option<i64> {
    match v? {
        J::Number(n) => n.as_i64(),
        J::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Pasted text → validated analysis. `current_facts_version` is used to warn about an analysis made on
/// an earlier state of the report; it is accepted anyway.
pub fn import(
    text: &str,
    report_id: i64,
    current_facts_version: i64,
) -> Result<Imported, ImportError> {
    let v = extract(text)?;
    match int(v.get("format_version")) {
        Some(FORMAT_VERSION) => {}
        _ => {
            let got = v
                .get("format_version")
                .map_or("missing".to_string(), J::to_string);
            return Err(ImportError::FormatVersion(got));
        }
    }
    let mut warnings = Vec::new();
    match int(v.get("report_id")) {
        Some(got) if got != report_id => {
            return Err(ImportError::WrongReport {
                expected: report_id,
                got,
            })
        }
        Some(_) => {}
        None => warnings.push(crate::api_error::warning(code!("report_id_assumed"), &[])),
    }
    let facts_version = int(v.get("facts_version"));
    match facts_version {
        Some(fv) if fv < current_facts_version => warnings.push(crate::api_error::warning(
            code!("facts_version_mismatch"),
            &[
                ("got", J::from(fv)),
                ("expected", J::from(current_facts_version)),
            ],
        )),
        None => warnings.push(crate::api_error::warning(
            code!("facts_version_missing"),
            &[],
        )),
        _ => {}
    }
    let analysis: Analysis =
        serde_json::from_value(v).map_err(|e| ImportError::Invalid(e.to_string()))?;
    Ok(Imported {
        analysis,
        facts_version,
        warnings,
    })
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Tally {
    pub claims: u32,
    pub unsupported: u32,
    pub unknown_ids: u32,
}

/// Replaces each `evidence: [id]` with `[{id, known, label, text, n, low}]` and adds
/// `unsupported` (no known evidence) — against the **current** facts. Also returns the count.
pub fn resolve(analysis: &Analysis, index: &BTreeMap<String, FactRef>) -> (J, Tally) {
    let mut v = serde_json::to_value(analysis).unwrap_or(J::Null);
    let mut tally = Tally::default();
    walk(&mut v, index, &mut tally);
    (v, tally)
}

fn walk(v: &mut J, index: &BTreeMap<String, FactRef>, t: &mut Tally) {
    match v {
        J::Array(a) => a.iter_mut().for_each(|x| walk(x, index, t)),
        J::Object(o) => {
            if let Some(J::Array(ids)) = o.get("evidence") {
                let mut known = 0;
                let resolved: Vec<J> = ids
                    .iter()
                    .filter_map(J::as_str)
                    .map(|id| match index.get(id.trim()) {
                        Some(f) => {
                            known += 1;
                            serde_json::json!({"id": id, "known": true, "label": f.label,
                                               "text": f.text, "n": f.n, "low": f.low})
                        }
                        None => {
                            t.unknown_ids += 1;
                            serde_json::json!({"id": id, "known": false})
                        }
                    })
                    .collect();
                t.claims += 1;
                if known == 0 {
                    t.unsupported += 1;
                }
                o.insert("evidence".into(), J::Array(resolved));
                o.insert("unsupported".into(), J::Bool(known == 0));
            }
            for (k, x) in o.iter_mut() {
                if k != "evidence" {
                    walk(x, index, t);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const OK: &str = r#"{"format_version":2,"report_id":7,"facts_version":3,"summary":"s",
        "map_choice":{"pick":[{"map":"Braxis Holdout","why":"w","evidence":["map.braxis_holdout.record"]}]},
        "maps":[{"map":"Braxis Holdout","confidence":"low","overview":"o","evidence":["map.braxis_holdout.record"],
                 "bans":[{"hero":"Tyrael","phase":"first","why":"w","evidence":["p1.record"],"extra":1}],
                 "their_picks":[{"hero":"Junkrat","player":"p3","why":"w","evidence":["nope"]}]}],
        "general":{"considerations":[{"point":"x","evidence":[]}]}}"#;

    #[test]
    fn bloc_fenced_avec_prose_autour() {
        let text = format!("Here is my analysis:\n\n```json\n{OK}\n```\nGood luck!");
        let r = import(&text, 7, 3).unwrap();
        assert_eq!(r.analysis.summary, "s");
        assert_eq!(r.analysis.maps[0].bans[0].phase.as_deref(), Some("first"));
        assert_eq!(
            r.analysis.maps[0].their_picks[0].player.as_deref(),
            Some("p3")
        );
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    }

    #[test]
    fn objet_nu_au_milieu_de_prose_avec_accolades_dans_les_chaines() {
        let text = r#"Sure! {not json} then {"format_version":"2","report_id":"7","facts_version":3,"summary":"a } in {text"} bye"#;
        let r = import(text, 7, 3).unwrap();
        assert_eq!(r.analysis.summary, "a } in {text");
    }

    #[test]
    fn json_casse_refuse() {
        let e = import("```json\n{\"format_version\": 2, \"summary\": }\n```", 7, 3).unwrap_err();
        assert!(matches!(e, ImportError::Invalid(_)), "{e:?}");
        assert_eq!(
            import("no json here", 7, 3).unwrap_err(),
            ImportError::NoJson
        );
    }

    #[test]
    fn mauvais_rapport_ou_ancien_format_refuses() {
        assert_eq!(
            import(OK, 8, 3).unwrap_err(),
            ImportError::WrongReport {
                expected: 8,
                got: 7
            }
        );
        let v1 = OK.replace("\"format_version\":2", "\"format_version\":1");
        assert!(matches!(
            import(&v1, 7, 3).unwrap_err(),
            ImportError::FormatVersion(_)
        ));
    }

    #[test]
    fn faits_anciens_acceptes_avec_avertissement() {
        let r = import(OK, 7, 5).unwrap();
        assert_eq!(r.warnings.len(), 1);
        assert_eq!(
            r.warnings[0],
            serde_json::json!({"code": "facts_version_mismatch", "got": 3, "expected": 5})
        );
    }

    #[test]
    fn preuves_resolues_et_id_inconnu_signale() {
        let r = import(OK, 7, 3).unwrap();
        let mut ix = BTreeMap::new();
        for id in ["p1.record", "map.braxis_holdout.record"] {
            ix.insert(
                id.to_string(),
                FactRef {
                    label: "rec".into(),
                    text: "2/3 (67%)".into(),
                    n: 3,
                    low: false,
                },
            );
        }
        let (v, t) = resolve(&r.analysis, &ix);
        assert_eq!(v["maps"][0]["bans"][0]["evidence"][0]["text"], "2/3 (67%)");
        assert_eq!(v["maps"][0]["unsupported"], false);
        assert_eq!(v["maps"][0]["their_picks"][0]["unsupported"], true);
        assert_eq!(
            v["maps"][0]["their_picks"][0]["evidence"][0]["known"],
            false
        );
        assert_eq!(v["general"]["considerations"][0]["unsupported"], true);
        // map_choice.pick, maps[0], maps[0].bans, maps[0].their_picks, general.considerations
        assert_eq!(t.claims, 5);
        assert_eq!(t.unsupported, 2);
        assert_eq!(t.unknown_ids, 1);
    }
}
