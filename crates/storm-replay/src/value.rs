//! Decoded values — equivalent of the Python structures produced by heroprotocol.

/// Decoded value of a replay stream.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Bool(bool),
    Blob(Vec<u8>),
    /// Interned string (`_event` annotations — avoids one allocation per event).
    Str(std::sync::Arc<str>),
    Fourcc([u8; 4]),
    Real(f64),
    Array(Vec<Value>),
    /// `_bitarray` of the **versioned** decoder: aligned bytes (reference: `(length, bytes)`).
    BitArrayBytes {
        bits: u64,
        data: Vec<u8>,
    },
    /// `_bitarray` of the **bitpacked** decoder: integer of `bits` bits (reference:
    /// `(length, int)`). Stored as right-aligned big-endian bytes because it can
    /// exceed 64 bits (length encoded on 8 bits → up to 255 bits).
    BitArrayInt {
        bits: u64,
        value: Vec<u8>,
    },
    /// Structs **and** choices (a choice = a struct with a single field, as in Python).
    /// Insertion order is preserved.
    Struct(Vec<(std::sync::Arc<str>, Value)>),
}

impl Value {
    #[inline]
    pub fn field(&self, name: &str) -> Option<&Value> {
        match self {
            Value::Struct(fields) => fields
                .iter()
                .find(|(n, _)| n.as_ref() == name)
                .map(|(_, v)| v),
            _ => None,
        }
    }

    #[inline]
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.field(name)
    }

    /// Traverses a sequence of struct field names and array indices (missing → `None`).
    #[inline]
    pub fn get_path(&self, path: &[&str]) -> Option<&Value> {
        let mut cur = self;
        for seg in path {
            cur = match cur {
                Value::Struct(fields) => fields
                    .iter()
                    .find(|(n, _)| n.as_ref() == *seg)
                    .map(|(_, v)| v)?,
                Value::Array(items) => items.get(seg.parse::<usize>().ok()?)?,
                _ => return None,
            };
        }
        Some(cur)
    }

    #[inline]
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    #[inline]
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }

    #[inline]
    pub fn as_i64(&self) -> Option<i64> {
        self.as_int()
    }

    #[inline]
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Value::Int(i) => u64::try_from(*i).ok(),
            _ => None,
        }
    }

    #[inline]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Real(f) => Some(*f),
            _ => None,
        }
    }

    #[inline]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    #[inline]
    pub fn as_blob(&self) -> Option<&[u8]> {
        match self {
            Value::Blob(b) => Some(b),
            _ => None,
        }
    }

    #[inline]
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Blob(b) => Some(b.as_slice()),
            Value::Fourcc(b) => Some(b.as_slice()),
            Value::Str(s) => Some(s.as_bytes()),
            _ => None,
        }
    }

    /// Borrowed UTF-8 string (zero allocation for interned `Str`, valid UTF-8 `Blob`, or `Fourcc`).
    #[inline]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s.as_ref()),
            Value::Blob(b) => std::str::from_utf8(b).ok(),
            Value::Fourcc(b) => std::str::from_utf8(b).ok(),
            _ => None,
        }
    }

    /// Text blobs (names, titles…): HotS replays are in UTF-8.
    pub fn as_str_lossy(&self) -> Option<String> {
        match self {
            Value::Str(s) => Some(s.to_string()),
            Value::Fourcc(b) => Some(String::from_utf8_lossy(b).into_owned()),
            _ => self
                .as_blob()
                .map(|b| String::from_utf8_lossy(b).into_owned()),
        }
    }

    #[inline]
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    #[inline]
    pub fn as_slice(&self) -> Option<&[Value]> {
        self.as_array()
    }

    /// Value of the first field of a struct/choice (`_varuint32_value` semantics).
    pub fn first_field_int(&self) -> Option<i64> {
        match self {
            Value::Struct(fields) => fields.first().and_then(|(_, v)| v.as_int()),
            _ => None,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn typed_accessors_and_get_path() {
        let v = Value::Struct(vec![
            (Arc::from("n"), Value::Int(-42)),
            (Arc::from("u"), Value::Int(7)),
            (Arc::from("f"), Value::Real(2.5)),
            (Arc::from("b"), Value::Bool(true)),
            (Arc::from("z"), Value::Null),
            (Arc::from("four"), Value::Fourcc(*b"Hero")),
            (
                Arc::from("arr"),
                Value::Array(vec![Value::Blob(b"ok".to_vec())]),
            ),
        ]);
        assert_eq!(v.get("n").and_then(Value::as_i64), Some(-42));
        assert_eq!(v.get("n").and_then(Value::as_u64), None);
        assert_eq!(v.get("u").and_then(Value::as_u64), Some(7));
        assert_eq!(v.get("f").and_then(Value::as_f64), Some(2.5));
        assert_eq!(v.get("u").and_then(Value::as_f64), Some(7.0));
        assert_eq!(v.get("b").and_then(Value::as_bool), Some(true));
        assert!(v.get("z").is_some_and(Value::is_null));
        assert_eq!(v.get("four").and_then(Value::as_str), Some("Hero"));
        assert_eq!(v.get("four").and_then(Value::as_bytes), Some(&b"Hero"[..]));
        assert_eq!(
            v.get("arr").and_then(Value::as_slice).map(<[Value]>::len),
            Some(1)
        );
        assert_eq!(
            v.get_path(&["arr", "0"]).and_then(Value::as_str),
            Some("ok")
        );
        assert!(v.get_path(&["arr", "9"]).is_none());
    }
}
