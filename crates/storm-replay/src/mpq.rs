//! Self-contained, bounds-checked MPQ archive reader for `.StormReplay` files.
//!
//! Parses the optional `MPQ\x1b` user-data header, the `MPQ\x1a` archive header, encrypted hash
//! and block tables, and multi-sector/single-unit compressed streams without external `nom-mpq`
//! parsing (which panics on malformed `MPQ\x1b` headers and rebuilds its decryption map per open).
//! All table sizes, offsets, and decompressed stream lengths are bounded before allocation, and
//! compressed sectors inflate progressively so tiny crafted streams cannot force large upfront
//! allocations.

use crate::error::{Error, Result};
use std::io::Read;
use std::sync::OnceLock;

/// Zip-bomb guard: maximum decompressed size of one embedded stream (256 MiB). The largest
/// stream of a real replay (`replay.game.events` of a long game) is a few MB, two orders of
/// magnitude below; anything beyond is rejected as an unreadable stream before it can exhaust
/// the memory of the process that decodes it.
pub const MAX_STREAM_BYTES: usize = 256 << 20;

/// Maximum hash/block table entry count accepted (1M entries = 16 MiB per table). Real HotS
/// replays have 16 hash entries and ~10 block entries.
const MAX_TABLE_ENTRIES: usize = 1 << 20;

const MPQ_FILE_COMPRESS: u32 = 0x0000_0200;
const MPQ_FILE_ENCRYPTED: u32 = 0x0001_0000;
const MPQ_FILE_SINGLE_UNIT: u32 = 0x0100_0000;
const MPQ_FILE_SECTOR_CRC: u32 = 0x0400_0000;
const MPQ_FILE_EXISTS: u32 = 0x8000_0000;

const HASH_ENTRY_EMPTY: u32 = 0xFFFF_FFFF;
const HASH_ENTRY_DELETED: u32 = 0xFFFF_FFFE;

const COMPRESSION_PLAINTEXT: u8 = 0;
const COMPRESSION_ZLIB: u8 = 2;
const COMPRESSION_BZ2: u8 = 16;
const OTHER_COMPRESSION_PLAINTEXT: u8 = 47;

#[derive(Debug, Clone, Copy)]
struct HashEntry {
    name_a: u32,
    name_b: u32,
    block_index: u32,
}

#[derive(Debug, Clone, Copy)]
struct BlockEntry {
    offset: u32,
    archived_size: u32,
    size: u32,
    flags: u32,
}

#[derive(Debug)]
pub(crate) struct MpqArchive {
    header_offset: usize,
    sector_size_shift: u16,
    user_data_range: Option<std::ops::Range<usize>>,
    hash_table: Vec<HashEntry>,
    block_table: Vec<BlockEntry>,
}

fn crypt_table() -> &'static [u32; 0x500] {
    static TABLE: OnceLock<[u32; 0x500]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u32; 0x500];
        let mut seed: u32 = 0x0010_0001;
        for i in 0..0x100usize {
            let mut index = i;
            for _ in 0..5 {
                seed = seed.wrapping_mul(125).wrapping_add(3) % 0x002A_AAAB;
                let temp1 = (seed & 0xFFFF) << 16;
                seed = seed.wrapping_mul(125).wrapping_add(3) % 0x002A_AAAB;
                let temp2 = seed & 0xFFFF;
                table[index] = temp1 | temp2;
                index += 0x100;
            }
        }
        table
    })
}

fn mpq_hash(name: &[u8], hash_type: u32) -> u32 {
    let table = crypt_table();
    let mut seed1: u32 = 0x7FED_7FED;
    let mut seed2: u32 = 0xEEEE_EEEE;
    let base = (hash_type as usize) << 8;
    for &raw in name {
        let ch = if raw == b'/' {
            b'\\'
        } else {
            raw.to_ascii_uppercase()
        };
        seed1 = table[base + usize::from(ch)] ^ seed1.wrapping_add(seed2);
        seed2 = u32::from(ch)
            .wrapping_add(seed1)
            .wrapping_add(seed2)
            .wrapping_add(seed2 << 5)
            .wrapping_add(3);
    }
    seed1
}

