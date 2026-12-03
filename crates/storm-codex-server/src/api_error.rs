//! One constructor for HTTP error bodies.
//!
//! Every `{"error": ...}` value is a stable `^[a-z0-9_]+$` code the SPA can
//! translate. `detail`, when present, is untranslated diagnostic text.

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
macro_rules! code {
    ($s:literal) => {{
        const C: $crate::api_error::Code = $crate::api_error::Code::new($s);
        C
    }};
}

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

/// A non-fatal notice inside a successful body: `{"code": code, arg...}`. Same arguments and
/// translation rules as an error body, under `code` instead of `error`.
pub fn warning(code: Code, args: &[(&'static str, Value)]) -> Value {
    let mut m = Map::new();
    m.insert("code".into(), json!(code));
    for (k, v) in args {
        debug_assert!(*k != "code", "reserved warning key {k:?}");
        m.insert((*k).into(), v.clone());
    }
    Value::Object(m)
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

    #[test]
    fn warning_shape() {
        assert_eq!(
            warning(code!("facts_version_mismatch"), &[("got", json!(3))]),
            json!({"code": "facts_version_mismatch", "got": 3})
        );
    }

    /// Files (relative to `src/`, sorted) that still build error bodies by
    /// hand. Every file is converted: this list stays empty, and a new file
    /// must use `api_error::body*` from the start. A listed file with no hit fails.
    const NOT_YET_CONVERTED: &[&str] = &[];

    /// Whether `line` has a quoted `error` key followed by `:`. Every
    /// hand-built error body has one; `detail`/`message` also name patch data.
    fn has_hand_built_key(line: &str) -> bool {
        let key = "\"error\"";
        line.match_indices(key)
            .any(|(i, _)| line[i + key.len()..].trim_start().starts_with(':'))
    }

    /// Hand-built error keys outside test code, as `(line number, trimmed line)`.
    ///
    /// Test code is skipped structurally: `#[cfg(test)]` on an out-of-line
    /// `mod name;` skips nothing, on an item with a body it skips exactly that
    /// item (by brace depth). Comment lines are never hits. Braces inside
    /// string literals are not understood, which is fine for this codebase.
    fn scan_text(text: &str) -> Vec<(usize, String)> {
        let mut hits = Vec::new();
        let mut pending_cfg_test = false;
        let mut depth = 0usize; // > 0 while inside a skipped test item
        for (i, line) in text.lines().enumerate() {
            let t = line.trim();
            if depth > 0 {
                depth += line.matches('{').count();
                depth = depth.saturating_sub(line.matches('}').count());
                continue;
            }
            if t.starts_with("#[cfg(test)]") {
                pending_cfg_test = true;
                continue;
            }
            if pending_cfg_test {
                if t.starts_with("#[") {
                    continue;
                }
                pending_cfg_test = false;
                if t.contains('{') {
                    depth = line.matches('{').count();
                    depth = depth.saturating_sub(line.matches('}').count());
                    continue;
                }
                if t.ends_with(';') {
                    // Out-of-line `mod name;` (or a one-line test item): the
                    // attribute covers nothing scannable here.
                    continue;
                }
            }
            if t.starts_with("//") {
                continue;
            }
            if has_hand_built_key(line) {
                hits.push((i + 1, t.to_string()));
            }
        }
        hits
    }

    #[test]
    fn scan_reports_code_after_out_of_line_test_mod() {
        let src = "#[cfg(test)]\nmod tests;\nfn f() { json!({\"error\": \"db\"}); }\n";
        assert_eq!(scan_text(src).len(), 1);
    }

    #[test]
    fn scan_skips_inline_test_mod_only() {
        let src = "#[cfg(test)]\n#[allow(clippy::unwrap_used)]\nmod tests {\n    fn t() {\n        json!({\"error\": \"x\"});\n    }\n}\nfn f() { json!({\"error\": \"db\"}); }\n";
        let hits = scan_text(src);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, 8);
    }

    #[test]
    fn scan_ignores_comment_lines() {
        let src = "/// 409 {\"error\": code}\n// {\"error\": \"db\"}\n";
        assert!(scan_text(src).is_empty());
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
            let file_hits: Vec<String> = scan_text(&text)
                .into_iter()
                .map(|(n, l)| format!("{rel}:{n}: {l}"))
                .collect();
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
