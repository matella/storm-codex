//! Standalone parser of the Heroes of the Storm lobby file.
//!
//! The game writes `replay.server.battlelobby` during the loading screen, before the replay
//! exists. This crate reads that blob **alone** — without the replay's `details` stream — to identify
//! the players of a game in progress.
//!
//! What the format really exposes, and what it does not, is recorded in
//! `docs/research/2026-08-27-lobby-format.md`: the BattleTags are in clear text, but neither the toon
//! handle, nor the picked hero, nor the map, nor an explicit team field are in it. The public
//! type therefore only carries what is really decodable. The resolution BattleTag → application
//! identity happens downstream, on the server side, against the archive of games already played.
//!
//! Pure crate: no I/O, no dependency on `storm-replay`.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use regex::Regex;
use thiserror::Error;

mod maps;

/// Minimum length of a blob that can contain a valid BattleTag: name (3 characters) + `#` +
/// discriminator (4 digits). Below that, no match is possible by construction — no point
/// running the regex, better to report it explicitly via `LobbyError::TooShort`.
const MIN_BLOB_LEN: usize = 8;

/// Fixed byte offset between the end of a player's `T:<digits>#<digits>` shortcut ID and the
/// party-presence flag byte (`0x10` = in party + 8-byte big-endian ID, `0x20` = solo) in
/// `replay.server.battlelobby`. Verified across builds 92665–97039 (2024–2026).
const PARTY_FLAG_OFFSET: usize = 30;
const PARTY_FLAG_PRESENT: u8 = 0x10;
const PARTY_FLAG_SOLO: u8 = 0x20;
const MIN_HEADER_BATTLETAG_LEN: usize = 5;
const MAX_HEADER_BATTLETAG_LEN: usize = 64;

/// Production regex, identical to the one of `storm-stats::process::get_battletags`
/// (`crates/storm-stats/src/process/mod.rs`) — validated on the reference corpus. `\p{L}` covers
/// non-ASCII alphabets (Cyrillic in particular); the optional `[zØ]?` suffix captures binary
/// noise stuck after the discriminator, removed afterwards (see `parse`).
fn battletag_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"[\p{L}\d]{3,24}#\d{4,10}[zØ]?")
            .unwrap_or_else(|e| unreachable!("invalid battletag regex: {e}"))
    })
}