fn decrypt_u32_table(raw: &[u8], key: u32) -> Vec<u32> {
    let table = crypt_table();
    let mut seed1 = key;
    let mut seed2: u32 = 0xEEEE_EEEE;
    let mut out = Vec::with_capacity(raw.len() / 4);
    for chunk in raw.as_chunks::<4>().0 {
        let val = u32::from_le_bytes(*chunk);
        seed2 = seed2.wrapping_add(table[0x400 + (seed1 & 0xFF) as usize]);
        let plain = val ^ seed1.wrapping_add(seed2);
        seed1 = ((!seed1 << 0x15).wrapping_add(0x1111_1111)) | (seed1 >> 0x0B);
        seed2 = plain
            .wrapping_add(seed2)
            .wrapping_add(seed2 << 5)
            .wrapping_add(3);
        out.push(plain);
    }
    out
}

fn read_u16_le(slice: &[u8], offset: usize) -> Result<u16> {
    let bytes: [u8; 2] = slice
        .get(offset..offset + 2)
        .ok_or_else(|| Error::Mpq("truncated MPQ header".into()))?
        .try_into()
        .map_err(|_| Error::Mpq("truncated MPQ header".into()))?;
    Ok(u16::from_le_bytes(bytes))
}

fn read_u32_le(slice: &[u8], offset: usize) -> Result<u32> {
    let bytes: [u8; 4] = slice
        .get(offset..offset + 4)
        .ok_or_else(|| Error::Mpq("truncated MPQ header".into()))?
        .try_into()
        .map_err(|_| Error::Mpq("truncated MPQ header".into()))?;
    Ok(u32::from_le_bytes(bytes))
}

impl MpqArchive {
    pub(crate) fn parse(archive: &[u8]) -> Result<Self> {
        // Locate MPQ\x1b (user data) or MPQ\x1a (archive header) on a 512-byte boundary.
        let mut found = None;
        let mut pos = 0usize;
        while pos + 4 <= archive.len() {
            let magic = &archive[pos..pos + 4];
            if magic == b"MPQ\x1b" || magic == b"MPQ\x1a" {
                found = Some((pos, magic == b"MPQ\x1b"));
                break;
            }
            pos = match pos.checked_add(512) {
                Some(next) => next,
                None => break,
            };
        }
        let (section_offset, has_user_data) =
            found.ok_or_else(|| Error::Mpq("missing MPQ magic".into()))?;

        let (header_offset, user_data_range) = if has_user_data {
            let ud = archive
                .get(section_offset..section_offset.saturating_add(16))
                .ok_or_else(|| Error::Mpq("truncated MPQ user data header".into()))?;
            let archive_header_rel = read_u32_le(ud, 8)? as usize;
            let user_data_header_size = read_u32_le(ud, 12)? as usize;
            let ud_start = section_offset
                .checked_add(16)
                .ok_or_else(|| Error::Mpq("user data offset overflow".into()))?;
            let ud_end = ud_start
                .checked_add(user_data_header_size)
                .filter(|&e| e <= archive.len())
                .ok_or_else(|| {
                    Error::Mpq("user data content extends past end of archive".into())
                })?;
            let hdr_off = section_offset
                .checked_add(archive_header_rel)
                .ok_or_else(|| Error::Mpq("archive header offset overflow".into()))?;
            (hdr_off, Some(ud_start..ud_end))
        } else {
            (section_offset, None)
        };

        let hdr = archive
            .get(header_offset..header_offset.saturating_add(32))
            .ok_or_else(|| Error::Mpq("truncated MPQ archive header".into()))?;
        if &hdr[..4] != b"MPQ\x1a" {
            return Err(Error::Mpq(
                "expected MPQ archive header (MPQ\\x1a) at archive header offset".into(),
            ));
        }
        let header_size = read_u32_le(hdr, 4)?;
        if header_size < 32 {
            return Err(Error::Mpq("MPQ header size smaller than 32 bytes".into()));
        }
        let format_version = read_u16_le(hdr, 12)?;
        let sector_size_shift = read_u16_le(hdr, 14)?;
        let hash_off_lo = read_u32_le(hdr, 16)?;
        let block_off_lo = read_u32_le(hdr, 20)?;
        let hash_count = read_u32_le(hdr, 24)? as usize;
        let block_count = read_u32_le(hdr, 28)? as usize;

        if hash_count == 0 || hash_count > MAX_TABLE_ENTRIES {
            return Err(Error::Mpq(format!("invalid hash table count {hash_count}")));
        }
        if block_count > MAX_TABLE_ENTRIES {
            return Err(Error::Mpq(format!(
                "invalid block table count {block_count}"
            )));
        }

        let (hash_off_hi, block_off_hi) = if format_version >= 1 && header_size >= 44 {
            let ext = archive
                .get(header_offset..header_offset.saturating_add(44))
                .ok_or_else(|| Error::Mpq("truncated MPQ v2 header".into()))?;
            (read_u16_le(ext, 40)?, read_u16_le(ext, 42)?)
        } else {
            (0, 0)
        };

        let table_slice = |off_lo: u32, off_hi: u16, count: usize, label: &str| -> Result<&[u8]> {
            let rel = (u64::from(off_hi) << 32) | u64::from(off_lo);
            let start = (header_offset as u64)
                .checked_add(rel)
                .and_then(|v| usize::try_from(v).ok())
                .ok_or_else(|| Error::Mpq(format!("{label} offset overflow")))?;
            let byte_len = count
                .checked_mul(16)
                .ok_or_else(|| Error::Mpq(format!("{label} size overflow")))?;
            let end = start
                .checked_add(byte_len)
                .ok_or_else(|| Error::Mpq(format!("{label} range overflow")))?;
            archive
                .get(start..end)
                .ok_or_else(|| Error::Mpq(format!("{label} extends past end of archive")))
        };

        let hash_raw = table_slice(hash_off_lo, hash_off_hi, hash_count, "hash table")?;
        let block_raw = table_slice(block_off_lo, block_off_hi, block_count, "block table")?;

        let hash_words = decrypt_u32_table(hash_raw, mpq_hash(b"(hash table)", 3));
        let hash_table = hash_words
            .as_chunks::<4>()
            .0
            .iter()
            .map(|w| HashEntry {
                name_a: w[0],
                name_b: w[1],
                block_index: w[3],
            })
            .collect();

        let block_words = decrypt_u32_table(block_raw, mpq_hash(b"(block table)", 3));
        let block_table = block_words
            .as_chunks::<4>()
            .0
            .iter()
            .map(|w| BlockEntry {
                offset: w[0],
                archived_size: w[1],
                size: w[2],
                flags: w[3],
            })
            .collect();

        Ok(MpqArchive {
            header_offset,
            sector_size_shift,
            user_data_range,
            hash_table,
            block_table,
        })
    }

