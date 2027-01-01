//! Configuration through environment variables (V2-ready: stateless server, everything through env).

use std::path::{Path, PathBuf};

/// Sub-folder of `ARCHIVE_DIR` holding the scouting replays.
pub const SCOUTING_DIR: &str = "scouting";

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: String,
    pub archive_dir: PathBuf,
    pub raw_cache_dir: PathBuf,
    pub raw_cache_max_bytes: u64,
    /// Admin token (Bearer) protecting the writes. `None` (ADMIN_TOKEN missing/empty) = **open
    /// mode**: no admin auth required — meant for local self-hosting (LAN/Tailscale,
    /// a single operator). Setting it re-enables auth (recommended if exposed through a reverse proxy).
    pub admin_token: Option<String>,
    /// Folder of the built front-end (`web-rs/dist`, Leptos): `overlay/` (cast and draft overlays), `sources/` (session
    /// and music sources) and `app/`, one Trunk output each. Every page answers at `/`; empty = serves only the API.
    pub web_dir: Option<PathBuf>,
    /// Post-game push to the Twitch Azure EBS (optional).
    pub azure_push_url: Option<String>,
    pub azure_push_token: Option<String>,
    /// HotsPatchNotes dataset release download base (`REFDATA_URL`, default the producer's
    /// `releases/latest/download/`; empty = no reference-data refresh). Box only. See `refdata::load`.
    pub refdata_url: Option<String>,
    /// Standalone (installer) mode, `STANDALONE=1`: loopback-only bind and independent reference sync.
    pub standalone: bool,
    /// Optional legacy `referential.tar.gz` (`REFERENTIAL_FILE`) for offline standalone seeding.
    pub referential_file: Option<PathBuf>,
    /// Upload ledger of the standalone watcher (`LEDGER_FILE`, standalone only). Default:
    /// `uploaded.json` next to `archive_dir` (see [`Config::ledger_path`]).
    pub ledger_file: Option<PathBuf>,
    /// Hero portraits + map images vendored here at startup (self-sufficient,
    /// deterministic — no runtime dependency on HotsPatchNotes), served on `/images`.
    pub images_dir: PathBuf,
    /// Per-file cap when fetching a Blizzard patch-note image (box only; see
    /// `refdata::patchimg`). Checked against `Content-Length` and the bytes actually streamed.
    pub patch_image_max_file_bytes: u64,
    /// Total bound on `images_dir/patch-images` (a bounded cache, LRU-evicted — unlike the rest
    /// of `images_dir`, which is permanent and never evicted).
    pub patch_image_cache_max_bytes: u64,
    /// Baked/committed in-game minimaps (`assets/minimaps`), copied into `images_dir/minimaps`
    /// at startup (idempotent) → served on `/images/minimaps`. No runtime fetch.
    pub minimaps_bundle_dir: PathBuf,
    /// Outgoing webhook (Discord/ntfy/generic) notified at each new patch. Missing = no notification.
    pub patch_webhook_url: Option<String>,
}