fn normalise_discriminant(raw: &str) -> String {
    let trimmed = raw.trim_start_matches('0');
    if trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Extracts per-player party identifiers from a raw `replay.server.battlelobby` blob.
///
/// Each human player record in `replay.server.battlelobby` carries a `T:<digits>#<digits>`
/// shortcut ID followed by 30 header bytes and a flag byte:
/// - `0x20`: player queued solo (mapped to `None`), followed immediately by `[len][BattleTag]\0`.
/// - `0x10`: player queued in a party, followed by an 8-byte big-endian party ID (mapped to
///   `Some(id)` when non-zero) and `[len][BattleTag]\0`.
///
/// Keys are normalised `"name#discriminant"` strings matching [`LobbyPlayer::battletag`] and
/// `storm-stats`'s integer `tag` (leading zeros stripped). Players absent from the returned map
/// come from blobs without structured `T:` player headers (e.g. synthetic or truncated inputs).
///
/// Never panics, whatever the input.
#[must_use]
pub fn extract_parties(bytes: &[u8]) -> HashMap<String, Option<i64>> {
    let mut out = HashMap::new();
    let n = bytes.len();
    let mut i = 0;

    while i + 4 < n {
        let Some(rel) = bytes[i..].windows(2).position(|w| w == b"T:") else {
            break;
        };
        let pos = i + rel;
        let mut j = pos + 2;

        let d1_start = j;
        while j < n && bytes[j].is_ascii_digit() && j - d1_start < 15 {
            j += 1;
        }
        if j == d1_start || j >= n || bytes[j] != b'#' {
            i = pos + 2;
            continue;
        }
        j += 1;

        let d2_start = j;
        while j < n && bytes[j].is_ascii_digit() && j - d2_start < 8 {
            j += 1;
        }
        if j == d2_start {
            i = pos + 2;
            continue;
        }
        let t_end = j;
        let rest = &bytes[t_end..];
        if rest.len() < PARTY_FLAG_OFFSET + 2 {
            i = t_end;
            continue;
        }

        let (party_id, bt_len, bt_start) = match rest[PARTY_FLAG_OFFSET] {
            PARTY_FLAG_SOLO => (
                None,
                usize::from(rest[PARTY_FLAG_OFFSET + 1]),
                PARTY_FLAG_OFFSET + 2,
            ),
            PARTY_FLAG_PRESENT => {
                if rest.len() < PARTY_FLAG_OFFSET + 10 {
                    i = t_end;
                    continue;
                }
                let mut raw = [0u8; 8];
                raw.copy_from_slice(&rest[PARTY_FLAG_OFFSET + 1..PARTY_FLAG_OFFSET + 9]);
                let id = i64::from_be_bytes(raw);
                (
                    (id != 0).then_some(id),
                    usize::from(rest[PARTY_FLAG_OFFSET + 9]),
                    PARTY_FLAG_OFFSET + 10,
                )
            }
            _ => {
                i = t_end;
                continue;
            }
        };

        if (MIN_HEADER_BATTLETAG_LEN..=MAX_HEADER_BATTLETAG_LEN).contains(&bt_len)
            && bt_start + bt_len < rest.len()
            && rest[bt_start + bt_len] == 0
        {
            if let Ok(bt) = std::str::from_utf8(&rest[bt_start..bt_start + bt_len]) {
                if let Some((name, raw_disc)) = bt.split_once('#') {
                    if !name.is_empty()
                        && !name.chars().any(char::is_control)
                        && !raw_disc.is_empty()
                        && raw_disc.bytes().all(|b| b.is_ascii_digit())
                    {
                        let key = format!("{name}#{}", normalise_discriminant(raw_disc));
                        out.entry(key).or_insert(party_id);
                        i = t_end + bt_start + bt_len + 1;
                        continue;
                    }
                }
            }
        }

        i = t_end;
    }

    out
}

/// A lobby player.
///
/// `#[non_exhaustive]`: this crate is meant for crates.io and will likely gain fields
/// (the picked hero, if Blizzard ever exposes it in this blob) — adding a field must not
/// break construction by external consumers.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LobbyPlayer {
    /// Account name, without the discriminator. May contain non-ASCII UTF-8 (see the
    /// Cyrillic case documented in the format report).
    pub name: String,
    /// Discriminator alone, the part after `#`.
    pub discriminant: String,
    /// 0 or 1. `None` when the membership could not be determined — the format carries no
    /// team field, it is deduced from the order (see `parse`).
    pub team: Option<u8>,
    /// Raw 64-bit Battle.net party identifier decoded from the `T:` lobby header (`Some(id)` when
    /// queued in a party, `None` when solo or when the structured header is absent).
    pub party_id: Option<i64>,
    /// Party / stack size for this player (`1` = solo, `2..=5` = premade stack counted among
    /// teammates on the same team). `None` when the structured party header was absent or when
    /// team membership could not be determined for a grouped player.
    pub party_size: Option<u8>,
}

impl LobbyPlayer {
    /// `"name#1234"` — the player's identity key. It is what the server will match against
    /// `match_players.name` + `match_players.data->>'tag'` to find their history.
    #[must_use]
    pub fn battletag(&self) -> String {
        format!("{}#{}", self.name, self.discriminant)
    }
}

/// A decoded lobby. `players` is in order of appearance in the blob.
///
/// `#[non_exhaustive]` for the same reason as [`LobbyPlayer`]: room to evolve without breaking
/// semver for a crate published on crates.io.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lobby {
    pub players: Vec<LobbyPlayer>,
    /// Map, deduced from the `.s2ma` hashes via a table derived from the archive. `None` if no
    /// known hash — the format never names the map.
    ///
    /// Scope of the guarantee: the table is derived from the archive **and** validated on it, which
    /// is circular by construction. It cannot be wrong on a replay used for the
    /// derivation; the residual risk is a hash shared with a map missing from this corpus —
    /// a map never played, or a replay discarded during processing (failed parse, unreadable blob). The
    /// consumer must therefore treat this value as a convenience, not as a truth —
    /// which is why manual entry of the map stays available on the server side.
    pub map: Option<String>,
}

/// `#[non_exhaustive]` here too: it is the idiomatic tool to keep room for adding a
/// variant without a semver break — and it is what will one day allow removing `Unrecognized`
/// (not constructible today) without breaking the callers.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum LobbyError {
    #[error("blob too short ({0} bytes) to contain a lobby")]
    TooShort(usize),
    #[error("no identifiable player in the blob")]
    NoPlayers,
    /// Not constructed today: the current decoding is a simple regex search, which does not
    /// distinguish any binary structure to validate. Kept (rather than removed) for a future
    /// structural decoding (e.g. reading typed binary fields instead of raw text) that could
    /// detect a recognisable but invalid blob shape — removing this public variant
    /// today would mean reintroducing it later as a semver break for a published crate.
    #[error("unrecognised lobby structure: {0}")]
    Unrecognized(String),
}