    pub(crate) fn user_data<'a>(&self, archive: &'a [u8]) -> Option<&'a [u8]> {
        self.user_data_range
            .as_ref()
            .and_then(|r| archive.get(r.clone()))
    }

    fn lookup_hash(&self, name: &str) -> Option<HashEntry> {
        let len = self.hash_table.len();
        if len == 0 {
            return None;
        }
        let start = (mpq_hash(name.as_bytes(), 0) as usize) % len;
        let name_a = mpq_hash(name.as_bytes(), 1);
        let name_b = mpq_hash(name.as_bytes(), 2);
        for step in 0..len {
            let entry = self.hash_table[(start + step) % len];
            if entry.block_index == HASH_ENTRY_EMPTY {
                return None;
            }
            if entry.block_index == HASH_ENTRY_DELETED {
                continue;
            }
            if entry.name_a == name_a && entry.name_b == name_b {
                return Some(entry);
            }
        }
        None
    }
}

/// Reads the embedded file `name` (decompressed), at most [`MAX_STREAM_BYTES`].
pub(crate) fn read_file(mpq: &MpqArchive, archive: &[u8], name: &'static str) -> Result<Vec<u8>> {
    read_file_capped(mpq, archive, name, MAX_STREAM_BYTES)
}

/// [`read_file`] with an explicit cap (tests).
pub(crate) fn read_file_capped(
    mpq: &MpqArchive,
    archive: &[u8],
    name: &'static str,
    cap: usize,
) -> Result<Vec<u8>> {
    let err = |msg: String| Error::MissingStream(name, msg);
    let hash_entry = mpq
        .lookup_hash(name)
        .ok_or_else(|| err("file not found in hash table".into()))?;
    let block = mpq
        .block_table
        .get(hash_entry.block_index as usize)
        .ok_or_else(|| err("block table index out of range".into()))?;
    if block.flags & MPQ_FILE_EXISTS == 0 {
        return Ok(Vec::new());
    }
    let size = block.size as usize;
    if size > cap {
        return Err(err(format!(
            "declared size {} B exceeds the {cap} B cap",
            block.size
        )));
    }
    if block.flags & MPQ_FILE_ENCRYPTED != 0 {
        return Err(err("encrypted file (unsupported)".into()));
    }
    let file_data = (block.offset as usize)
        .checked_add(mpq.header_offset)
        .and_then(|start| Some(start..start.checked_add(block.archived_size as usize)?))
        .and_then(|range| archive.get(range))
        .ok_or_else(|| err("file data beyond the end of the archive".into()))?;
    let compressed = block.flags & MPQ_FILE_COMPRESS != 0;

    // Uncompressed files have no sector offset table. A compressed single unit is
    // stored raw whenever compressing would not save space.
    if !compressed || block.flags & MPQ_FILE_SINGLE_UNIT != 0 || file_data.is_empty() {
        let mut out = Vec::new();
        append_sector(&mut out, file_data, size, compressed).map_err(err)?;
        return Ok(out);
    }

    // Multi-sector file: `sectors + 1` u32 offsets (+1 with a CRC), then the sectors.
    let sector_size = sector_size(mpq.sector_size_shift).map_err(err)?;
    let sectors = size.div_ceil(sector_size);
    let crc = block.flags & MPQ_FILE_SECTOR_CRC != 0;
    let table_entries = sectors
        .checked_add(1 + usize::from(crc))
        .ok_or_else(|| err("sector table overflow".into()))?;
    let table_len = table_entries
        .checked_mul(4)
        .ok_or_else(|| err("sector table overflow".into()))?;
    let table = file_data
        .get(..table_len)
        .ok_or_else(|| err("sector table beyond the file data".into()))?;
    let offsets = table.as_chunks::<4>().0;
    let offset = |index| u32::from_le_bytes(offsets[index]) as usize;
    let start = offset(0);
    let end = offset(sectors);
    if start < table_len
        || start > end
        || end > file_data.len()
        || offset(sectors + usize::from(crc)) != file_data.len()
    {
        return Err(err("invalid sector table bounds".into()));
    }
    // Reserve proportionally to compressed input (capped at `size`) so a tiny crafted archive
    // cannot force a 256 MiB upfront allocation before decompression fails.
    let initial = size.min(file_data.len().saturating_mul(4).max(4096));
    let mut out = Vec::new();
    out.try_reserve(initial)
        .map_err(|e| err(format!("output allocation: {e}")))?;
    for i in 0..sectors {
        let sector = file_data
            .get(offset(i)..offset(i + 1))
            .filter(|_| offset(i + 1) <= end)
            .ok_or_else(|| err(format!("sector {i} out of range")))?;
        let expected = sector_size.min(size - out.len());
        append_sector(&mut out, sector, expected, true).map_err(err)?;
    }
    Ok(out)
}

