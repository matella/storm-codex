//! Server error codes rendered as catalog text in the active UI language.
//!
//! The server answers every error as `{"error": "<code>", ...args}` (`docs/spec/05-api.md`, "Error bodies"):
//! the code matches `^[a-z0-9_]+$`, other top-level fields are placeholder arguments, and `detail` is
//! untranslated diagnostic text that is never shown on its own. The standalone watcher records rejection
//! reasons that are a server code, `not_imported_<class>`, bare `not_imported` or `http_<status>`; ledgers
//! written by earlier versions may still hold prose, which is shown as written.

use serde_json::Value;

use crate::i18n::{t, t_args, t_key, tk_args, Key};

/// One `(code, key)` per code the server and the watcher can send, sorted by code. A native test collects
/// every `code!("…")` literal of the server and watcher sources and fails on a code missing here.
pub const ERROR_KEYS: &[(&str, Key)] = &[
    ("a_and_b", t_key("error.a_and_b")),
    ("account", t_key("error.account")),
    ("account_read_only", t_key("error.account_read_only")),
    ("admin_required", t_key("error.admin_required")),
    (
        "analysis_format_version",
        t_key("error.analysis_format_version"),
    ),
    ("analysis_invalid", t_key("error.analysis_invalid")),
    ("analysis_no_json", t_key("error.analysis_no_json")),
    (
        "analysis_wrong_report",
        t_key("error.analysis_wrong_report"),
    ),
    ("archive_not_found", t_key("error.archive_not_found")),
    ("bad_bo", t_key("error.bad_bo")),
    ("bad_brief_voice", t_key("error.bad_brief_voice")),
    ("bad_build_header", t_key("error.bad_build_header")),
    ("bad_filter", t_key("error.bad_filter")),
    ("bad_goal_kind", t_key("error.bad_goal_kind")),
    ("bad_goal_target", t_key("error.bad_goal_target")),
    ("bad_host", t_key("error.bad_host")),
    ("bad_index", t_key("error.bad_index")),
    ("bad_interval", t_key("error.bad_interval")),
    ("bad_json", t_key("error.bad_json")),
    ("bad_layout_id", t_key("error.bad_layout_id")),
    ("bad_layout_json", t_key("error.bad_layout_json")),
    ("bad_layout_name", t_key("error.bad_layout_name")),
    ("bad_offset_header", t_key("error.bad_offset_header")),
    ("bad_points", t_key("error.bad_points")),
    ("bad_pool", t_key("error.bad_pool")),
    ("bad_session", t_key("error.bad_session")),
    ("bad_session_header", t_key("error.bad_session_header")),
    ("bad_side", t_key("error.bad_side")),
    ("bad_stored_layout", t_key("error.bad_stored_layout")),
    ("bad_stream_header", t_key("error.bad_stream_header")),
    ("bad_target_team", t_key("error.bad_target_team")),
    ("bad_team", t_key("error.bad_team")),
    ("bad_text", t_key("error.bad_text")),
    ("bad_toon", t_key("error.bad_toon")),
    ("bad_widget_rect", t_key("error.bad_widget_rect")),
    ("cannot_link_self", t_key("error.cannot_link_self")),
    ("cross_origin", t_key("error.cross_origin")),
    ("date", t_key("error.date")),
    ("db", t_key("error.db")),
    ("decode_failed", t_key("error.decode_failed")),
    ("decode_panicked", t_key("error.decode_panicked")),
    ("draft_complete", t_key("error.draft_complete")),
    ("duplicate_decider", t_key("error.duplicate_decider")),
    (
        "eligible_match_not_found",
        t_key("error.eligible_match_not_found"),
    ),
    ("empty_body", t_key("error.empty_body")),
    ("facts_pending", t_key("error.facts_pending")),
    (
        "facts_version_mismatch",
        t_key("error.facts_version_mismatch"),
    ),
    (
        "facts_version_missing",
        t_key("error.facts_version_missing"),
    ),
    ("folders_read_failed", t_key("error.folders_read_failed")),
    ("folders_save_failed", t_key("error.folders_save_failed")),
    (
        "folders_saved_worker_stopped",
        t_key("error.folders_saved_worker_stopped"),
    ),
    ("from_and_to", t_key("error.from_and_to")),
    ("game_has_result", t_key("error.game_has_result")),
    ("hero_not_recorded", t_key("error.hero_not_recorded")),
    ("hero_unavailable", t_key("error.hero_unavailable")),
    (
        "identity_confirm_failed",
        t_key("error.identity_confirm_failed"),
    ),
    ("identity_read_failed", t_key("error.identity_read_failed")),
    (
        "identity_unconfirm_failed",
        t_key("error.identity_unconfirm_failed"),
    ),
    ("incomplete", t_key("error.incomplete")),
    ("io", t_key("error.io")),
    ("layout_not_found", t_key("error.layout_not_found")),
    ("logo_too_large", t_key("error.logo_too_large")),
    ("manual_session_id", t_key("error.manual_session_id")),
    (
        "manual_session_not_found",
        t_key("error.manual_session_not_found"),
    ),
    ("map_already_played", t_key("error.map_already_played")),
    ("map_mismatch", t_key("error.map_mismatch")),
    ("map_not_chosen", t_key("error.map_not_chosen")),
    ("mime_mismatch", t_key("error.mime_mismatch")),
    ("missing_session", t_key("error.missing_session")),
    (
        "model_serialize_failed",
        t_key("error.model_serialize_failed"),
    ),
    ("no_current_lobby", t_key("error.no_current_lobby")),
    ("no_draft", t_key("error.no_draft")),
    ("no_game", t_key("error.no_game")),
    ("no_logo", t_key("error.no_logo")),
    ("no_talents_recorded", t_key("error.no_talents_recorded")),
    ("not_a_folder", t_key("error.not_a_folder")),
    ("not_custom", t_key("error.not_custom")),
    ("not_found", t_key("error.not_found")),
    ("not_in_pool", t_key("error.not_in_pool")),
    ("not_last_game", t_key("error.not_last_game")),
    ("nothing_to_undo", t_key("error.nothing_to_undo")),
    (
        "numbers_on_unavailable",
        t_key("error.numbers_on_unavailable"),
    ),
    ("object_expected", t_key("error.object_expected")),
    ("parse_failed", t_key("error.parse_failed")),
    ("persist_failed", t_key("error.persist_failed")),
    ("perspective_required", t_key("error.perspective_required")),
    ("player_not_in_match", t_key("error.player_not_in_match")),
    (
        "players_serialize_failed",
        t_key("error.players_serialize_failed"),
    ),
    ("pool", t_key("error.pool")),
    ("q_too_short", t_key("error.q_too_short")),
    ("rank_on_unavailable", t_key("error.rank_on_unavailable")),
    ("rank_required", t_key("error.rank_required")),
    ("reason_required", t_key("error.reason_required")),
    (
        "reference_save_failed",
        t_key("error.reference_save_failed"),
    ),
    (
        "reference_sync_disabled",
        t_key("error.reference_sync_disabled"),
    ),
    ("report_id_assumed", t_key("error.report_id_assumed")),
    ("same_player", t_key("error.same_player")),
    ("scale_mismatch", t_key("error.scale_mismatch")),
    ("series_active", t_key("error.series_active")),
    ("series_changed", t_key("error.series_changed")),
    ("series_inactive", t_key("error.series_inactive")),
    ("session_already_open", t_key("error.session_already_open")),
    ("session_name", t_key("error.session_name")),
    ("side_mismatch", t_key("error.side_mismatch")),
    ("title_required", t_key("error.title_required")),
    ("too_many_folders", t_key("error.too_many_folders")),
    ("too_many_players", t_key("error.too_many_players")),
    ("too_many_widgets", t_key("error.too_many_widgets")),
    ("total_required", t_key("error.total_required")),
    ("unauthorized", t_key("error.unauthorized")),
    ("unknown_build", t_key("error.unknown_build")),
    ("unknown_game", t_key("error.unknown_game")),
    ("unknown_locale", t_key("error.unknown_locale")),
    ("unknown_map", t_key("error.unknown_map")),
    ("unknown_match", t_key("error.unknown_match")),
    ("unknown_player", t_key("error.unknown_player")),
    ("unknown_report", t_key("error.unknown_report")),
    ("unknown_stream", t_key("error.unknown_stream")),
    ("unknown_token", t_key("error.unknown_token")),
    ("unsupported_mime", t_key("error.unsupported_mime")),
    ("winner_already_set", t_key("error.winner_already_set")),
    ("worker_stopped", t_key("error.worker_stopped")),
    ("xlsx", t_key("error.xlsx")),
];

