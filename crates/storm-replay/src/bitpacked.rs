//! "Bitpacked" decoder — faithful port of `BitPackedBuffer`/`BitPackedDecoder`
//! (heroprotocol/decoders.py, MIT). Bit-level reading: required by replay.initData,
//! replay.game.events and replay.message.events; the attributes use the same buffer
//! in little-endian.

use crate::error::{Error, Result};
use crate::typeinfo::TypeInfo;
use crate::value::Value;

#[derive(Clone, Copy, PartialEq)]
pub enum Endian {
    Big,
    Little,
}

pub struct BitReader<'a> {
    data: &'a [u8],
    used: usize,
    next: u8,
    nextbits: u32,
    big_endian: bool,
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8], endian: Endian) -> Self {
        BitReader {
            data,
            used: 0,
            next: 0,
            nextbits: 0,
            big_endian: endian == Endian::Big,
        }
    }

    pub fn done(&self) -> bool {
        self.nextbits == 0 && self.used >= self.data.len()
    }

    pub fn used_bits(&self) -> u64 {
        self.used as u64 * 8 - u64::from(self.nextbits)
    }

    pub fn byte_align(&mut self) {
        self.nextbits = 0;
    }

    pub fn read_aligned_bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        self.byte_align();
        let end = self
            .used
            .checked_add(n)
            .filter(|&end| end <= self.data.len())
            .ok_or_else(|| Error::Truncated(format!("{n} aligned bytes at {}", self.used)))?;
        let s = &self.data[self.used..end];
        self.used = end;
        Ok(s)
    }

    pub fn skip_aligned_bytes(&mut self, n: usize) -> Result<()> {
        self.byte_align();
        let end = self
            .used
            .checked_add(n)
            .filter(|&end| end <= self.data.len())
            .ok_or_else(|| Error::Truncated(format!("{n} aligned bytes at {}", self.used)))?;
        self.used = end;
        Ok(())
    }

    /// Exact port of `BitPackedBuffer.read_bits`: we consume the low-order bits of
    /// the current byte, placed in the high-order bits of the result (big-endian) or in the low-order bits
    /// (little-endian). `bits` ≤ 64 — wider bitarrays go through `read_bits_big`.
    #[inline]
    pub fn read_bits(&mut self, bits: u32) -> Result<u64> {
        debug_assert!(bits <= 64);
        if bits <= self.nextbits {
            let copy = u64::from(self.next) & ((1u64 << bits) - 1);
            self.next = (u16::from(self.next) >> bits) as u8;
            self.nextbits -= bits;
            return Ok(copy);
        }
        let mut result: u64 = 0;
        let mut resultbits: u32 = 0;
        if self.big_endian {
            while resultbits != bits {
                if self.nextbits == 0 {
                    if self.used >= self.data.len() {
                        return Err(Error::Truncated(format!(
                            "reading {bits} bits at byte {}",
                            self.used
                        )));
                    }
                    self.next = self.data[self.used];
                    self.used += 1;
                    self.nextbits = 8;
                }
                let copybits = (bits - resultbits).min(self.nextbits);
                let copy = u64::from(self.next) & ((1u64 << copybits) - 1);
                result |= copy << (bits - resultbits - copybits);
                self.next = (u16::from(self.next) >> copybits) as u8; // copybits can be 8
                self.nextbits -= copybits;
                resultbits += copybits;
            }
        } else {
            while resultbits != bits {
                if self.nextbits == 0 {
                    if self.used >= self.data.len() {
                        return Err(Error::Truncated(format!(
                            "reading {bits} bits at byte {}",
                            self.used
                        )));
                    }
                    self.next = self.data[self.used];
                    self.used += 1;
                    self.nextbits = 8;
                }
                let copybits = (bits - resultbits).min(self.nextbits);
                let copy = u64::from(self.next) & ((1u64 << copybits) - 1);
                result |= copy << resultbits;
                self.next = (u16::from(self.next) >> copybits) as u8; // copybits can be 8
                self.nextbits -= copybits;
                resultbits += copybits;
            }
        }
        Ok(result)
    }

    /// Advances the cursor by `bits` bits without assembling a result value.
    #[inline]
    pub fn skip_bits(&mut self, mut bits: u64) -> Result<()> {
        if bits <= u64::from(self.nextbits) {
            let b = bits as u32;
            self.next = (u16::from(self.next) >> b) as u8;
            self.nextbits -= b;
            return Ok(());
        }
        bits -= u64::from(self.nextbits);
        self.next = 0;
        self.nextbits = 0;
        let full_bytes = bits / 8;
        let rem_bits = (bits % 8) as u32;
        let need_bytes = full_bytes
            .checked_add(u64::from(rem_bits > 0))
            .ok_or_else(|| {
                Error::Truncated(format!("skipping {bits} bits at byte {}", self.used))
            })?;
        let need_usize = usize::try_from(need_bytes)
            .map_err(|_| Error::Truncated(format!("skipping {bits} bits at byte {}", self.used)))?;
        if self.used.saturating_add(need_usize) > self.data.len() {
            return Err(Error::Truncated(format!(
                "skipping {bits} bits at byte {}",
                self.used
            )));
        }
        self.used += full_bytes as usize;
        if rem_bits > 0 {
            self.next = (u16::from(self.data[self.used]) >> rem_bits) as u8;
            self.used += 1;
            self.nextbits = 8 - rem_bits;
        }
        Ok(())
    }

    /// Integer of `bits` bits (up to 255 for bitarrays) as right-aligned big-endian bytes
    /// — same chunk algorithm as `read_bits` (a single call in Python on a
    /// big integer; DO NOT replace with successive `read_bits` calls: the placement of the
    /// fragments depends on the buffer's alignment and does not compose).
    pub fn read_bits_big(&mut self, bits: u64) -> Result<Vec<u8>> {
        let nbytes = usize::try_from(bits.div_ceil(8))
            .map_err(|_| Error::Corrupted(format!("bitarray of {bits} bits")))?;
        // the length comes from the file: check it fits in the input before allocating
        if nbytes > self.data.len().saturating_sub(self.used) + 1 {
            return Err(Error::Truncated(format!(
                "reading {bits} bits (big integer) at byte {}",
                self.used
            )));
        }
        let mut out = vec![0u8; nbytes];
        let mut resultbits: u64 = 0;
        while resultbits != bits {
            if self.nextbits == 0 {
                if self.used >= self.data.len() {
                    return Err(Error::Truncated(format!(
                        "reading {bits} bits (big integer) at byte {}",
                        self.used
                    )));
                }
                self.next = self.data[self.used];
                self.used += 1;
                self.nextbits = 8;
            }
            let copybits = u64::from(self.nextbits).min(bits - resultbits);
            let copy = self.next & (((1u16 << copybits) - 1) as u8);
            let shift = if self.big_endian {
                bits - resultbits - copybits
            } else {
                resultbits
            };
            for i in 0..copybits {
                if (copy >> i) & 1 != 0 {
                    let pos = shift + i;
                    let byte = nbytes - 1 - (pos / 8) as usize;
                    out[byte] |= 1 << (pos % 8);
                }
            }
            self.next = (u16::from(self.next) >> copybits) as u8; // copybits can be 8
            self.nextbits -= copybits as u32;
            resultbits += copybits;
        }
        Ok(out)
    }

    #[inline]
    fn read_unaligned_bytes<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut out = [0u8; N];
        for b in &mut out {
            *b = self.read_bits(8)? as u8;
        }
        Ok(out)
    }
}

