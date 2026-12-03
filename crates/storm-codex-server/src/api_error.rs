//! One constructor for HTTP error bodies.
//!
//! Every `{"error": ...}` value is a stable `^[a-z0-9_]+$` code the SPA can
//! translate. `detail`, when present, is untranslated diagnostic text.

// The mechanism lands before its call sites; later tasks use it everywhere.
#![allow(dead_code)]

use axum::Json;
use serde::{Serialize, Serializer};
use serde_json::{json, Map, Value};

/// A stable error code. Only constructible from a `^[a-z0-9_]+$` string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Code(&'static str);

impl Code {
    /// Panics when `s` is not a code, so a `const` use fails the build.
    pub const fn new(s: &'static str) -> Code {
        assert!(is_code(s), "error code must match ^[a-z0-9_]+$");
        Code(s)
    }

    pub fn as_str(self) -> &'static str {
        self.0
    }
}

impl Serialize for Code {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.0)
    }
}

/// Non-empty, every byte in `[a-z0-9_]`.
pub const fn is_code(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() {
        return false;
    }
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_') {
            return false;
        }
        i += 1;
    }
    true
}

/// `code!("db")` is a `Code` validated at compile time.
#[allow(unused_macros)]
macro_rules! code {
    ($s:literal) => {{
        const C: $crate::api_error::Code = $crate::api_error::Code::new($s);
        C
    }};
}
#[allow(unused_imports)]
pub(crate) use code;

/// `{"error": code}`.
pub fn body(code: Code) -> Json<Value> {
    Json(json!({ "error": code }))
}

/// `{"error": code, arg...}`; `error` and `detail` are reserved names.
pub fn body_with(code: Code, args: &[(&'static str, Value)]) -> Json<Value> {
    let mut m = Map::new();
    m.insert("error".into(), json!(code));
    for (k, v) in args {
        debug_assert!(
            *k != "error" && *k != "detail",
            "reserved error body key {k:?}"
        );
        m.insert((*k).into(), v.clone());
    }
    Json(Value::Object(m))
}

/// `{"error": code, "detail": detail}`; `detail` is untranslated diagnostic text.
pub fn body_with_detail(code: Code, detail: &str) -> Json<Value> {
    Json(json!({ "error": code, "detail": detail }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn is_code_accepts_snake_case() {
        assert!(is_code("db"));
        assert!(is_code("not_in_pool"));
        assert!(is_code("http_502"));
    }

    #[test]
    fn is_code_rejects_prose_and_camel_case() {
        for s in [
            "",
            "admin token requis",
            "NotInPool",
            "bad-request",
            "héros",
        ] {
            assert!(!is_code(s), "{s:?} must be rejected");
        }
    }

    #[test]
    fn body_shapes() {
        assert_eq!(body(code!("db")).0, json!({"error": "db"}));
        assert_eq!(
            body_with(code!("too_many_folders"), &[("max", json!(20))]).0,
            json!({"error": "too_many_folders", "max": 20})
        );
        assert_eq!(
            body_with_detail(code!("parse_failed"), "bad header").0,
            json!({"error": "parse_failed", "detail": "bad header"})
        );
    }

    /// Files (relative to `src/`, sorted) that still build error bodies by
    /// hand. The list can only shrink: a listed file with no hit fails.
    const NOT_YET_CONVERTED: &[&str] = &[
        "admin.rs",
        "auth.rs",
        "builds.rs",
        "cast/api.rs",
        "cast/replay.rs",
        "draft/api.rs",
        "draft/replay_api.rs",
        "goal.rs",
        "insights/api.rs",
        "live/api.rs",
        "lobby/api.rs",
        "manage.rs",
        "overlay_layout.rs",
        "players/api.rs",
        "rank.rs",
        "read/chat.rs",
        "refdata/mod.rs",
        "scouting/api.rs",
        "standalone/api.rs",
    ];

    /// Whether `line` has a quoted `error`/`message`/`detail` key followed by `:`.
    fn has_hand_built_key(line: &str) -> bool {
        ["\"error\"", "\"message\"", "\"detail\""]
            .iter()
            .any(|key| {
                line.match_indices(key)
                    .any(|(i, _)| line[i + key.len()..].trim_start().starts_with(':'))
            })
    }

    fn rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("read_dir")
            .map(|e| e.expect("dir entry").path())
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                rs_files(&p, out);
            } else if p.extension().is_some_and(|e| e == "rs") {
                out.push(p);
            }
        }
    }

    #[test]
    fn no_hand_built_error_bodies() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        rs_files(&src, &mut files);

        let mut hits: Vec<String> = Vec::new();
        let mut stale: Vec<String> = Vec::new();
        for path in &files {
            let rel = path
                .strip_prefix(&src)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/");
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if rel == "api_error.rs" || name == "tests.rs" {
                continue;
            }
            let text = std::fs::read_to_string(path).expect("read source");
            let mut file_hits = Vec::new();
            for (i, line) in text.lines().enumerate() {
                if line.contains("#[cfg(test)]") {
                    break;
                }
                if has_hand_built_key(line) {
                    file_hits.push(format!("{rel}:{}: {}", i + 1, line.trim()));
                }
            }
            if NOT_YET_CONVERTED.contains(&rel.as_str()) {
                if file_hits.is_empty() {
                    stale.push(rel);
                }
            } else {
                hits.extend(file_hits);
            }
        }
        assert!(
            stale.is_empty(),
            "no hand-built error body left, remove from NOT_YET_CONVERTED: {stale:?}"
        );
        assert!(
            hits.is_empty(),
            "hand-built error bodies, use api_error::body*:\n{}",
            hits.join("\n")
        );
    }
}