fn sector_size(shift: u16) -> std::result::Result<usize, String> {
    1usize
        .checked_shl(9 + u32::from(shift))
        .ok_or_else(|| "invalid sector size shift".into())
}

fn append_sector(
    out: &mut Vec<u8>,
    input: &[u8],
    expected: usize,
    compressed: bool,
) -> std::result::Result<(), String> {
    if input.len() == expected {
        out.try_reserve(expected)
            .map_err(|e| format!("output allocation: {e}"))?;
        out.extend_from_slice(input);
        return Ok(());
    }
    if !compressed || input.is_empty() || input.len() > expected {
        return Err(format!(
            "invalid stored length: {} B for {expected} B sector",
            input.len()
        ));
    }
    let (&kind, rest) = input
        .split_first()
        .ok_or_else(|| "empty compressed sector".to_owned())?;
    match kind {
        COMPRESSION_PLAINTEXT | OTHER_COMPRESSION_PLAINTEXT => {
            if rest.len() != expected {
                return Err(format!(
                    "decompression: plaintext sector {} B != expected {expected} B",
                    rest.len()
                ));
            }
            out.try_reserve(expected)
                .map_err(|e| format!("output allocation: {e}"))?;
            out.extend_from_slice(rest);
            Ok(())
        }
        COMPRESSION_ZLIB => inflate_bounded(
            flate2::read::ZlibDecoder::new(rest),
            out,
            expected,
            rest.len(),
        ),
        COMPRESSION_BZ2 => {
            inflate_bounded(bzip2::read::BzDecoder::new(rest), out, expected, rest.len())
        }
        other => Err(format!("unsupported compression type {other}")),
    }
}