impl Config {
    pub fn from_env() -> Result<Config, String> {
        let var = |k: &str| std::env::var(k).map_err(|_| format!("variable {k} missing"));
        let standalone = std::env::var("STANDALONE").is_ok_and(|v| v == "1");
        Ok(Config {
            database_url: var("DATABASE_URL")?,
            bind_addr: std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8088".into()),
            archive_dir: PathBuf::from(
                std::env::var("ARCHIVE_DIR").unwrap_or_else(|_| "./.archive".into()),
            ),
            raw_cache_dir: PathBuf::from(
                std::env::var("RAW_CACHE_DIR").unwrap_or_else(|_| "./.raw-cache".into()),
            ),
            raw_cache_max_bytes: resolve_raw_cache_max_bytes(
                std::env::var("RAW_CACHE_MAX_BYTES").ok().as_deref(),
                standalone,
            ),
            admin_token: std::env::var("ADMIN_TOKEN").ok().filter(|s| !s.is_empty()),
            web_dir: std::env::var("WEB_DIR")
                .ok()
                .map(PathBuf::from)
                .filter(|p| p.is_dir()),
            azure_push_url: std::env::var("AZURE_PUSH_URL")
                .ok()
                .filter(|s| !s.is_empty()),
            azure_push_token: std::env::var("AZURE_PUSH_TOKEN")
                .ok()
                .filter(|s| !s.is_empty()),
            refdata_url: match std::env::var("REFDATA_URL") {
                Ok(v) if v.is_empty() => None,
                Ok(v) => Some(v),
                Err(_) => Some(crate::refdata::load::DEFAULT_URL.to_string()),
            },
            standalone,
            referential_file: std::env::var("REFERENTIAL_FILE")
                .ok()
                .filter(|s| !s.is_empty())
                .map(PathBuf::from),
            ledger_file: std::env::var("LEDGER_FILE")
                .ok()
                .filter(|s| !s.is_empty())
                .map(PathBuf::from),
            images_dir: PathBuf::from(
                std::env::var("IMAGES_DIR").unwrap_or_else(|_| "./.images".into()),
            ),
            patch_image_max_file_bytes: std::env::var("PATCH_IMAGE_MAX_FILE_BYTES")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(8 * 1024 * 1024),
            patch_image_cache_max_bytes: std::env::var("PATCH_IMAGE_CACHE_MAX_BYTES")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(200 * 1024 * 1024),
            minimaps_bundle_dir: PathBuf::from(
                std::env::var("MINIMAPS_BUNDLE_DIR").unwrap_or_else(|_| "assets/minimaps".into()),
            ),
            patch_webhook_url: std::env::var("PATCH_WEBHOOK_URL")
                .ok()
                .filter(|s| !s.is_empty()),
        })
    }

    /// Data folder of the standalone install: the parent of `archive_dir` (the archive
    /// itself when it has no parent).
    pub fn data_dir(&self) -> PathBuf {
        match self.archive_dir.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => self.archive_dir.clone(),
        }
    }

    /// Where the archived file of a row (`uploads.archived_path`, `scouting_games.archived_path`)
    /// is now. New rows hold a path relative to `ARCHIVE_DIR` ([`Config::archive_entry`],
    /// [`Config::scouting_entry`]); older rows hold the absolute path of the PC (or box) that
    /// archived them. An absolute path that exists under `ARCHIVE_DIR` is used as is (no row can
    /// point outside the archive, e.g. a crafted backup); otherwise the file is looked up
    /// by its name under the current archive (`scouting/` kept), whatever the separator: a
    /// backup restored on another PC or user profile keeps working without rewriting rows.
    pub fn archived_file(&self, stored: &str) -> PathBuf {
        let path = Path::new(stored);
        // `starts_with` compares components without normalising, so `<archive>/../x` would
        // pass: refuse any `.`/`..` component before trusting the stored absolute path
        let plain = path.components().all(|c| {
            !matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        });
        if plain && path.is_absolute() && path.starts_with(&self.archive_dir) && path.exists() {
            return path.to_path_buf();
        }
        let mut parts = stored.rsplit(['/', '\\']).filter(|p| !p.is_empty());
        let name = parts.next().unwrap_or_default();
        // never outside the archive: no `.`/`..`, no drive prefix (`X:name` would replace the
        // root in `join`); such a row points at the archive folder itself, which no reader opens
        if name.is_empty() || name == "." || name == ".." || name.contains(':') {
            return self.archive_dir.clone();
        }
        match parts.next() {
            Some(SCOUTING_DIR) => self.archive_dir.join(SCOUTING_DIR).join(name),
            _ => self.archive_dir.join(name),
        }
    }

    /// `archived_path` written for an upload whose content hash is `hash` (relative to
    /// `ARCHIVE_DIR`).
    pub fn archive_entry(hash: &str) -> String {
        format!("{hash}.StormReplay")
    }

    /// `archived_path` written for a scouting replay whose content hash is `hash` (relative to
    /// `ARCHIVE_DIR`).
    pub fn scouting_entry(hash: &str) -> String {
        format!("{SCOUTING_DIR}/{hash}.StormReplay")
    }

    /// Upload ledger file: `LEDGER_FILE`, otherwise `<data_dir>/uploaded.json`.
    pub fn ledger_path(&self) -> PathBuf {
        self.ledger_file
            .clone()
            .unwrap_or_else(|| self.data_dir().join("uploaded.json"))
    }

    /// Cross-field checks. Standalone mode must never listen beyond the loopback interface.
    pub fn validate(&self) -> Result<(), String> {
        if self.standalone {
            let loopback = self
                .bind_addr
                .parse::<std::net::SocketAddr>()
                // Exactly the addresses the Host guard accepts (`127.0.0.1`, `[::1]`):
                // another 127/8 address would make every in-process upload a 403.
                .is_ok_and(|a| {
                    a.ip() == std::net::IpAddr::from([127, 0, 0, 1])
                        || a.ip() == std::net::Ipv6Addr::LOCALHOST
                });
            if !loopback {
                return Err("standalone mode requires a loopback BIND_ADDR".into());
            }
        }
        Ok(())
    }
}