/// True when `code` has its own catalog entry in [`ERROR_KEYS`] (not a generic, prefixed or prose fallback).
pub fn is_known_code(code: &str) -> bool {
    ERROR_KEYS.binary_search_by(|(c, _)| (*c).cmp(code)).is_ok()
}

/// Same rule as the server's `api_error::is_code`: non-empty, every byte in `[a-z0-9_]`.
fn is_code(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

/// Text of an error `code` in the active language, with `args` substituted into its `{name}` placeholders.
/// A known code uses its catalog entry; `not_imported_<class>` and `http_<status>` (watcher reasons) use
/// `error.not_imported` and `error.http`; any other code-shaped value is `error.generic` with the code; a value
/// that is not code-shaped (legacy prose, a transport error) is returned unchanged.
pub fn error_text(code: &str, args: &[(&str, &str)]) -> String {
    if let Ok(i) = ERROR_KEYS.binary_search_by(|(c, _)| (*c).cmp(code)) {
        return tk_args(ERROR_KEYS[i].1, args);
    }
    if !is_code(code) {
        return code.to_string();
    }
    if code == "not_imported" {
        return t("error.not_imported_unclassified");
    }
    if let Some(class) = code.strip_prefix("not_imported_") {
        return t_args("error.not_imported", &[("class", class)]);
    }
    if let Some(status) = code
        .strip_prefix("http_")
        .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
    {
        return t_args("error.http", &[("status", status)]);
    }
    t_args("error.generic", &[("code", code)])
}

/// Text of a rejected request's body: a JSON object with a string `error` goes through [`error_text`], with
/// every other top-level string or number field as an argument (`detail` excluded: it is untranslated
/// diagnostic text); any other body is `error.http` with `status`.
pub fn error_text_from_body(status: u16, body: &str) -> String {
    error_parts_from_body(status, body).0
}

/// [`error_text_from_body`] plus the body's string `detail`, when it has one: untranslated diagnostic text,
/// to show only as a secondary line under the translated text (never alone). A non-string `detail` is ignored.
pub fn error_parts_from_body(status: u16, body: &str) -> (String, Option<String>) {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(body) else {
        return (http_text(status), None);
    };
    let Some(code) = map.get("error").and_then(Value::as_str) else {
        return (http_text(status), None);
    };
    let detail = map
        .get("detail")
        .and_then(Value::as_str)
        .map(str::to_string);
    (text_with_args(code, &map, "error"), detail)
}

/// Text of a notice `{"code": "...", arg...}` inside a successful body (the analysis import's warnings),
/// rendered like an error; `None` when `code` is not a string.
pub fn warning_text(warning: &Value) -> Option<String> {
    let map = warning.as_object()?;
    let code = map.get("code")?.as_str()?;
    Some(text_with_args(code, map, "code"))
}

/// `error_text(code, args)` with every top-level string or number field except `code_key` and `detail` as an
/// argument.
fn text_with_args(code: &str, map: &serde_json::Map<String, Value>, code_key: &str) -> String {
    let values: Vec<(&str, String)> = map
        .iter()
        .filter(|(k, _)| *k != code_key && *k != "detail")
        .filter_map(|(k, v)| match v {
            Value::String(s) => Some((k.as_str(), s.clone())),
            Value::Number(n) => Some((k.as_str(), n.to_string())),
            _ => None,
        })
        .collect();
    let args: Vec<(&str, &str)> = values.iter().map(|(k, v)| (*k, v.as_str())).collect();
    error_text(code, &args)
}

fn http_text(status: u16) -> String {
    t_args("error.http", &[("status", &status.to_string())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{set_active, Locale};
    use std::path::Path;

    fn english() {
        set_active(Locale::En, None);
    }

    #[test]
    fn known_code_uses_the_catalog() {
        english();
        assert_eq!(
            error_text("not_in_pool", &[]),
            "This map is not in the series pool."
        );
    }

    #[test]
    fn unknown_code_is_generic_with_the_code() {
        english();
        assert_eq!(
            error_text("from_the_future", &[]),
            "Something went wrong (from_the_future)"
        );
    }

    #[test]
    fn only_catalogued_codes_are_known() {
        assert!(is_known_code("not_in_pool"));
        assert!(is_known_code("draft_complete"));
        assert!(!is_known_code("from_the_future"));
        assert!(!is_known_code("http_500"));
        assert!(!is_known_code("not_imported_incomplete"));
        assert!(!is_known_code("This map is not in the series pool."));
    }

    #[test]
    fn draft_codes_render_as_text() {
        english();
        for code in [
            "draft_complete",
            "nothing_to_undo",
            "no_game",
            "hero_unavailable",
            "pool",
            "io",
        ] {
            let text = error_text(code, &[]);
            assert!(!text.contains(code), "{code}: {text}");
        }
    }

    #[test]
    fn legacy_prose_passes_through() {
        english();
        assert_eq!(error_text("admin token requis", &[]), "admin token requis");
        assert_eq!(error_text("HTTP 400", &[]), "HTTP 400");
    }

    #[test]
    fn numeric_argument_is_substituted() {
        english();
        let text = error_text_from_body(400, r#"{"error":"too_many_folders","max":20}"#);
        assert!(text.contains("20"), "{text}");
    }

    #[test]
    fn detail_is_returned_beside_the_text() {
        english();
        let (text, detail) = error_parts_from_body(
            422,
            r#"{"error":"analysis_invalid","detail":"missing field `claims` at line 1 column 300"}"#,
        );
        assert!(!text.contains("claims"), "{text}");
        assert_eq!(
            detail.as_deref(),
            Some("missing field `claims` at line 1 column 300")
        );
    }

    #[test]
    fn absent_or_non_string_detail_is_none() {
        english();
        assert_eq!(error_parts_from_body(400, r#"{"error":"db"}"#).1, None);
        assert_eq!(
            error_parts_from_body(400, r#"{"error":"db","detail":{"a":1}}"#).1,
            None
        );
        assert_eq!(error_parts_from_body(502, "<html>").1, None);
    }

    #[test]
    fn warning_renders_with_its_arguments() {
        english();
        let w: Value =
            serde_json::from_str(r#"{"code":"facts_version_mismatch","got":3,"expected":5}"#)
                .unwrap();
        let text = warning_text(&w).unwrap();
        assert!(text.contains("v3") && text.contains("v5"), "{text}");
        let w: Value = serde_json::from_str(r#"{"code":"report_id_assumed"}"#).unwrap();
        assert!(!warning_text(&w).unwrap().contains("report_id_assumed"));
        assert_eq!(warning_text(&Value::String("old prose".into())), None);
    }

    #[test]
    fn non_json_body_is_http_status() {
        english();
        assert_eq!(
            error_text_from_body(502, "<html>Bad gateway</html>"),
            "Request failed (HTTP 502)"
        );
    }

    #[test]
    fn prefixed_codes() {
        english();
        let imported = error_text("not_imported_incomplete", &[]);
        assert!(imported.contains("incomplete"), "{imported}");
        let http = error_text("http_413", &[]);
        assert!(http.contains("413"), "{http}");
    }

    #[test]
    fn bare_not_imported_and_malformed_prefixes() {
        english();
        assert_eq!(error_text("not_imported", &[]), "Not imported");
        assert_eq!(error_text("http_", &[]), "Something went wrong (http_)");
        assert_eq!(
            error_text("http_abc", &[]),
            "Something went wrong (http_abc)"
        );
    }

    #[test]
    fn string_arguments_are_substituted_and_detail_is_never_shown() {
        english();
        assert_eq!(
            error_text_from_body(400, r#"{"error":"not_a_folder","folder":"C:\\X"}"#),
            r#"Not an existing folder: "C:\X""#
        );
        let text = error_text_from_body(
            422,
            r#"{"error":"parse_failed","detail":"bad header at 0x10"}"#,
        );
        assert_eq!(text, "The replay could not be decoded.");
        assert_eq!(
            error_text_from_body(422, r#"{"error":"from_the_future","detail":"x"}"#),
            "Something went wrong (from_the_future)"
        );
    }

    #[test]
    fn a_body_without_a_string_error_is_http_status() {
        english();
        for body in [r#"{"error":7}"#, r#"{"status":"ok"}"#, r#"["error"]"#, ""] {
            assert_eq!(
                error_text_from_body(500, body),
                "Request failed (HTTP 500)",
                "{body}"
            );
        }
    }

    #[test]
    fn legacy_prose_in_a_body_is_shown_as_written() {
        english();
        assert_eq!(
            error_text_from_body(401, r#"{"error":"admin token requis"}"#),
            "admin token requis"
        );
    }

    #[test]
    fn every_error_key_is_in_both_catalogs() {
        let en = crate::i18n::Catalog::from_json(include_str!("../../i18n/en.json")).unwrap();
        let fr = crate::i18n::Catalog::from_json(include_str!("../../i18n/fr.json")).unwrap();
        let mut keys: Vec<&str> = ERROR_KEYS.iter().map(|(_, k)| k.as_str()).collect();
        keys.extend([
            "error.generic",
            "error.http",
            "error.not_imported",
            "error.not_imported_unclassified",
        ]);
        for key in keys {
            assert!(
                en.get(key).is_some_and(|v| !v.is_empty()),
                "{key} in en.json"
            );
            assert!(
                fr.get(key).is_some_and(|v| !v.is_empty()),
                "{key} in fr.json"
            );
        }
        for (code, key) in ERROR_KEYS {
            assert_eq!(key.as_str(), format!("error.{code}"));
        }
    }

    #[test]
    fn every_catalog_renders_admin_required() {
        // Spec acceptance criterion 5 without a server: an admin action refused for want of the token
        // shows that language's own message, for every catalog the manifest lists.
        #[derive(serde::Deserialize)]
        struct Row {
            code: String,
        }
        let m: Vec<Row> = serde_json::from_str(include_str!("../../i18n/manifest.json")).unwrap();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../i18n");
        assert!(m.len() > 2, "the manifest lists more than en and fr");
        for r in &m {
            let locale = crate::i18n::RELEASE_LOCALES
                .iter()
                .copied()
                .find(|l| l.code() == r.code)
                .unwrap_or_else(|| panic!("{} is not a release locale", r.code));
            let body = std::fs::read_to_string(dir.join(format!("{}.json", r.code))).unwrap();
            let cat = crate::i18n::Catalog::from_json(&body).unwrap();
            let want = cat
                .get("error.admin_required")
                .unwrap_or_else(|| panic!("{}: error.admin_required missing", r.code))
                .to_string();
            assert!(!want.is_empty(), "{}", r.code);
            set_active(locale, Some(cat));
            assert_eq!(error_text("admin_required", &[]), want, "{}", r.code);
        }
        english();
    }

    /// Every `code!("…")` literal in `dir` (recursively, `.rs` files only).
    fn collect_codes(dir: &Path, out: &mut Vec<String>) {
        let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect_codes(&path, out);
            } else if path.extension().is_some_and(|x| x == "rs") {
                let src = std::fs::read_to_string(&path).unwrap();
                let mut rest = src.as_str();
                while let Some(at) = rest.find("code!(\"") {
                    let tail = &rest[at + "code!(\"".len()..];
                    let end = tail.find('"').unwrap();
                    out.push(tail[..end].to_string());
                    rest = &tail[end..];
                }
            }
        }
    }

    #[test]
    fn every_server_code_has_a_key() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut codes = Vec::new();
        collect_codes(&root.join("crates/storm-codex-server/src"), &mut codes);
        collect_codes(&root.join("crates/storm-codex-watcher/src"), &mut codes);
        assert!(codes.len() > 100, "found only {} codes", codes.len());
        codes.sort();
        codes.dedup();
        let known: Vec<&str> = ERROR_KEYS.iter().map(|(c, _)| *c).collect();
        let missing: Vec<&String> = codes
            .iter()
            .filter(|c| !known.contains(&c.as_str()))
            .collect();
        assert!(
            missing.is_empty(),
            "codes without a catalog key: {missing:?}"
        );
        assert!(
            known.windows(2).all(|w| w[0] < w[1]),
            "ERROR_KEYS must be sorted by code, without duplicates"
        );
    }
}