/// Progressively inflates a sector into `out`, verifying the decompressed size equals `expected`
/// without pre-allocating `expected` bytes upfront when `input_len` is tiny.
fn inflate_bounded(
    reader: impl Read,
    out: &mut Vec<u8>,
    expected: usize,
    input_len: usize,
) -> std::result::Result<(), String> {
    let start = out.len();
    let initial = expected.min(input_len.saturating_mul(4).max(4096));
    out.try_reserve(initial)
        .map_err(|e| format!("output allocation: {e}"))?;
    let limit = (expected as u64).saturating_add(1);
    let mut limited = reader.take(limit);
    let mut chunk = [0u8; 65536];
    loop {
        let n = limited
            .read(&mut chunk)
            .map_err(|e| format!("decompression: {e}"))?;
        if n == 0 {
            break;
        }
        let produced = out.len() - start;
        if produced.saturating_add(n) > expected {
            return Err(format!(
                "decompressed sector exceeds its expected {expected} B"
            ));
        }
        if out.capacity() - out.len() < n {
            out.try_reserve(n)
                .map_err(|e| format!("output allocation: {e}"))?;
        }
        out.extend_from_slice(&chunk[..n]);
    }
    let produced = out.len() - start;
    if produced != expected {
        return Err(format!(
            "decompression: got {produced} B, expected {expected} B"
        ));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::ZlibEncoder::new(vec![COMPRESSION_ZLIB], Default::default());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn decompress_requires_exact_output_length() {
        let plain = b"A small sector with ordinary text. A small sector with ordinary text.";
        let compressed = zlib(plain);
        let mut out = Vec::new();
        append_sector(&mut out, &compressed, plain.len(), true).unwrap();
        assert_eq!(out.as_slice(), plain);

        let mut short = Vec::new();
        assert!(append_sector(&mut short, &compressed, plain.len() - 1, true).is_err());

        let mut long = Vec::new();
        assert!(append_sector(&mut long, &compressed, plain.len() + 1, true).is_err());
    }

    #[test]
    fn crafted_user_data_without_archive_header_returns_err_instead_of_panicking() {
        // 20-byte crafted MPQ that panics nom-mpq 2.0.14 via `assert!(MPQSectionType::Header == mpq_type)`.
        let mut crafted = Vec::new();
        crafted.extend_from_slice(b"MPQ\x1b");
        crafted.extend_from_slice(&0u32.to_le_bytes()); // user_data_size
        crafted.extend_from_slice(&16u32.to_le_bytes()); // archive_header_offset
        crafted.extend_from_slice(&0u32.to_le_bytes()); // user_data_header_size
        crafted.extend_from_slice(b"MPQ\x1b"); // wrong section magic
        assert!(matches!(MpqArchive::parse(&crafted), Err(Error::Mpq(_))));
    }

    #[test]
    fn crafted_huge_expected_with_garbage_fails_without_huge_allocation() {
        let garbage = [COMPRESSION_ZLIB, 0xFF, 0xFF, 0xFF, 0xFF];
        let mut out = Vec::new();
        let err = append_sector(&mut out, &garbage, MAX_STREAM_BYTES, true).unwrap_err();
        assert!(err.contains("decompression"), "{err}");
        assert!(
            out.capacity() <= 64 * 1024,
            "capacity was {}",
            out.capacity()
        );
    }

    /// Same bytes as nom-mpq for every stream of every committed replay (port parity).
    #[test]
    fn parity_with_nom_mpq() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        let mut checked = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            let (_, theirs_mpq) = nom_mpq::parser::parse(&bytes).unwrap();
            let ours_mpq = MpqArchive::parse(&bytes).unwrap();
            assert_eq!(
                ours_mpq.user_data(&bytes),
                theirs_mpq.user_data.as_ref().map(|u| u.content.as_slice())
            );
            for name in [
                "replay.details",
                "replay.initData",
                "replay.attributes.events",
                "replay.tracker.events",
                "replay.game.events",
                "replay.message.events",
                "replay.server.battlelobby",
            ] {
                let (_, theirs) = theirs_mpq
                    .read_mpq_file_sector(name, false, &bytes)
                    .unwrap();
                let ours = read_file(&ours_mpq, &bytes, name).unwrap();
                assert_eq!(ours, theirs, "{name}");
                if !ours.is_empty() {
                    // a cap one byte short of the stream rejects it
                    assert!(read_file_capped(&ours_mpq, &bytes, name, ours.len() - 1).is_err());
                }
                checked += 1;
            }
        }
        assert!(checked >= 21, "{checked}");
    }
}