fn map_hashes_str(text: &str) -> Vec<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    // Same pattern as `parse()`: the literal is checked by the tests, so a failure to
    // compile the regex is impossible in normal use — but no bare `unwrap()`.
    let re = RE.get_or_init(|| match Regex::new(r"([0-9a-f]{32})\.s2ma") {
        Ok(r) => r,
        Err(e) => unreachable!("invalid .s2ma regex: {e}"),
    });
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for c in re.captures_iter(text) {
        if let Some(h) = c.get(1) {
            let s = h.as_str();
            if seen.insert(s) {
                out.push(s.to_string());
            }
        }
    }
    out
}

/// Hashes of the `.s2ma` files (maps) referenced by the blob, in order of appearance,
/// deduplicated. The blob never names the map: these hashes are the only lead, and their
/// mapping to a name lives in [`maps`] (derived from the archive).
#[must_use]
pub fn map_hashes(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    map_hashes_str(&text)
}

/// Decodes a `replay.server.battlelobby` blob.
///
/// # Errors
/// Returns [`LobbyError`] if the blob is too short or contains no identifiable player.
/// Never panics, whatever the input.
pub fn parse(bytes: &[u8]) -> Result<Lobby, LobbyError> {
    if bytes.len() < MIN_BLOB_LEN {
        return Err(LobbyError::TooShort(bytes.len()));
    }

    // `from_utf8_lossy` decodes valid multi-byte UTF-8 sequences (Cyrillic BattleTags
    // included) and does not crash the search on any input: invalid bytes become
    // `U+FFFD`s, which match neither `\p{L}` nor `\d` and therefore act as separators.
    let text = String::from_utf8_lossy(bytes);
    let re = battletag_regex();

    let parties = extract_parties(bytes);

    let mut seen = HashSet::new();
    let mut players = Vec::new();
    for m in re.find_iter(&text) {
        let full = m.as_str();
        let Some(hash) = full.find('#') else {
            continue;
        };
        let name = &full[..hash];
        // Keep only the digits of the discriminator and strip leading zeros so the result matches
        // `js_parse_int` in `storm-stats` (which stores `tag` as an integer, e.g. "0123" -> "123").
        // Both parsers must produce the same `name#discriminator` key so a live lobby and an
        // archived match join on the same identity.
        let raw_digits = full.as_bytes()[hash + 1..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let raw_disc = &full[hash + 1..hash + 1 + raw_digits];
        if raw_disc.is_empty() || name.is_empty() {
            continue;
        }
        let discriminant = normalise_discriminant(raw_disc);

        let battletag = format!("{name}#{discriminant}");
        if !seen.insert(battletag.clone()) {
            // Already seen: we keep the first occurrence (and therefore the order it carries).
            continue;
        }

        let party_id = parties.get(&battletag).copied().flatten();
        players.push(LobbyPlayer {
            name: name.to_string(),
            discriminant,
            team: None,
            party_id,
            party_size: None,
        });
    }

    if players.is_empty() {
        return Err(LobbyError::NoPlayers);
    }

    // The format carries no explicit team field (see format report, Q3). The order
    // of appearance is only proof of team on a complete 5v5 game: elsewhere, a
    // wrong team would be worse than a missing team (see brief task 3, resolution 4).
    if players.len() == 10 {
        for (i, p) in players.iter_mut().enumerate() {
            p.team = Some(u8::from(i >= 5));
        }
    }

    // Compute per-team stack size for players whose structured party header parsed cleanly.
    if !parties.is_empty() {
        let mut group_counts: HashMap<(u8, i64), u8> = HashMap::new();
        for p in &players {
            if let (Some(team), Some(pid)) = (p.team, p.party_id) {
                let entry = group_counts.entry((team, pid)).or_insert(0);
                *entry = entry.saturating_add(1);
            }
        }
        for p in &mut players {
            let bt = p.battletag();
            if let Some(decoded) = parties.get(&bt) {
                p.party_size = match (*decoded, p.team) {
                    (None, _) => Some(1),
                    (Some(pid), Some(team)) => group_counts.get(&(team, pid)).copied(),
                    (Some(_), None) => None,
                };
            }
        }
    }

    // The blob never names the map: it is deduced from the `.s2ma` hashes it references, via the
    // sorted table derived from the archive (see `maps`). `None` if no known hash.
    let map = map_hashes_str(&text).iter().find_map(|h| {
        maps::MAP_BY_HASH
            .binary_search_by_key(&h.as_str(), |(hash, _)| *hash)
            .ok()
            .map(|idx| maps::MAP_BY_HASH[idx].1.to_string())
    });

    Ok(Lobby { players, map })
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod unit_tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn workspace_file(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(rel)
    }

    fn lobby_blob(rel: &str) -> Vec<u8> {
        let replay = storm_replay::Replay::open(workspace_file(rel)).expect("open replay");
        replay.battlelobby_raw().expect("battlelobby stream")
    }

    fn synthetic_record(shortcut: &str, party: Option<i64>, battletag: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(shortcut.as_bytes());
        buf.extend_from_slice(&[0u8; PARTY_FLAG_OFFSET]);
        match party {
            None => buf.push(PARTY_FLAG_SOLO),
            Some(id) => {
                buf.push(PARTY_FLAG_PRESENT);
                buf.extend_from_slice(&id.to_be_bytes());
            }
        }
        buf.push(u8::try_from(battletag.len()).expect("bt len fits u8"));
        buf.extend_from_slice(battletag.as_bytes());
        buf.push(0);
        buf
    }

    #[test]
    fn leading_zero_discriminant_matches_storm_stats() {
        let lobby = parse(b"prefix Player#0123 suffix Zero#0000 end").ok();
        let lobby = match lobby {
            Some(l) => l,
            None => panic!("expected parsed lobby"),
        };
        assert_eq!(lobby.players.len(), 2);
        assert_eq!(lobby.players[0].battletag(), "Player#123");
        assert_eq!(lobby.players[1].battletag(), "Zero#0");
        assert_eq!(lobby.players[0].party_id, None);
        assert_eq!(lobby.players[0].party_size, None);
    }

    #[test]
    fn extract_parties_synthetic_and_edge_cases() {
        let mut blob = Vec::new();
        blob.extend_from_slice(b"noise T:123#45\x02Hero ignored ");
        blob.extend_from_slice(&synthetic_record("T:1001#11", None, "SoloOne#0042"));
        blob.extend_from_slice(&synthetic_record("T:1002#22", Some(0), "ZeroPid#9999"));
        blob.extend_from_slice(&synthetic_record(
            "T:1003#33",
            Some(0x0001_2345_6789_abcd),
            "Ловкий#2153",
        ));

        let parties = extract_parties(&blob);
        assert_eq!(parties.len(), 3);
        assert_eq!(parties.get("SoloOne#42"), Some(&None));
        assert_eq!(parties.get("ZeroPid#9999"), Some(&None));
        assert_eq!(
            parties.get("Ловкий#2153"),
            Some(&Some(0x0001_2345_6789_abcd))
        );
    }

    #[test]
    fn extract_parties_never_panics_on_malformed_or_truncated_blobs() {
        assert!(extract_parties(&[]).is_empty());
        assert!(extract_parties(b"T:").is_empty());
        assert!(extract_parties(b"T:123#456").is_empty());
        assert!(extract_parties(b"T:123#456\x00\x00\x00").is_empty());

        // Truncated real blob at every step must never panic.
        let blob = lobby_blob(
            "crates/storm-replay/tests/data/2026-06-09 20.35.02 Industrial District.StormReplay",
        );
        for len in (0..blob.len()).step_by(113) {
            let _ = extract_parties(&blob[..len]);
        }

        // Deterministic noise.
        let mut state: u32 = 0xdead_beef;
        let mut noise = Vec::with_capacity(4096);
        for _ in 0..4096 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            noise.push((state & 0xff) as u8);
        }
        assert!(extract_parties(&noise).is_empty());
    }

    #[test]
    fn parties_decoded_on_2024_10_07_fixture() {
        let blob = lobby_blob(
            "crates/storm-replay/tests/data/2024-10-07 22.29.55 Industrial District.StormReplay",
        );
        let parties = extract_parties(&blob);
        assert_eq!(parties.len(), 10);
        assert_eq!(parties["DanteX#21998"], Some(924_821_615_785_255));
        assert_eq!(parties["Zhai#2125"], Some(924_821_615_785_255));
        assert_eq!(parties["Taco#2536"], Some(935_256_686_598_177));
        assert_eq!(parties["matella#21409"], Some(935_256_686_598_177));
        assert_eq!(parties["HolyChicken#2586"], Some(935_256_686_598_177));
        assert_eq!(parties["TGTémaLeCore#2452"], Some(948_494_830_653_230));
        assert_eq!(parties["Léodagan#21169"], Some(948_494_830_653_230));
        assert_eq!(parties["Rashkar#2465"], Some(906_022_678_151_482));
        assert_eq!(parties["Azulor#2514"], Some(906_022_678_151_482));
        assert_eq!(parties["AmokOwner#21207"], Some(906_022_678_151_482));

        let lobby = parse(&blob).expect("parse 2024-10-07");
        let sizes: Vec<(String, Option<u8>)> = lobby
            .players
            .iter()
            .map(|p| (p.battletag(), p.party_size))
            .collect();
        assert_eq!(
            sizes,
            vec![
                ("DanteX#21998".into(), Some(2)),
                ("Zhai#2125".into(), Some(2)),
                ("Taco#2536".into(), Some(3)),
                ("matella#21409".into(), Some(3)),
                ("HolyChicken#2586".into(), Some(3)),
                ("TGTémaLeCore#2452".into(), Some(2)),
                ("Léodagan#21169".into(), Some(2)),
                ("Rashkar#2465".into(), Some(3)),
                ("Azulor#2514".into(), Some(3)),
                ("AmokOwner#21207".into(), Some(3)),
            ]
        );
    }

    #[test]
    fn parties_decoded_on_2026_05_27_fixture() {
        let blob = lobby_blob(
            "crates/storm-replay/tests/data/2026-05-27 22.37.45 Industrial District.StormReplay",
        );
        let parties = extract_parties(&blob);
        assert_eq!(parties.len(), 10);
        assert_eq!(parties["Lowkey#21573"], None);
        assert_eq!(parties["honigma#2904"], Some(95_734_260_586_558));
        assert_eq!(parties["Solitown#2748"], Some(95_734_260_586_558));
        assert_eq!(parties["zaionara#2517"], Some(95_734_260_586_558));
        assert_eq!(parties["Gladiablo#2467"], Some(95_734_260_586_558));
        assert_eq!(parties["ЛовкийЭльф#215346"], Some(99_571_279_696_432));
        assert_eq!(parties["Argas#2231"], Some(99_571_279_696_432));
        assert_eq!(parties["Kure#11683"], Some(99_571_279_696_432));
        assert_eq!(parties["Aurora#23803"], Some(99_571_279_696_432));
        assert_eq!(parties["Гиппократ#21387"], Some(99_571_279_696_432));

        let lobby = parse(&blob).expect("parse 2026-05-27");
        let sizes: Vec<Option<u8>> = lobby.players.iter().map(|p| p.party_size).collect();
        assert_eq!(
            sizes,
            vec![
                Some(1),
                Some(4),
                Some(4),
                Some(4),
                Some(4),
                Some(5),
                Some(5),
                Some(5),
                Some(5),
                Some(5),
            ]
        );
    }

    #[test]
    fn parties_decoded_on_2026_06_09_fixture() {
        let blob = lobby_blob(
            "crates/storm-replay/tests/data/2026-06-09 20.35.02 Industrial District.StormReplay",
        );
        let parties = extract_parties(&blob);
        assert_eq!(parties.len(), 10);
        assert_eq!(parties["Maitolasi#2570"], Some(180_892_190_478_896));
        assert_eq!(parties["Teravor#2168"], Some(180_892_190_478_896));
        assert_eq!(parties["XyJluGaNkA#21301"], None);
        assert_eq!(parties["LOOKHERELOOK#2314"], None);
        assert_eq!(parties["Galore#21720"], None);
        assert_eq!(parties["Ezanor#2787"], None);
        assert_eq!(parties["ЛовкийЭльф#215346"], Some(183_651_971_517_217));
        assert_eq!(parties["Argas#2231"], Some(183_651_971_517_217));
        assert_eq!(parties["Harkness2#2803"], Some(183_651_971_517_217));
        assert_eq!(parties["matella#21409"], Some(183_651_971_517_217));

        let lobby = parse(&blob).expect("parse 2026-06-09");
        let sizes: Vec<Option<u8>> = lobby.players.iter().map(|p| p.party_size).collect();
        assert_eq!(
            sizes,
            vec![
                Some(2),
                Some(2),
                Some(1),
                Some(1),
                Some(1),
                Some(1),
                Some(4),
                Some(4),
                Some(4),
                Some(4),
            ]
        );
    }

    #[test]
    fn parties_decoded_on_silver_city_fixture() {
        let blob = lobby_blob("crates/storm-stats/tests/data/silver-city-aram.StormReplay");
        let lobby = parse(&blob).expect("parse silver-city");
        let sizes: Vec<Option<u8>> = lobby.players.iter().map(|p| p.party_size).collect();
        assert_eq!(
            sizes,
            vec![
                Some(1),
                Some(1),
                Some(3),
                Some(3),
                Some(3),
                Some(1),
                Some(1),
                Some(2),
                Some(2),
                Some(1),
            ]
        );
    }
}