pub struct BitPackedDecoder<'a> {
    pub buffer: BitReader<'a>,
    typeinfos: &'a [TypeInfo],
}

impl<'a> BitPackedDecoder<'a> {
    pub fn new(data: &'a [u8], typeinfos: &'a [TypeInfo]) -> Self {
        BitPackedDecoder {
            buffer: BitReader::new(data, Endian::Big),
            typeinfos,
        }
    }

    pub fn done(&self) -> bool {
        self.buffer.done()
    }

    pub fn byte_align(&mut self) {
        self.buffer.byte_align();
    }

    fn read_int(&mut self, lo: i64, bits: u32) -> Result<i64> {
        let v = self.buffer.read_bits(bits)?;
        // lo + v in exact two's complement (covers (-2^63, 64) as well as (0, 32));
        // only (0, 64) with a value > i64::MAX would overflow — never seen in practice.
        let signed = i64::try_from(v).or_else(|_| {
            if lo == 0 {
                Err(Error::Corrupted(format!(
                    "{bits}-bit integer out of i64 range: {v}"
                )))
            } else {
                Ok(v as i64) // lo = -2^63: wrapping = exact two's complement arithmetic
            }
        })?;
        Ok(lo.wrapping_add(signed))
    }

    fn typeinfo(&self, typeid: usize) -> Result<&'a TypeInfo> {
        self.typeinfos
            .get(typeid)
            .ok_or_else(|| Error::Protocol(format!("typeid {typeid} outside the table")))
    }

    /// Gameloop delta (`NNet.SVarUint32` = choice of `_int`) without materialising a `Value`
    /// — hot path: one call per game/message event.
    pub fn svaruint32_value(&mut self, typeid: usize) -> Result<i64> {
        if let TypeInfo::Choice {
            lo,
            bits,
            fields,
            fast_typeids,
        } = self.typeinfo(typeid)?
        {
            let (lo, bits) = (*lo, *bits);
            let tag = self.read_int(lo, bits)?;
            let chosen = if tag >= 0 && (tag as usize) < fast_typeids.len() {
                fast_typeids[tag as usize]
            } else {
                fields
                    .get(&tag)
                    .map(|(_, t)| *t)
                    .ok_or_else(|| Error::Corrupted(format!("svaruint32: unknown tag {tag}")))?
            };
            if let TypeInfo::Int { lo, bits } = self.typeinfo(chosen)? {
                let (lo, bits) = (*lo, *bits);
                return self.read_int(lo, bits);
            }
            return self
                .instance(chosen)?
                .as_int()
                .ok_or_else(|| Error::Corrupted("svaruint32 non entier".into()));
        }
        self.instance(typeid)?
            .first_field_int()
            .ok_or_else(|| Error::Corrupted("svaruint32 invalide".into()))
    }

    /// Decodes an integer typeid directly as `i64` without allocating a `Value`.
    #[inline]
    pub fn int_value(&mut self, typeid: usize) -> Result<i64> {
        if let TypeInfo::Int { lo, bits } = self.typeinfo(typeid)? {
            let (lo, bits) = (*lo, *bits);
            return self.read_int(lo, bits);
        }
        self.instance(typeid)?
            .as_int()
            .ok_or_else(|| Error::Corrupted("eventid invalide".into()))
    }

    /// Decodes `replay_userid_typeid` directly as `i64` when it is the standard
    /// single-field `{ m_userId: int }` struct, avoiding a `Vec` allocation per event.
    #[inline]
    pub fn userid_value(&mut self, typeid: usize) -> Result<DecodedUserId> {
        if let TypeInfo::Struct { fields, .. } = self.typeinfo(typeid)? {
            if let [(name, ftypeid, _)] = fields.as_slice() {
                if name.as_ref() == "m_userId" {
                    if let TypeInfo::Int { lo, bits } = self.typeinfo(*ftypeid)? {
                        let (lo, bits) = (*lo, *bits);
                        return Ok(DecodedUserId::Int(self.read_int(lo, bits)?));
                    }
                }
            }
        }
        Ok(DecodedUserId::Raw(self.instance(typeid)?))
    }

    /// Advances past an instance of `typeid` with zero heap allocations.
    pub fn skip_instance(&mut self, typeid: usize) -> Result<()> {
        match self.typeinfo(typeid)? {
            TypeInfo::Int { bits, .. } => {
                let bits = u64::from(*bits);
                self.buffer.skip_bits(bits)
            }
            TypeInfo::Blob { lo, bits } => {
                let (lo, bits) = (*lo, *bits);
                let len = usize::try_from(self.read_int(lo, bits)?)
                    .map_err(|_| Error::Corrupted("negative blob length".into()))?;
                self.buffer.skip_aligned_bytes(len)
            }
            TypeInfo::Bool => self.buffer.skip_bits(1),
            TypeInfo::Fourcc | TypeInfo::Real32 => self.buffer.skip_bits(32),
            TypeInfo::Real64 => self.buffer.skip_bits(64),
            TypeInfo::Null => Ok(()),
            TypeInfo::Array { lo, bits, typeid } => {
                let (lo, bits, typeid) = (*lo, *bits, *typeid);
                let len = usize::try_from(self.read_int(lo, bits)?)
                    .map_err(|_| Error::Corrupted("negative array length".into()))?;
                if let Some(TypeInfo::Struct {
                    fixed_bits: Some(elem_bits),
                    ..
                }) = self.typeinfos.get(typeid)
                {
                    if let Some(total) = (len as u64).checked_mul(*elem_bits) {
                        return self.buffer.skip_bits(total);
                    }
                } else if let Some(TypeInfo::Int { bits, .. }) = self.typeinfos.get(typeid) {
                    if let Some(total) = (len as u64).checked_mul(u64::from(*bits)) {
                        return self.buffer.skip_bits(total);
                    }
                }
                for _ in 0..len {
                    self.skip_instance(typeid)?;
                }
                Ok(())
            }
            TypeInfo::BitArray { lo, bits } => {
                let (lo, bits) = (*lo, *bits);
                let len = u64::try_from(self.read_int(lo, bits)?)
                    .map_err(|_| Error::Corrupted("negative bitarray length".into()))?;
                let nbytes = usize::try_from(len.div_ceil(8))
                    .map_err(|_| Error::Corrupted(format!("bitarray of {len} bits")))?;
                if nbytes > self.buffer.data.len().saturating_sub(self.buffer.used) + 1 {
                    return Err(Error::Truncated(format!(
                        "reading {len} bits (big integer) at byte {}",
                        self.buffer.used
                    )));
                }
                self.buffer.skip_bits(len)
            }
            TypeInfo::Optional { typeid } => {
                let typeid = *typeid;
                if self.buffer.read_bits(1)? != 0 {
                    self.skip_instance(typeid)
                } else {
                    Ok(())
                }
            }
            TypeInfo::Choice {
                lo,
                bits,
                fields,
                fast_typeids,
            } => {
                let (lo, bits) = (*lo, *bits);
                let tag = self.read_int(lo, bits)?;
                let ftypeid = if tag >= 0 && (tag as usize) < fast_typeids.len() {
                    fast_typeids[tag as usize]
                } else {
                    fields
                        .get(&tag)
                        .ok_or_else(|| {
                            Error::Corrupted(format!("choice: unknown tag {tag} (bitpacked)"))
                        })?
                        .1
                };
                self.skip_instance(ftypeid)
            }
            TypeInfo::Struct {
                fixed_bits: Some(bits),
                ..
            } => {
                let bits = *bits;
                self.buffer.skip_bits(bits)
            }
            TypeInfo::Struct { fields, .. } => {
                for (_, ftypeid, _) in fields {
                    self.skip_instance(*ftypeid)?;
                }
                Ok(())
            }
        }
    }

    /// Reads only `m_hotkeyProfile` (borrowed `&'a [u8]`) from an `SUserOptionsEvent` struct,
    /// skipping all other fields with zero heap allocations.
    pub fn read_user_options_hotkey_profile(&mut self, typeid: usize) -> Result<Option<&'a [u8]>> {
        let mut hotkey_profile = None;
        if let TypeInfo::Struct { fields, .. } = self.typeinfo(typeid)? {
            for (name, ftypeid, _) in fields {
                if name.as_ref() == "m_hotkeyProfile" {
                    if let TypeInfo::Blob { lo, bits } = self.typeinfo(*ftypeid)? {
                        let len = usize::try_from(self.read_int(*lo, *bits)?)
                            .map_err(|_| Error::Corrupted("negative blob length".into()))?;
                        hotkey_profile = Some(self.buffer.read_aligned_bytes(len)?);
                    } else {
                        self.skip_instance(*ftypeid)?;
                    }
                } else {
                    self.skip_instance(*ftypeid)?;
                }
            }
        }
        Ok(hotkey_profile)
    }

    /// Reads only `(m_abil.m_abilLink, m_abil.m_abilCmdIndex, m_sequence)` from an `SCmdEvent`
    /// struct, skipping all other fields (`m_data`, `m_vector`, `m_otherUnit`, `m_unitGroup`, …)
    /// with zero heap allocations.
    pub fn read_cmd_fields(
        &mut self,
        typeid: usize,
    ) -> Result<(Option<i64>, Option<i64>, Option<i64>)> {
        let mut abil_link = None;
        let mut abil_cmd_index = None;
        let mut sequence = None;
        if let TypeInfo::Struct { fields, .. } = self.typeinfo(typeid)? {
            for (name, ftypeid, _) in fields {
                match name.as_ref() {
                    "m_abil" => {
                        if let TypeInfo::Optional { typeid: inner_tid } = self.typeinfo(*ftypeid)? {
                            let inner_tid = *inner_tid;
                            if self.buffer.read_bits(1)? != 0 {
                                if let TypeInfo::Struct {
                                    fields: abil_fields,
                                    ..
                                } = self.typeinfo(inner_tid)?
                                {
                                    for (aname, aftid, _) in abil_fields {
                                        match aname.as_ref() {
                                            "m_abilLink" => {
                                                abil_link = Some(self.int_value(*aftid)?);
                                            }
                                            "m_abilCmdIndex" => {
                                                abil_cmd_index = Some(self.int_value(*aftid)?);
                                            }
                                            _ => self.skip_instance(*aftid)?,
                                        }
                                    }
                                } else {
                                    self.skip_instance(inner_tid)?;
                                }
                            }
                        } else {
                            self.skip_instance(*ftypeid)?;
                        }
                    }
                    "m_sequence" => {
                        sequence = Some(self.int_value(*ftypeid)?);
                    }
                    _ => self.skip_instance(*ftypeid)?,
                }
            }
        }
        Ok((abil_link, abil_cmd_index, sequence))
    }

    pub fn instance(&mut self, typeid: usize) -> Result<Value> {
        self.instance_with_extra(typeid, 0)
    }

    /// Like `instance`, reserving `extra_cap` additional slots when the root value is a
    /// `Struct` (so `protocol::annotate` appends `_event*` fields without reallocating).
    pub fn instance_with_extra(&mut self, typeid: usize, extra_cap: usize) -> Result<Value> {
        Ok(match self.typeinfo(typeid)? {
            TypeInfo::Int { lo, bits } => {
                let (lo, bits) = (*lo, *bits);
                Value::Int(self.read_int(lo, bits)?)
            }
            TypeInfo::Blob { lo, bits } => {
                let (lo, bits) = (*lo, *bits);
                let len = usize::try_from(self.read_int(lo, bits)?)
                    .map_err(|_| Error::Corrupted("negative blob length".into()))?;
                Value::Blob(self.buffer.read_aligned_bytes(len)?.to_vec())
            }
            TypeInfo::Bool => Value::Bool(self.buffer.read_bits(1)? != 0),
            TypeInfo::Fourcc => {
                let v = self.buffer.read_bits(32)? as u32;
                Value::Fourcc(v.to_be_bytes())
            }
            TypeInfo::Real32 => {
                let b = self.buffer.read_unaligned_bytes::<4>()?;
                Value::Real(f64::from(f32::from_be_bytes(b)))
            }
            TypeInfo::Real64 => {
                let b = self.buffer.read_unaligned_bytes::<8>()?;
                Value::Real(f64::from_be_bytes(b))
            }
            TypeInfo::Null => Value::Null,
            TypeInfo::Array { lo, bits, typeid } => {
                let (lo, bits, typeid) = (*lo, *bits, *typeid);
                let len = usize::try_from(self.read_int(lo, bits)?)
                    .map_err(|_| Error::Corrupted("negative array length".into()))?;
                let mut items = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    items.push(self.instance(typeid)?);
                }
                Value::Array(items)
            }
            TypeInfo::BitArray { lo, bits } => {
                let (lo, bits) = (*lo, *bits);
                let len = u64::try_from(self.read_int(lo, bits)?)
                    .map_err(|_| Error::Corrupted("negative bitarray length".into()))?;
                Value::BitArrayInt {
                    bits: len,
                    value: self.buffer.read_bits_big(len)?,
                }
            }
            TypeInfo::Optional { typeid } => {
                let typeid = *typeid;
                if self.buffer.read_bits(1)? != 0 {
                    self.instance(typeid)?
                } else {
                    Value::Null
                }
            }
            TypeInfo::Choice {
                lo, bits, fields, ..
            } => {
                let (lo, bits) = (*lo, *bits);
                let tag = self.read_int(lo, bits)?;
                let (name, ftypeid) = fields.get(&tag).ok_or_else(|| {
                    Error::Corrupted(format!("choice: unknown tag {tag} (bitpacked)"))
                })?;
                let (name, ftypeid) = (name.clone(), *ftypeid);
                let v = self.instance(ftypeid)?;
                Value::Struct(vec![(name, v)])
            }
            TypeInfo::Struct { fields, .. } => {
                // bitpacked: sequential, without tags or skip — every field is decoded.
                let n = fields.len();
                let mut result: Vec<(std::sync::Arc<str>, Value)> =
                    Vec::with_capacity(n + extra_cap);
                for (name, ftypeid, _) in fields {
                    let v = self.instance(*ftypeid)?;
                    if name.as_ref() == "__parent" {
                        match v {
                            Value::Struct(parent) => result.extend(parent),
                            other if n == 1 => return Ok(other),
                            other => result.push((name.clone(), other)),
                        }
                    } else {
                        result.push((name.clone(), v));
                    }
                }
                Value::Struct(result)
            }
        })
    }
}

