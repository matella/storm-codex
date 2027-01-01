//! JavaScript semantics primitives (dates, numbers, `for…in`, JSON access): the port reproduces
//! parser.js identically, including its implicit conversions.

use super::*;

/// JS `new Date(ms)` serialised by JSON.stringify: ISO 8601 UTC with milliseconds.
pub(super) fn js_date_iso(ms: f64) -> String {
    let total_ms = ms.trunc() as i64;
    let (mut days, mut rem) = (
        total_ms.div_euclid(86_400_000),
        total_ms.rem_euclid(86_400_000),
    );
    let _ = &mut days;
    let msec = rem % 1000;
    rem /= 1000;
    let (h, m, s) = (rem / 3600, (rem / 60) % 60, rem % 60);
    // civil_from_days (Howard Hinnant) — epoch 1970-01-01
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}.{msec:03}Z")
}

pub(super) fn win_file_time_to_date(filetime: f64) -> String {
    js_date_iso(filetime / 10_000.0 - 11_644_473_600_000.0)
}

/// Serialised JS `Number`: NaN/Infinity → null (JSON.stringify).
pub(super) fn jnum(f: f64) -> J {
    serde_json::Number::from_f64(f).map_or(J::Null, J::Number)
}

/// JS `Math.max(a, b)`: NaN if either argument is NaN (≠ Rust `f64::max`).
pub(super) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// JS `Math.min(a, b)`: NaN if either argument is NaN (≠ Rust `f64::min`).
pub(super) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// JS `Number(x)` coercion on our JSON values: undefined → NaN, null → 0, bool → 0/1,
/// string → decimal parse (empty → 0). Arrays/objects: never reached on our data.
pub(super) fn js_number(v: Option<&J>) -> f64 {
    match v {
        None => f64::NAN,
        Some(J::Null) => 0.0,
        Some(J::Bool(b)) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Some(J::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(J::String(s)) => {
            let t = s.trim_matches(is_js_ws);
            if t.is_empty() {
                0.0
            } else {
                t.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        Some(_) => f64::NAN,
    }
}

/// JS truthiness (`if (x)`, `!x`) on our JSON values.
pub(super) fn js_truthy(v: Option<&J>) -> bool {
    match v {
        None | Some(J::Null) => false,
        Some(J::Bool(b)) => *b,
        Some(J::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(J::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// JS `ToString(number)` — enough for our magnitudes (never exponential notation):
/// Rust's Display is also the shortest representation that re-parses identically.
pub(super) fn js_num_str(x: f64) -> String {
    if x.is_nan() {
        "NaN".into()
    } else if x.is_infinite() {
        if x > 0.0 { "Infinity" } else { "-Infinity" }.into()
    } else if x == 0.0 {
        "0".into() // covers -0 (JS: String(-0) === "0")
    } else {
        format!("{x}")
    }
}

/// Zero-allocation JS `ToString(number)` into a caller-supplied stack buffer.
#[inline]
pub(super) fn js_num_to_buf(x: f64, buf: &mut [u8; 32]) -> &str {
    if x.is_nan() {
        return "NaN";
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" };
    }
    if x == 0.0 {
        return "0";
    }
    // Fast path for exact integer indices (the 99.99% case in UnitPositions).
    if x.fract() == 0.0 && x >= 0.0 && x <= u64::MAX as f64 {
        let mut n = x as u64;
        let mut pos = buf.len();
        while n > 0 {
            pos -= 1;
            buf[pos] = b'0' + (n % 10) as u8;
            n /= 10;
        }
        // SAFETY: `buf[pos..]` contains only ASCII digits `b'0'..=b'9'`.
        return std::str::from_utf8(&buf[pos..]).unwrap_or("0");
    }
    struct BufWriter<'a> {
        buf: &'a mut [u8],
        pos: usize,
    }
    impl std::fmt::Write for BufWriter<'_> {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            let bytes = s.as_bytes();
            let end = self.pos + bytes.len();
            if end > self.buf.len() {
                return Err(std::fmt::Error);
            }
            self.buf[self.pos..end].copy_from_slice(bytes);
            self.pos = end;
            Ok(())
        }
    }
    let mut w = BufWriter { buf, pos: 0 };
    let _ = std::fmt::Write::write_fmt(&mut w, format_args!("{x}"));
    let len = w.pos;
    std::str::from_utf8(&buf[..len]).unwrap_or("")
}

/// Leading-digit bucket (`0..=9`, or `10` for non-digit prefixes) for `startsWith` indexing.
#[inline]
pub(super) fn leading_digit_bucket(s: &str) -> usize {
    match s.as_bytes().first() {
        Some(&b) if b.is_ascii_digit() => (b - b'0') as usize,
        _ => 10,
    }
}

/// JS `parseInt(<number>)` (ToString then parseInt): for our magnitudes (< 1e21, never
/// exponential notation), equivalent to a truncation towards zero; NaN/Infinity → NaN.
pub(super) fn js_parse_int_num(x: f64) -> f64 {
    if x.is_finite() {
        x.trunc()
    } else {
        f64::NAN
    }
}

/// `loopsToSeconds` (parser.js:3335-3338): 16 loops per second.
pub(super) fn loops_to_seconds(loops: f64) -> f64 {
    loops / 16.0
}

/// JS `for..in` iteration order: canonical array indices in increasing order,
/// then the other keys in insertion order.
pub(super) fn js_for_in_keys(o: &Map<String, J>) -> Vec<String> {
    let mut idx: Vec<(u32, String)> = Vec::new();
    let mut rest: Vec<String> = Vec::new();
    for k in o.keys() {
        match k.parse::<u32>() {
            Ok(n) if n.to_string() == *k && n != u32::MAX => idx.push((n, k.clone())),
            _ => rest.push(k.clone()),
        }
    }
    idx.sort_by_key(|(n, _)| *n);
    idx.into_iter().map(|(_, k)| k).chain(rest).collect()
}

/// Total-order float comparator matching JS order on finite numbers while ordering `NaN`
/// consistently so Rust 1.81+ `slice::sort_by` never panics on malformed replays.
pub(super) fn js_cmp(a: f64, b: f64) -> std::cmp::Ordering {
    if a == 0.0 && b == 0.0 {
        std::cmp::Ordering::Equal
    } else {
        a.total_cmp(&b)
    }
}

/// `combineIntervals` (parser.js:3084-3114): sort by left bound then merge on
/// overlap (`prev[1] >= c[0]`, false if NaN — as in JS).
pub(super) fn combine_intervals(mut intervals: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    if intervals.len() <= 1 {
        return intervals;
    }
    intervals.sort_by(|a, b| js_cmp(a.0, b.0));
    let mut result = Vec::new();
    let mut prev = intervals[0];
    for c in &intervals[1..] {
        if prev.1 >= c.0 {
            prev = (prev.0, js_max(prev.1, c.1));
        } else {
            result.push(prev);
            prev = *c;
        }
    }
    result.push(prev);
    result
}

/// The `\s` class of JS regexes (≠ Rust `char::is_whitespace`: not U+0085, but U+FEFF).
pub(super) fn is_js_ws(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\x0B' | '\x0C' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `key.replace(/\s+/g, '')` from parser.js:826.
pub(super) fn js_strip_ws(s: &str) -> String {
    s.chars().filter(|c| !is_js_ws(*c)).collect()
}

/// JS property key (`obj[v]`) for our cases: number → JS `ToString(number)` (an integer
/// f64 Number like `jnum(1.0)` gives "1", not "1.0"), null → "null", undefined → "undefined".
pub(super) fn js_prop(v: Option<&J>) -> String {
    match v {
        None => "undefined".into(),
        Some(J::Null) => "null".into(),
        Some(J::Bool(b)) => b.to_string(),
        Some(J::Number(n)) => js_num_str(n.as_f64().unwrap_or(f64::NAN)),
        Some(J::String(s)) => s.clone(),
        // never reached on our data (arrays/objects: JS ToString would differ)
        Some(other) => other.to_string(),
    }
}

/// JS `parseInt`: numeric prefix (sign + digits), NaN → None.
pub(super) fn js_parse_int(s: &str) -> Option<i64> {
    let s = s.trim_start();
    let (sign, rest) = match s.strip_prefix('-') {
        Some(r) => (-1, r),
        None => (1, s.strip_prefix('+').unwrap_or(s)),
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<i64>().ok().map(|v| sign * v)
}

/// Generic "JS-style" access: missing index → undefined (None).
pub(super) fn get<'a>(v: &'a J, path: &[&str]) -> Option<&'a J> {
    let mut cur = v;
    for p in path {
        cur = match cur {
            J::Object(o) => o.get(*p)?,
            J::Array(a) => a.get(p.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

pub(super) fn get_str<'a>(v: &'a J, path: &[&str]) -> Option<&'a str> {
    get(v, path).and_then(J::as_str)
}

// ===== Direct `storm_replay::Value` (SV) helpers — zero `jval()` conversion on hot paths =====

pub(super) type SV = storm_replay::Value;

#[inline]
pub(super) fn vget<'a>(v: &'a SV, path: &[&str]) -> Option<&'a SV> {
    v.get_path(path)
}

#[inline]
pub(super) fn vget_field<'a>(v: &'a SV, name: &str) -> Option<&'a SV> {
    v.field(name)
}

/// Exact string view matching `jval(v).as_str()`: zero-alloc borrow for `Str` and valid UTF-8
/// `Blob`/`Fourcc`, lossy allocation only for invalid UTF-8 bytes.
#[inline]
pub(super) fn vstr_cow(v: &SV) -> Option<std::borrow::Cow<'_, str>> {
    match v {
        SV::Str(s) => Some(std::borrow::Cow::Borrowed(s.as_ref())),
        SV::Blob(b) => Some(String::from_utf8_lossy(b)),
        SV::Fourcc(b) => Some(String::from_utf8_lossy(b)),
        _ => None,
    }
}

#[inline]
pub(super) fn vget_str_cow<'a>(v: &'a SV, path: &[&str]) -> Option<std::borrow::Cow<'a, str>> {
    vget(v, path).and_then(vstr_cow)
}