/// Runtime resource & concurrency limits tuned for low-RAM PCs and small VPSes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceLimits {
    /// Maximum Postgres pool connections (`DB_MAX_CONNECTIONS`, clamped `2..=64`).
    /// Default: `8` in standalone mode, `16` in box mode.
    pub db_max_connections: u32,
    /// Maximum concurrent CPU replay parses (`PARSE_CONCURRENCY`, clamped `1..=32`).
    /// Default: `(cores / 2).clamp(1, 4)` in standalone mode so backfill/reprocess never starves
    /// HotS or OBS on a 2–4 core PC; `cores.clamp(1, 16)` in box mode.
    pub parse_concurrency: usize,
    /// When `true` (`INSIGHTS_LAZY=1`/`true`), skips eager startup `insights::cache::warm_up` so
    /// small VPSes boot at ~11 MiB RSS and load the corpus on first `/insights` or `/sessions` hit.
    pub insights_lazy: bool,
}

impl ResourceLimits {
    pub fn from_env(standalone: bool) -> Self {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        Self {
            db_max_connections: resolve_db_max_connections(
                std::env::var("DB_MAX_CONNECTIONS").ok().as_deref(),
                standalone,
            ),
            parse_concurrency: resolve_parse_concurrency(
                std::env::var("PARSE_CONCURRENCY").ok().as_deref(),
                standalone,
                cores,
            ),
            insights_lazy: resolve_insights_lazy(
                std::env::var("INSIGHTS_LAZY").ok().as_deref(),
                standalone,
            ),
        }
    }
}

/// Default `RAW_CACHE_MAX_BYTES` in standalone mode (512 MiB).
pub const STANDALONE_RAW_CACHE_MAX_BYTES: u64 = 512 * 1024 * 1024;
/// Default `RAW_CACHE_MAX_BYTES` in box mode (5 GiB).
pub const BOX_RAW_CACHE_MAX_BYTES: u64 = 5 * 1024 * 1024 * 1024;

/// Resolves `RAW_CACHE_MAX_BYTES` (default 512 MiB standalone, 5 GiB box).
pub fn resolve_raw_cache_max_bytes(raw: Option<&str>, standalone: bool) -> u64 {
    let default = if standalone {
        STANDALONE_RAW_CACHE_MAX_BYTES
    } else {
        BOX_RAW_CACHE_MAX_BYTES
    };
    raw.and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(default)
}

/// Resolves `DB_MAX_CONNECTIONS` (default `8` standalone, `16` box; clamped `2..=64`).
pub fn resolve_db_max_connections(raw: Option<&str>, standalone: bool) -> u32 {
    let default = if standalone { 8 } else { 16 };
    raw.and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(default)
        .clamp(2, 64)
}

