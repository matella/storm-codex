//! Shared `serde_json::Value` field readers used by `from_json` decoders across `storm-web-core`.

use serde_json::Value as J;

pub(crate) fn j_str(v: &J, key: &str) -> String {
    v.get(key)
        .and_then(J::as_str)
        .map(str::to_owned)
        .unwrap_or_default()
}

pub(crate) fn j_opt_str(v: &J, key: &str) -> Option<String> {
    v.get(key).and_then(J::as_str).map(str::to_owned)
}

pub(crate) fn j_i64(v: &J, key: &str) -> i64 {
    v.get(key).and_then(J::as_i64).unwrap_or(0)
}

pub(crate) fn j_opt_i64(v: &J, key: &str) -> Option<i64> {
    v.get(key).and_then(J::as_i64)
}

pub(crate) fn j_u32(v: &J, key: &str) -> u32 {
    v.get(key).and_then(J::as_u64).unwrap_or(0) as u32
}

pub(crate) fn j_opt_u32(v: &J, key: &str) -> Option<u32> {
    v.get(key)
        .and_then(J::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

pub(crate) fn j_u64(v: &J, key: &str) -> u64 {
    v.get(key).and_then(J::as_u64).unwrap_or(0)
}

pub(crate) fn j_usize(v: &J, key: &str) -> usize {
    v.get(key).and_then(J::as_u64).unwrap_or(0) as usize
}

pub(crate) fn j_opt_usize(v: &J, key: &str) -> Option<usize> {
    v.get(key).and_then(J::as_u64).map(|n| n as usize)
}

pub(crate) fn j_f64(v: &J, key: &str) -> f64 {
    v.get(key).and_then(J::as_f64).unwrap_or(0.0)
}

pub(crate) fn j_opt_f64(v: &J, key: &str) -> Option<f64> {
    v.get(key).and_then(J::as_f64)
}

pub(crate) fn j_bool(v: &J, key: &str) -> bool {
    v.get(key).and_then(J::as_bool).unwrap_or(false)
}

pub(crate) fn j_opt_bool(v: &J, key: &str) -> Option<bool> {
    v.get(key).and_then(J::as_bool)
}

pub(crate) fn j_str_vec(v: &J, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(J::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(J::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn j_opt_pair_u32(v: &J, key: &str) -> Option<(u32, u32)> {
    let a = v.get(key)?.as_array()?;
    Some((a.first()?.as_u64()? as u32, a.get(1)?.as_u64()? as u32))
}

pub(crate) fn j_vec<T>(v: &J, key: &str, f: fn(&J) -> T) -> Vec<T> {
    v.get(key)
        .and_then(J::as_array)
        .map(|arr| arr.iter().map(f).collect())
        .unwrap_or_default()
}