/// Borrowed UTF-8 `&str` for protocol-ASCII/UTF-8 names (returns `None` on non-UTF-8).
#[inline]
pub(super) fn vget_str<'a>(v: &'a SV, path: &[&str]) -> Option<&'a str> {
    vget(v, path).and_then(SV::as_str)
}

/// Converts a single scalar/value to `serde_json::Value`, returning `J::Null` if absent.
#[inline]
pub(super) fn vjval_opt(v: Option<&SV>) -> J {
    v.map_or(J::Null, jval)
}

/// JS `Number(x)` coercion directly on `storm_replay::Value` (matches `js_number(Some(&jval(v)))`).
#[inline]
pub(super) fn vnum(v: Option<&SV>) -> f64 {
    match v {
        None => f64::NAN,
        Some(SV::Null) => 0.0,
        Some(SV::Bool(b)) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Some(SV::Int(i)) => *i as f64,
        Some(SV::Real(f)) => {
            if f.is_finite() {
                *f
            } else {
                // `jval` maps non-finite Real to J::Null, and Number(null) === 0.
                0.0
            }
        }
        Some(SV::Str(s)) => parse_js_num_str(s),
        Some(SV::Blob(b)) => parse_js_num_str(&String::from_utf8_lossy(b)),
        Some(SV::Fourcc(b)) => parse_js_num_str(&String::from_utf8_lossy(b)),
        Some(_) => f64::NAN,
    }
}