/// Resolves `PARSE_CONCURRENCY` (default `(cores / 2).clamp(1, 4)` standalone, `cores.clamp(1, 16)`
/// box; explicit values clamped `1..=32`).
pub fn resolve_parse_concurrency(raw: Option<&str>, standalone: bool, cores: usize) -> usize {
    if let Some(n) = raw.and_then(|s| s.trim().parse::<usize>().ok()) {
        return n.clamp(1, 32);
    }
    if standalone {
        (cores / 2).clamp(1, 4)
    } else {
        cores.clamp(1, 16)
    }
}

/// Resolves `INSIGHTS_LAZY` (`1`/`true` → lazy, `0`/`false` → eager, case-insensitive;
/// when unset, defaults to `true` in standalone mode and `false` in box mode).
pub fn resolve_insights_lazy(raw: Option<&str>, standalone: bool) -> bool {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) if v == "1" || v.eq_ignore_ascii_case("true") => true,
        Some(v) if v == "0" || v.eq_ignore_ascii_case("false") => false,
        _ => standalone,
    }
}

/// Resolves `TOKIO_WORKER_THREADS` (clamped `1..=16`; default `cores.clamp(1, 2)` in standalone
/// mode, `cores.clamp(1, 8)` in box mode).
pub fn resolve_tokio_worker_threads(raw: Option<&str>, standalone: bool, cores: usize) -> usize {
    if let Some(n) = raw.and_then(|s| s.trim().parse::<usize>().ok()) {
        return n.clamp(1, 16);
    }
    if standalone {
        cores.clamp(1, 2)
    } else {
        cores.clamp(1, 8)
    }
}

