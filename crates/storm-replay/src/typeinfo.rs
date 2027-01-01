//! Protocol grammar: the `typeinfos` exported from heroprotocol, pre-parsed.
//! The bounds (`lo`, `bits`) matter for the bitpacked decoder;
//! the versioned decoder ignores them (the versioned encoding is self-describing).

use crate::error::{Error, Result};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

/// Trivial hasher for `i64` keys (choice tags, eventids) — SipHash is expensive on the
/// hot path (~10⁶ lookups/replay), a multiply-shift is enough for small integers.
#[derive(Default)]
pub struct I64Hasher(u64);

impl Hasher for I64Hasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }
    fn write_i64(&mut self, v: i64) {
        self.0 = (v as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = v.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

pub type FastI64Map<V> = HashMap<i64, V, BuildHasherDefault<I64Hasher>>;

pub const STRUCT_TAG_LUT_LEN: usize = 64;

#[derive(Debug)]
pub enum TypeInfo {
    Int {
        lo: i64,
        bits: u32,
    },
    Blob {
        lo: i64,
        bits: u32,
    },
    Bool,
    Fourcc,
    Real32,
    Real64,
    Null,
    Array {
        lo: i64,
        bits: u32,
        typeid: usize,
    },
    BitArray {
        lo: i64,
        bits: u32,
    },
    Optional {
        typeid: usize,
    },
    Choice {
        lo: i64,
        bits: u32,
        fields: FastI64Map<(Arc<str>, usize)>,
        /// Dense O(1) typeid lookup for contiguous non-negative tags `0..len` (bitpacked skip).
        fast_typeids: Box<[usize]>,
    },
    Struct {
        fields: Vec<(Arc<str>, usize, i64)>,
        /// Dense O(1) lookup for non-negative tags `< STRUCT_TAG_LUT_LEN` (index into `fields`,
        /// or `u16::MAX` when absent). Only populated when `fields.len() < u16::MAX as usize`.
        tag_lut: Box<[u16; STRUCT_TAG_LUT_LEN]>,
        /// Exact total bit width when every field is fixed-size (bitpacked O(1) skip).
        fixed_bits: Option<u64>,
    },
}

fn err(msg: impl Into<String>) -> Error {
    Error::Protocol(msg.into())
}

fn bounds(args: &[serde_json::Value], i: usize) -> Result<(i64, u32)> {
    let b = args
        .first()
        .and_then(|v| v.as_array())
        .ok_or_else(|| err(format!("typeinfo {i}: bounds absents")))?;
    Ok((
        b.first()
            .and_then(|v| v.as_i64())
            .ok_or_else(|| err(format!("typeinfo {i}: lo")))?,
        b.get(1)
            .and_then(|v| v.as_u64())
            .ok_or_else(|| err(format!("typeinfo {i}: bits")))? as u32,
    ))
}

pub fn parse_typeinfos(json: &serde_json::Value) -> Result<Vec<TypeInfo>> {
    let list = json
        .as_array()
        .ok_or_else(|| err("typeinfos: not an array"))?;
    let mut out = Vec::with_capacity(list.len());
    for (i, entry) in list.iter().enumerate() {
        let pair = entry
            .as_array()
            .ok_or_else(|| err(format!("typeinfo {i} invalide")))?;
        let method = pair
            .first()
            .and_then(|v| v.as_str())
            .ok_or_else(|| err(format!("typeinfo {i}: method")))?;
        let args = pair
            .get(1)
            .and_then(|v| v.as_array())
            .ok_or_else(|| err(format!("typeinfo {i}: args")))?;
        let ti = match method {
            "_bool" => TypeInfo::Bool,
            "_fourcc" => TypeInfo::Fourcc,
            "_real32" => TypeInfo::Real32,
            "_real64" => TypeInfo::Real64,
            "_null" => TypeInfo::Null,
            "_int" => {
                let (lo, bits) = bounds(args, i)?;
                TypeInfo::Int { lo, bits }
            }
            "_blob" => {
                let (lo, bits) = bounds(args, i)?;
                TypeInfo::Blob { lo, bits }
            }
            "_bitarray" => {
                let (lo, bits) = bounds(args, i)?;
                TypeInfo::BitArray { lo, bits }
            }
            "_array" => {
                let (lo, bits) = bounds(args, i)?;
                TypeInfo::Array {
                    lo,
                    bits,
                    typeid: args
                        .get(1)
                        .and_then(|v| v.as_u64())
                        .ok_or_else(|| err(format!("array {i}: typeid")))?
                        as usize,
                }
            }
            "_optional" => TypeInfo::Optional {
                typeid: args
                    .first()
                    .and_then(|v| v.as_u64())
                    .ok_or_else(|| err(format!("optional {i}: typeid")))?
                    as usize,
            },
            "_choice" => {
                let (lo, bits) = bounds(args, i)?;
                let map = args
                    .get(1)
                    .and_then(|v| v.as_object())
                    .ok_or_else(|| err(format!("choice {i}: fields")))?;
                let mut fields =
                    FastI64Map::with_capacity_and_hasher(map.len(), Default::default());
                for (tag, field) in map {
                    let f = field
                        .as_array()
                        .ok_or_else(|| err(format!("choice {i}: field")))?;
                    fields.insert(
                        tag.parse::<i64>()
                            .map_err(|_| err(format!("choice {i}: tag {tag}")))?,
                        (
                            f.first()
                                .and_then(|v| v.as_str())
                                .ok_or_else(|| err(format!("choice {i}: nom")))?
                                .into(),
                            f.get(1)
                                .and_then(|v| v.as_u64())
                                .ok_or_else(|| err(format!("choice {i}: typeid")))?
                                as usize,
                        ),
                    );
                }
                let mut fast_typeids = Vec::new();
                if lo == 0 && fields.len() <= 32 {
                    let mut dense = true;
                    fast_typeids.reserve(fields.len());
                    for k in 0..fields.len() as i64 {
                        if let Some(&(_, tid)) = fields.get(&k) {
                            fast_typeids.push(tid);
                        } else {
                            dense = false;
                            break;
                        }
                    }
                    if !dense {
                        fast_typeids.clear();
                    }
                }
                TypeInfo::Choice {
                    lo,
                    bits,
                    fields,
                    fast_typeids: fast_typeids.into_boxed_slice(),
                }
            }
            "_struct" => {
                let list = args
                    .first()
                    .and_then(|v| v.as_array())
                    .ok_or_else(|| err(format!("struct {i}: fields")))?;
                let mut fields = Vec::with_capacity(list.len());
                for field in list {
                    let f = field
                        .as_array()
                        .ok_or_else(|| err(format!("struct {i}: field")))?;
                    fields.push((
                        f.first()
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| err(format!("struct {i}: nom")))?
                            .into(),
                        f.get(1)
                            .and_then(|v| v.as_u64())
                            .ok_or_else(|| err(format!("struct {i}: typeid")))?
                            as usize,
                        f.get(2)
                            .and_then(|v| v.as_i64())
                            .ok_or_else(|| err(format!("struct {i}: tag")))?,
                    ));
                }
                let mut tag_lut = Box::new([u16::MAX; STRUCT_TAG_LUT_LEN]);
                if fields.len() < u16::MAX as usize {
                    for (idx, (_, _, tag)) in fields.iter().enumerate() {
                        if *tag >= 0 && (*tag as usize) < STRUCT_TAG_LUT_LEN {
                            let slot = &mut tag_lut[*tag as usize];
                            if *slot == u16::MAX {
                                *slot = idx as u16;
                            }
                        }
                    }
                }
                TypeInfo::Struct {
                    fields,
                    tag_lut,
                    fixed_bits: None,
                }
            }
            other => return Err(err(format!("typeinfo {i}: unknown method {other}"))),
        };
        out.push(ti);
    }
    compute_fixed_bits(&mut out);
    Ok(out)
}

/// Exact bit width of a `TypeInfo` in the bitpacked decoder when size is independent of
/// runtime values (no blobs, arrays, bitarrays, optionals, or variable-width choices).
fn fixed_bits_for(typeinfos: &[TypeInfo], typeid: usize, depth: u32) -> Option<u64> {
    if depth > 32 {
        return None;
    }
    match typeinfos.get(typeid)? {
        TypeInfo::Int { bits, .. } => Some(u64::from(*bits)),
        TypeInfo::Bool => Some(1),
        TypeInfo::Fourcc | TypeInfo::Real32 => Some(32),
        TypeInfo::Real64 => Some(64),
        TypeInfo::Null => Some(0),
        TypeInfo::Blob { .. }
        | TypeInfo::Array { .. }
        | TypeInfo::BitArray { .. }
        | TypeInfo::Optional { .. } => None,
        TypeInfo::Choice { bits, fields, .. } => {
            let mut iter = fields.values();
            let (_, first_tid) = iter.next()?;
            let arm_bits = fixed_bits_for(typeinfos, *first_tid, depth + 1)?;
            for (_, tid) in iter {
                if fixed_bits_for(typeinfos, *tid, depth + 1)? != arm_bits {
                    return None;
                }
            }
            u64::from(*bits).checked_add(arm_bits)
        }
        TypeInfo::Struct { fields, .. } => {
            let mut sum = 0u64;
            for (_, ftid, _) in fields {
                sum = sum.checked_add(fixed_bits_for(typeinfos, *ftid, depth + 1)?)?;
            }
            Some(sum)
        }
    }
}

fn compute_fixed_bits(typeinfos: &mut [TypeInfo]) {
    let widths: Vec<Option<u64>> = (0..typeinfos.len())
        .map(|i| {
            matches!(typeinfos[i], TypeInfo::Struct { .. })
                .then(|| fixed_bits_for(typeinfos, i, 0))
                .flatten()
        })
        .collect();
    for (ti, fb) in typeinfos.iter_mut().zip(widths) {
        if let TypeInfo::Struct { fixed_bits, .. } = ti {
            *fixed_bits = fb;
        }
    }
}