pub enum DecodedUserId {
    Int(i64),
    Raw(Value),
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Checked against Python:
    /// BitPackedBuffer(b'\xC5\x0F').read_bits(6) == 5; then read_bits(6) == 60;
    /// (1st byte 0xC5: low bits 000101 consumed first, 11 remain;
    ///  next 6 bits = 2 high bits of 0xC5 (11, high-order) + 4 low bits of 0x0F (1111)).
    #[test]
    fn read_bits_big_endian_reference() {
        let data = [0xC5u8, 0x0F];
        let mut r = BitReader::new(&data, Endian::Big);
        assert_eq!(r.read_bits(6).unwrap(), 5);
        assert_eq!(r.read_bits(6).unwrap(), 0b11_1111 & ((0b11 << 4) | 0b1111));
    }

    /// little-endian (attributes): the fragments stack up in the low-order bits.
    /// BitPackedBuffer(b'\xC5\x0F', 'little').read_bits(12) == 0xFC5.
    #[test]
    fn read_bits_little_endian_reference() {
        let data = [0xC5u8, 0x0F];
        let mut r = BitReader::new(&data, Endian::Little);
        assert_eq!(r.read_bits(12).unwrap(), 0xFC5);
    }

    /// read_bits_big: 12 bits 0xFC5 → bytes [0x0F, 0xC5] (right-aligned big-endian).
    #[test]
    fn read_bits_big_int() {
        // big-endian stream containing 0xFC5 on 12 bits: MSB first
        // bits: 1111 1100 0101 → bytes built so that read_bits(12) == 0xFC5
        let data = [0b1111_1100u8, 0b0000_0101];
        let mut r = BitReader::new(&data, Endian::Big);
        let big = r.read_bits_big(12).unwrap();
        assert_eq!(big, vec![0x0F, 0xC5]);

        let mut r2 = BitReader::new(&data, Endian::Big);
        assert_eq!(r2.read_bits(12).unwrap(), 0xFC5);
    }

    #[test]
    fn skip_bits_matches_read_bits_alignment() {
        let data = [0xC5u8, 0x0F, 0xA3, 0x5C, 0x99, 0xE1];
        for (skip1, skip2, take) in [(0, 6, 6), (3, 5, 11), (6, 13, 9), (8, 8, 12)] {
            let mut r_read = BitReader::new(&data, Endian::Big);
            let mut r_skip = BitReader::new(&data, Endian::Big);
            r_read.read_bits(skip1).unwrap();
            r_skip.skip_bits(u64::from(skip1)).unwrap();
            r_read.read_bits(skip2).unwrap();
            r_skip.skip_bits(u64::from(skip2)).unwrap();
            assert_eq!(r_read.used_bits(), r_skip.used_bits());
            assert_eq!(
                r_read.read_bits(take).unwrap(),
                r_skip.read_bits(take).unwrap()
            );
        }
        let mut r_end = BitReader::new(&data, Endian::Big);
        assert!(matches!(r_end.skip_bits(49), Err(Error::Truncated(_))));
        assert!(r_end.skip_bits(48).is_ok());
        assert!(r_end.done());
    }
}