/// Tokio `max_blocking_threads` cap (`8` in standalone mode, `16` in box mode).
pub const fn tokio_max_blocking_threads(standalone: bool) -> usize {
    if standalone {
        8
    } else {
        16
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn cfg(bind: &str, standalone: bool) -> Config {
        Config {
            database_url: String::new(),
            bind_addr: bind.into(),
            archive_dir: PathBuf::new(),
            raw_cache_dir: PathBuf::new(),
            raw_cache_max_bytes: 0,
            admin_token: None,
            web_dir: None,
            azure_push_url: None,
            azure_push_token: None,
            refdata_url: None,
            standalone,
            referential_file: None,
            ledger_file: None,
            images_dir: PathBuf::new(),
            patch_image_max_file_bytes: 0,
            patch_image_cache_max_bytes: 0,
            minimaps_bundle_dir: PathBuf::new(),
            patch_webhook_url: None,
        }
    }

    #[test]
    fn archived_file_never_follows_parent_components_out_of_the_archive() {
        let dir = std::env::temp_dir().join(format!("sc-arch-{}", std::process::id()));
        let archive = dir.join("archive");
        std::fs::create_dir_all(&archive).unwrap();
        std::fs::write(dir.join("secret.txt"), b"x").unwrap();
        let mut c = cfg("127.0.0.1:0", true);
        c.archive_dir = archive.clone();
        let crafted = archive.join("..").join("secret.txt");
        let got = c.archived_file(&crafted.to_string_lossy());
        assert!(got.starts_with(&archive), "{got:?}");
        assert!(!got
            .components()
            .any(|x| x == std::path::Component::ParentDir));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn standalone_rejects_non_loopback_bind() {
        assert_eq!(
            cfg("0.0.0.0:8088", true).validate(),
            Err("standalone mode requires a loopback BIND_ADDR".to_string())
        );
        assert!(cfg("127.0.0.1:0", true).validate().is_ok());
        assert!(cfg("[::1]:8088", true).validate().is_ok());
        assert!(cfg("not-an-address", true).validate().is_err());
        // loopback, but not a Host the guard accepts
        assert!(cfg("127.0.0.2:8088", true).validate().is_err());
    }

    #[test]
    fn ledger_defaults_next_to_the_archive() {
        let mut c = cfg("127.0.0.1:0", true);
        c.archive_dir = PathBuf::from("data").join("archive");
        assert_eq!(c.data_dir(), PathBuf::from("data"));
        assert_eq!(c.ledger_path(), PathBuf::from("data").join("uploaded.json"));
        c.ledger_file = Some(PathBuf::from("elsewhere.json"));
        assert_eq!(c.ledger_path(), PathBuf::from("elsewhere.json"));
    }

    /// Archived replays are found under the current `ARCHIVE_DIR` whatever path a row holds:
    /// relative (written since the standalone app), or absolute from another PC or user
    /// profile (a restored backup).
    #[test]
    fn archived_paths_resolve_under_the_current_archive() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = cfg("127.0.0.1:0", true);
        c.archive_dir = tmp.path().join("archive");
        std::fs::create_dir_all(&c.archive_dir).unwrap();
        let a = c.archive_dir.clone();
        assert_eq!(c.archived_file("ab.StormReplay"), a.join("ab.StormReplay"));
        assert_eq!(
            c.archived_file("scouting/cd.StormReplay"),
            a.join("scouting").join("cd.StormReplay")
        );
        // another PC's absolute paths (Windows and Unix spellings), missing here
        assert_eq!(
            c.archived_file(
                r"C:\Users\Old\AppData\Local\com.matella.stormcodex\archive\ab.StormReplay"
            ),
            a.join("ab.StormReplay")
        );
        assert_eq!(
            c.archived_file(
                r"C:\Users\Old\AppData\Local\com.matella.stormcodex\archive\scouting\cd.StormReplay"
            ),
            a.join("scouting").join("cd.StormReplay")
        );
        assert_eq!(
            c.archived_file("/data/archive/scouting/cd.StormReplay"),
            a.join("scouting").join("cd.StormReplay")
        );
        // an absolute path that exists inside the archive is kept (the box's rows)
        let inside = a.join("kept.StormReplay");
        std::fs::write(&inside, b"x").unwrap();
        let stored = inside.to_string_lossy().into_owned();
        assert_eq!(c.archived_file(&stored), inside);
        // one outside it is never opened (a crafted row in an imported backup): looked up by
        // name under the archive instead
        let elsewhere = tmp.path().join("secret.StormReplay");
        std::fs::write(&elsewhere, b"x").unwrap();
        let stored = elsewhere.to_string_lossy().into_owned();
        assert_eq!(c.archived_file(&stored), a.join("secret.StormReplay"));
        // nothing escapes the archive: a drive-relative name, `..`, an empty name
        for bad in ["X:secret.StormReplay", r"C:\a\X:b", "..", "a/..", ""] {
            assert!(
                c.archived_file(bad).starts_with(&a),
                "{bad} -> {:?}",
                c.archived_file(bad)
            );
        }
        // what is stored for new files
        assert_eq!(Config::archive_entry("ab"), "ab.StormReplay");
        assert_eq!(Config::scouting_entry("cd"), "scouting/cd.StormReplay");
    }

    #[test]
    fn non_standalone_allows_any_bind() {
        assert!(cfg("0.0.0.0:8088", false).validate().is_ok());
    }

    #[test]
    fn resource_limits_defaults_and_clamping() {
        // DB_MAX_CONNECTIONS: standalone=8, box=16, clamped 2..=64
        assert_eq!(resolve_db_max_connections(None, true), 8);
        assert_eq!(resolve_db_max_connections(None, false), 16);
        assert_eq!(resolve_db_max_connections(Some("6"), false), 6);
        assert_eq!(resolve_db_max_connections(Some("0"), true), 2);
        assert_eq!(resolve_db_max_connections(Some("1"), false), 2);
        assert_eq!(resolve_db_max_connections(Some("999"), false), 64);
        assert_eq!(resolve_db_max_connections(Some("bogus"), true), 8);

        // PARSE_CONCURRENCY: standalone=(cores/2).clamp(1,4), box=cores.clamp(1,16)
        assert_eq!(resolve_parse_concurrency(None, true, 1), 1);
        assert_eq!(resolve_parse_concurrency(None, true, 2), 1);
        assert_eq!(resolve_parse_concurrency(None, true, 4), 2);
        assert_eq!(resolve_parse_concurrency(None, true, 8), 4);
        assert_eq!(resolve_parse_concurrency(None, true, 16), 4);
        assert_eq!(resolve_parse_concurrency(None, false, 1), 1);
        assert_eq!(resolve_parse_concurrency(None, false, 8), 8);
        assert_eq!(resolve_parse_concurrency(None, false, 32), 16);
        assert_eq!(resolve_parse_concurrency(Some("1"), false, 8), 1);
        assert_eq!(resolve_parse_concurrency(Some("0"), false, 8), 1);
        assert_eq!(resolve_parse_concurrency(Some("99"), false, 8), 32);
        assert_eq!(resolve_parse_concurrency(Some("nope"), true, 4), 2);

        // RAW_CACHE_MAX_BYTES: standalone=512 MiB, box=5 GiB, explicit overrides both
        assert_eq!(
            resolve_raw_cache_max_bytes(None, true),
            STANDALONE_RAW_CACHE_MAX_BYTES
        );
        assert_eq!(
            resolve_raw_cache_max_bytes(None, false),
            BOX_RAW_CACHE_MAX_BYTES
        );
        assert_eq!(
            resolve_raw_cache_max_bytes(Some("1048576"), true),
            1_048_576
        );
        assert_eq!(
            resolve_raw_cache_max_bytes(Some("bogus"), true),
            STANDALONE_RAW_CACHE_MAX_BYTES
        );

        // INSIGHTS_LAZY: standalone defaults true, box defaults false, explicit 0/false/1/true overrides
        assert!(!resolve_insights_lazy(None, false));
        assert!(resolve_insights_lazy(None, true));
        assert!(!resolve_insights_lazy(Some(""), false));
        assert!(resolve_insights_lazy(Some(""), true));
        assert!(!resolve_insights_lazy(Some("0"), false));
        assert!(!resolve_insights_lazy(Some("0"), true));
        assert!(!resolve_insights_lazy(Some("false"), false));
        assert!(!resolve_insights_lazy(Some("FALSE"), true));
        assert!(resolve_insights_lazy(Some("1"), false));
        assert!(resolve_insights_lazy(Some("1"), true));
        assert!(resolve_insights_lazy(Some("true"), false));
        assert!(resolve_insights_lazy(Some("TRUE"), false));
        assert!(resolve_insights_lazy(Some(" True "), false));

        // TOKIO_WORKER_THREADS: standalone=cores.clamp(1,2), box=cores.clamp(1,8), explicit clamped 1..=16
        assert_eq!(resolve_tokio_worker_threads(None, true, 1), 1);
        assert_eq!(resolve_tokio_worker_threads(None, true, 4), 2);
        assert_eq!(resolve_tokio_worker_threads(None, true, 16), 2);
        assert_eq!(resolve_tokio_worker_threads(None, false, 1), 1);
        assert_eq!(resolve_tokio_worker_threads(None, false, 4), 4);
        assert_eq!(resolve_tokio_worker_threads(None, false, 16), 8);
        assert_eq!(resolve_tokio_worker_threads(Some("0"), true, 4), 1);
        assert_eq!(resolve_tokio_worker_threads(Some("6"), true, 4), 6);
        assert_eq!(resolve_tokio_worker_threads(Some("99"), false, 4), 16);
        assert_eq!(resolve_tokio_worker_threads(Some("bad"), true, 8), 2);
        assert_eq!(tokio_max_blocking_threads(true), 8);
        assert_eq!(tokio_max_blocking_threads(false), 16);
    }
}