#[inline]
fn parse_js_num_str(s: &str) -> f64 {
    let t = s.trim_matches(is_js_ws);
    if t.is_empty() {
        0.0
    } else {
        t.parse::<f64>().unwrap_or(f64::NAN)
    }
}

/// JS property key directly on `storm_replay::Value` (matches `js_prop(Some(&jval(v)))`).
#[inline]
pub(super) fn vprop(v: Option<&SV>) -> String {
    match v {
        None => "undefined".into(),
        Some(SV::Null) => "null".into(),
        Some(SV::Bool(b)) => b.to_string(),
        Some(SV::Int(i)) => {
            if (*i).unsigned_abs() <= (1u64 << 53) {
                i.to_string()
            } else {
                js_num_str(*i as f64)
            }
        }
        Some(SV::Real(f)) => {
            if f.is_finite() {
                js_num_str(*f)
            } else {
                "null".into()
            }
        }
        Some(SV::Str(s)) => s.to_string(),
        Some(SV::Blob(b)) => String::from_utf8_lossy(b).into_owned(),
        Some(SV::Fourcc(b)) => String::from_utf8_lossy(b).into_owned(),
        Some(other) => jval(other).to_string(),
    }
}

/// Zero-allocation JS `===` between a `&storm_replay::Value` and a `&serde_json::Value`.
#[inline]
pub(super) fn v_strict_eq(a: Option<&SV>, b: Option<&J>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(SV::Null), Some(J::Null)) => true,
        (Some(SV::Int(x)), Some(J::Number(y))) => (*x as f64) == y.as_f64().unwrap_or(f64::NAN),
        (Some(SV::Real(x)), Some(J::Number(y))) => {
            if x.is_finite() {
                *x == y.as_f64().unwrap_or(f64::NAN)
            } else {
                false
            }
        }
        (Some(SV::Real(x)), Some(J::Null)) => !x.is_finite(),
        (Some(SV::Bool(x)), Some(J::Bool(y))) => x == y,
        (Some(SV::Str(x)), Some(J::String(y))) => x.as_ref() == y.as_str(),
        (Some(SV::Blob(x)), Some(J::String(y))) => match std::str::from_utf8(x) {
            Ok(s) => s == y.as_str(),
            Err(_) => String::from_utf8_lossy(x).as_ref() == y.as_str(),
        },
        (Some(SV::Fourcc(x)), Some(J::String(y))) => match std::str::from_utf8(x) {
            Ok(s) => s == y.as_str(),
            Err(_) => String::from_utf8_lossy(x).as_ref() == y.as_str(),
        },
        _ => false,
    }
}
