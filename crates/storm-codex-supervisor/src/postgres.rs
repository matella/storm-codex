//! Lifecycle of the bundled Postgres 17 cluster: init, stale-lock cleanup, start/stop,
//! database creation, dump/restore. Every tool is run with `std::process::Command` (no shell)
//! from `bin_dir`; on Windows no console window is shown.
//!
//! Paths: every path given to a tool, the executable included, goes through `ToolPaths`
//! (`toolpath.rs`), which rewrites what the narrow-char tools cannot read.
//!
//! Authentication: `initdb` sets `scram-sha-256` for every connection, with a random password
//! generated once and stored in `pg-password` next to (not inside) the cluster directory. The
//! password is a secret: it is passed to child tools through `PGPASSWORD`, never as an
//! argument, and never appears in errors or logs.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use crate::toolpath::{ToolPathError, ToolPaths};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Postgres major version the bundled binaries and the data directory must share.
pub const PG_MAJOR: &str = "17";
/// Database used by the Storm Codex server; `dump`/`restore` operate on it.
pub const APP_DATABASE: &str = "storm_codex";
/// Superuser created by `initdb` (password auth, loopback only).
const PG_USER: &str = "storm";
/// Non-superuser role an imported (untrusted) dump's **data** is restored as, created afresh
/// for each import with its own random password and dropped right after the restore: `INSERT`
/// on the app tables and `UPDATE` on their sequences in the staging database, nothing else (no
/// ownership, no `CREATE`, no `TEMP`, member of no role).
pub const IMPORT_ROLE: &str = "storm_import";
/// Database an import is restored into before it replaces [`APP_DATABASE`].
pub const STAGING_DATABASE: &str = "storm_codex_import";
/// Name the replaced app database has between the swap and its removal.
pub const PREVIOUS_DATABASE: &str = "storm_codex_previous";
/// The migration ledger of the server (sqlx).
pub const MIGRATIONS_TABLE: &str = "_sqlx_migrations";

/// Runs the app's own migrations on a database URL (a secret), up to a version (inclusive;
/// all with `None`). In production: the server binary's `migrate [--to <version>]`. A version
/// newer than the app's must fail with a message saying so.
pub type Migrate<'a> = &'a dyn Fn(&str, Option<i64>) -> Result<(), String>;

/// Archive entry kinds (`pg_restore -l`) an imported dump may hold: data only (table rows and
/// sequence values) plus the encoding / search-path header entries. Any schema object
/// (table, function, type, domain, trigger, ...) refuses the file before anything runs.
const ALLOWED_TOC_KINDS: &[&str] = &[
    "ENCODING",
    "STDSTRINGS",
    "SEARCHPATH",
    "TABLE DATA",
    "SEQUENCE SET",
];

/// Name of the password file, a sibling of the cluster directory.
const PASSWORD_FILE: &str = "pg-password";
/// Random bytes in the generated password (hex-encoded: 64 characters).
const PASSWORD_BYTES: usize = 32;
/// Conservative, fully durable Postgres 17 startup flags for the bundled desktop cluster:
/// keeps idle RAM low while HotS + OBS are running and avoids LLVM JIT CPU/memory spikes.
/// Durability (`synchronous_commit = on`, `fsync = on`) is intentionally preserved.
const DESKTOP_PG_OPTIONS: &str = "-c listen_addresses=127.0.0.1 \
    -c shared_buffers=32MB \
    -c work_mem=4MB \
    -c maintenance_work_mem=32MB \
    -c max_connections=25 \
    -c jit=off \
    -c max_parallel_workers=2 \
    -c max_parallel_workers_per_gather=1";

/// Size threshold above which `postgres.log` is rotated to `postgres.prev.log` before start
/// so repeated restarts cannot grow the log file without bound.
const MAX_POSTGRES_LOG_BYTES: u64 = 5 * 1024 * 1024;

/// Seconds `pg_ctl` waits for start/stop.
const PG_CTL_TIMEOUT_SECS: u64 = 60;
/// Ceiling for `pg_ctl` itself (its own `-t` plus margin).
const PG_CTL_LIMIT: Duration = Duration::from_secs(PG_CTL_TIMEOUT_SECS + 30);
/// Ceiling for quick client commands (psql, createdb).
const CLIENT_LIMIT: Duration = Duration::from_secs(60);
/// Ceiling for `pg_dump` / `pg_restore`.
const DUMP_LIMIT: Duration = Duration::from_secs(30 * 60);
/// libpq connection timeout given to every client tool (seconds).
const CONNECT_TIMEOUT_SECS: &str = "10";
/// Inherited libpq/server variables that could redirect or alter our commands.
const PG_ENV_VARS: &[&str] = &[
    "PGDATA",
    "PGHOST",
    "PGHOSTADDR",
    "PGPORT",
    "PGUSER",
    "PGDATABASE",
    "PGPASSWORD",
    "PGPASSFILE",
    "PGSERVICE",
    "PGSERVICEFILE",
    "PGOPTIONS",
    "PGSSLMODE",
    "PGTZ",
    "PGCLIENTENCODING",
    "PGCONNECT_TIMEOUT",
];

#[derive(Debug, thiserror::Error)]
pub enum PgError {
    #[error("Postgres binary not found: {0}")]
    MissingBinary(PathBuf),
    #[error(
        "data directory {data_dir} belongs to Postgres {found}, but the bundled Postgres is {PG_MAJOR}"
    )]
    WrongMajorVersion { data_dir: PathBuf, found: String },
    #[error("`{command}` failed ({status}): {stderr}")]
    CommandFailed {
        command: String,
        status: String,
        stderr: String,
    },
    #[error("`{command}` timed out: {detail}")]
    Timeout { command: String, detail: String },
    #[error("the backup cannot be imported: {0}")]
    IncompatibleBackup(String),
    #[error("migrating the imported database failed: {0}")]
    Migrate(String),
    #[error("invalid database name {0:?} (allowed: lowercase letters, digits, underscore)")]
    InvalidDatabaseName(String),
    /// The password file exists but does not hold a hex password (its content is not shown).
    #[error("invalid Postgres password file {0}")]
    InvalidPasswordFile(PathBuf),
    #[error("could not generate a random password: {0}")]
    Random(String),
    #[error("could not initialize Postgres process inspection: {0}")]
    ProcessInspection(#[source] sysinfo::Error),
    #[error("could not determine whether PID {0} belongs to this Postgres cluster; postmaster.pid was preserved")]
    UnknownPostmaster(u32),
    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    ToolPath(#[from] ToolPathError),
    /// An imported dump holds objects the app never creates (refused, nothing changed).
    #[error("the backup's database holds objects Storm Codex never creates: {0}")]
    UnsafeDump(String),
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> PgError + '_ {
    move |source| PgError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// What `postmaster.pid` says about the cluster.
#[derive(Debug, PartialEq, Eq)]
enum PidFile {
    Absent,
    /// Names a live postmaster running our binary on our data directory.
    Ours,
    /// The process may be alive, but its ownership could not be established.
    Unknown(u32),
    /// Dead PID, unreadable content, or a PID reused by another process (including another
    /// Postgres): never signalled, safe to delete.
    Stale,
}

/// A Postgres cluster in `data_dir`, run by the binaries in `bin_dir`, listening on
/// 127.0.0.1:`port` only.
#[derive(Debug, Clone)]
pub struct Postgres {
    bin_dir: PathBuf,
    data_dir: PathBuf,
    port: u16,
    tool_paths: ToolPaths,
}

impl Postgres {
    pub fn new(bin_dir: PathBuf, data_dir: PathBuf, port: u16) -> Self {
        Self {
            bin_dir,
            data_dir,
            port,
            tool_paths: ToolPaths::system(),
        }
    }

    /// Replaces how paths are rewritten for the Postgres tools (tests and diagnosis; the
    /// default is [`ToolPaths::system`]).
    pub fn with_tool_paths(mut self, tool_paths: ToolPaths) -> Self {
        self.tool_paths = tool_paths;
        self
    }

    /// `path` in a form Postgres' narrow-char tools can read (see `toolpath.rs`).
    fn tool_path(&self, path: &Path) -> Result<PathBuf, PgError> {
        Ok(self.tool_paths.map(path)?)
    }

    /// The executable `path` in a form a tool can both be started by and derive `share/` from
    /// (see `toolpath.rs`): all-ASCII, because `initdb` puts that `share/` path into the SQL the
    /// bootstrap backend reads as UTF-8.
    fn tool_exe(&self, path: &Path) -> Result<PathBuf, PgError> {
        Ok(self.tool_paths.map_tool(path)?)
    }

    /// Runs `initdb` unless the data directory already holds a cluster. Refuses a cluster of
    /// another major version (checked before any binary is needed). On first init a random
    /// password is generated (or an existing password file reused) and set for `storm`.
    ///
    /// Crash-safe: `initdb` writes `PG_VERSION` early, so the cluster is built in a sibling
    /// staging folder (`<data dir>.init`, wiped first if a previous attempt was interrupted)
    /// and renamed into place only once complete. A data directory that holds `PG_VERSION`
    /// is therefore always a finished cluster.
    pub fn init_if_needed(&self) -> Result<(), PgError> {
        if self.check_version()? {
            return Ok(());
        }
        let initdb = self.command("initdb")?;
        let pw_path = self.ensure_password_file()?;
        let staging = self.staging_dir();
        match std::fs::remove_dir_all(&staging) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(io_err(&staging)(e)),
            _ => {}
        }
        // Created empty (initdb accepts it) so the tool path can be mapped (8.3 names need an
        // existing path).
        std::fs::create_dir_all(&staging).map_err(io_err(&staging))?;
        let mut cmd = initdb;
        cmd.arg("-D")
            .arg(self.tool_path(&staging)?)
            .args([
                "-U",
                PG_USER,
                "-A",
                "scram-sha-256",
                "-E",
                "UTF8",
                "--locale=C",
            ])
            .arg(format!("--pwfile={}", self.tool_path(&pw_path)?.display()));
        run(&mut cmd, "initdb", CLIENT_LIMIT)?;
        // No Unix-domain socket: the server is reached over TCP loopback only.
        let conf = staging.join("postgresql.conf");
        let mut text = std::fs::read_to_string(&conf).map_err(io_err(&conf))?;
        text.push_str(
            "\n# Storm Codex standalone\nlisten_addresses = '127.0.0.1'\nunix_socket_directories = ''\n",
        );
        std::fs::write(&conf, text).map_err(io_err(&conf))?;
        // `DataDir::ensure` creates the cluster folder empty; rename cannot replace a folder.
        match std::fs::remove_dir(&self.data_dir) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(io_err(&self.data_dir)(e)),
            _ => {}
        }
        std::fs::rename(&staging, &self.data_dir).map_err(io_err(&self.data_dir))
    }

    /// Where [`init_if_needed`](Self::init_if_needed) builds the cluster before moving it in.
    fn staging_dir(&self) -> PathBuf {
        let mut name = self
            .data_dir
            .file_name()
            .map(std::ffi::OsStr::to_os_string)
            .unwrap_or_else(|| "pg".into());
        name.push(".init");
        self.data_dir.with_file_name(name)
    }

    /// Builds the `pg_ctl -o` server options string for loopback port `port`.
    fn start_options(port: u16) -> String {
        format!("-p {port} {DESKTOP_PG_OPTIONS}")
    }

    /// Removes `postmaster.pid` when its PID is dead or belongs to another process.
    /// Preserves the file when process ownership cannot be established.
    pub fn clean_stale(&self) -> Result<(), PgError> {
        if self.pid_file_state()? == PidFile::Stale {
            self.remove_pid_file()?;
        }
        Ok(())
    }

    /// Starts the server (`pg_ctl start -w`), logging to `<data root>/logs/postgres.log`.
    /// A stale pid file is removed first; our own server, if already running, is restarted so
    /// it uses `port`.
    pub fn start(&self) -> Result<(), PgError> {
        self.check_version()?;
        match self.pid_file_state()? {
            PidFile::Absent => {}
            PidFile::Stale => self.remove_pid_file()?,
            PidFile::Ours => self.stop()?,
            PidFile::Unknown(pid) => return Err(PgError::UnknownPostmaster(pid)),
        }
        let mut cmd = self.command("pg_ctl")?;
        let logs = self.logs_dir();
        std::fs::create_dir_all(&logs).map_err(io_err(&logs))?;
        // pg_ctl's own output goes to a file, not a pipe: the detached postmaster may inherit
        // the handles, and a pipe would then never reach EOF.
        let out_path = logs.join("pg_ctl.log");
        let out = File::create(&out_path).map_err(io_err(&out_path))?;
        let err = out.try_clone().map_err(io_err(&out_path))?;
        let pg_log = logs.join("postgres.log");
        rotate_log_if_large(&pg_log, MAX_POSTGRES_LOG_BYTES);

        cmd.args(["start", "-w", "-t", &PG_CTL_TIMEOUT_SECS.to_string(), "-D"])
            .arg(self.tool_path(&self.data_dir)?)
            .arg("-l")
            .arg(self.tool_path(&pg_log)?)
            .arg("-o")
            .arg(Self::start_options(self.port))
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err);
        let started = Instant::now();
        let child = cmd.spawn().map_err(io_err(&self.bin_dir))?;
        let status = wait_limited(child, "pg_ctl start", PG_CTL_LIMIT)?;
        if status.success() {
            return Ok(());
        }
        let detail = std::fs::read_to_string(&out_path).unwrap_or_default();
        Err(pg_ctl_error(
            "pg_ctl start",
            status.to_string(),
            detail,
            started.elapsed(),
        ))
    }

    /// Fast shutdown (`pg_ctl stop -m fast`). No-op when no server of this cluster runs; a
    /// stale pid file (including one naming a foreign process) is removed, never signalled.
    pub fn stop(&self) -> Result<(), PgError> {
        match self.pid_file_state()? {
            PidFile::Absent => return Ok(()),
            PidFile::Stale => return self.remove_pid_file(),
            PidFile::Ours => {}
            PidFile::Unknown(pid) => return Err(PgError::UnknownPostmaster(pid)),
        }
        let mut cmd = self.command("pg_ctl")?;
        cmd.args([
            "stop",
            "-m",
            "fast",
            "-w",
            "-t",
            &PG_CTL_TIMEOUT_SECS.to_string(),
            "-D",
        ])
        .arg(self.tool_path(&self.data_dir)?);
        let started = Instant::now();
        let out = output_limited(&mut cmd, "pg_ctl stop", PG_CTL_LIMIT)?;
        if out.status.success() {
            return Ok(());
        }
        // It died on its own meanwhile: nothing runs, which is what stop wants.
        match self.pid_file_state()? {
            PidFile::Absent => return Ok(()),
            PidFile::Stale => return self.remove_pid_file(),
            PidFile::Ours | PidFile::Unknown(_) => {}
        }
        Err(pg_ctl_error(
            "pg_ctl stop",
            out.status.to_string(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
            started.elapsed(),
        ))
    }

    /// Creates database `name` if it does not exist.
    pub fn ensure_database(&self, name: &str) -> Result<(), PgError> {
        validate_db_name(name)?;
        let mut cmd = self.client("psql")?;
        cmd.args(["-d", "postgres", "-X", "-q", "-t", "-A", "-c"])
            .arg(format!(
                "SELECT 1 FROM pg_database WHERE datname = '{name}'"
            ));
        if run(&mut cmd, "psql", CLIENT_LIMIT)?.trim() == "1" {
            return Ok(());
        }
        let mut cmd = self.client("createdb")?;
        cmd.arg(name);
        run(&mut cmd, "createdb", CLIENT_LIMIT).map(|_| ())
    }

    /// Connection URL for database `db` on loopback, with the generated password. The URL is a
    /// secret: do not log it. Without a readable password file (cluster not initialised yet)
    /// the URL has no password and connecting fails with an authentication error.
    pub fn database_url(&self, db: &str) -> String {
        match self.password() {
            Ok(pw) => format!("postgres://{PG_USER}:{pw}@127.0.0.1:{}/{db}", self.port),
            Err(_) => format!("postgres://{PG_USER}@127.0.0.1:{}/{db}", self.port),
        }
    }

    /// Dumps the **data** of [`APP_DATABASE`] in custom format (`pg_dump -Fc --data-only`, the
    /// migration ledger `_sqlx_migrations` included) to `out`. A backup never carries schema:
    /// on import the schema comes from the app's own migrations ([`stage_import`](Self::stage_import)).
    pub fn dump(&self, out: &Path) -> Result<(), PgError> {
        let mut cmd = self.client("pg_dump")?;
        cmd.args(["-d", APP_DATABASE, "-Fc", "--data-only", "-f"])
            .arg(self.tool_path(out)?);
        run(&mut cmd, "pg_dump", DUMP_LIMIT).map(|_| ())
    }

    /// Restores the data of an **untrusted** [`dump`](Self::dump) into [`STAGING_DATABASE`]
    /// without touching [`APP_DATABASE`] (the server may keep running). No schema object of
    /// the dump is ever used:
    /// 1. `pg_restore -l`: refused unless every entry is table data or a sequence value in
    ///    `public` (plus the encoding/search-path header entries); the dump's migration ledger
    ///    (`_sqlx_migrations`) is read as text and gives the database version `N`;
    /// 2. a fresh staging database (owned by the superuser) gets its schema from the app's own
    ///    migrations up to `N` (`migrate(url, Some(N))`: the server binary in production); a
    ///    backup from a newer app is refused by `migrate`; the resulting ledger must equal the
    ///    dump's (versions and checksums);
    /// 3. the rows the migrations seeded are truncated, and a fresh [`IMPORT_ROLE`] (its own
    ///    random password) gets `INSERT` on the app tables and `UPDATE` on their sequences,
    ///    nothing else (no ownership, no `CREATE` anywhere, no `TEMP`);
    /// 4. `pg_restore --data-only` connected **as that role**, one transaction, the checked
    ///    entries only (`-L`);
    /// 5. check: nothing owned by the role (large objects included), no database setting; then
    ///    the role is dropped (`DROP OWNED`, `DROP ROLE`);
    /// 6. `migrate(url, None)`: the remaining migrations bring an older backup forward.
    ///
    /// On any failure the staging database and the role are dropped.
    /// [`promote_import`](Self::promote_import) then swaps the staging database in.
    pub fn stage_import(&self, file: &Path, migrate: Migrate<'_>) -> Result<(), PgError> {
        self.stage_import_with_hook(file, migrate, &|_| {})
    }

    /// [`stage_import`](Self::stage_import) with `before_restore` called with the import
    /// role's connection URL (a secret) right before the restore: lets the tests act as that
    /// role, as SQL hidden in a dump entry would.
    #[doc(hidden)]
    pub fn stage_import_with_hook(
        &self,
        file: &Path,
        migrate: Migrate<'_>,
        before_restore: &dyn Fn(&str),
    ) -> Result<(), PgError> {
        let mut list_cmd = self.command("pg_restore")?;
        list_cmd.arg("-l").arg(self.tool_path(file)?);
        let list = run(&mut list_cmd, "pg_restore -l", CLIENT_LIMIT)?;
        let entries = toc_data_entries(&list).map_err(|r| PgError::UnsafeDump(r.join(", ")))?;
        let mut ledger_cmd = self.command("pg_restore")?;
        ledger_cmd
            .args(["--data-only", "-t", MIGRATIONS_TABLE, "-f", "-"])
            .arg(self.tool_path(file)?);
        let ledger = parse_ledger(&run(&mut ledger_cmd, "pg_restore -t", CLIENT_LIMIT)?)
            .map_err(PgError::IncompatibleBackup)?;
        let target = ledger.iter().map(|(v, _)| *v).max().ok_or_else(|| {
            PgError::IncompatibleBackup("the backup holds no database version".into())
        })?;
        let list_file = self.password_file().with_file_name("import.toc");
        let _ = std::fs::remove_file(&list_file);
        write_private(&list_file, &(entries.join("\n") + "\n")).map_err(io_err(&list_file))?;
        self.discard_import()?;
        let result = self.stage_checked(file, &list_file, &ledger, target, migrate, before_restore);
        let _ = std::fs::remove_file(&list_file);
        if result.is_err() {
            let _ = self.discard_import();
        }
        result
    }

    fn stage_checked(
        &self,
        file: &Path,
        list_file: &Path,
        ledger: &[(i64, String)],
        target: i64,
        migrate: Migrate<'_>,
        before_restore: &dyn Fn(&str),
    ) -> Result<(), PgError> {
        self.psql_postgres(&format!("CREATE DATABASE {STAGING_DATABASE}"))?;
        self.psql_postgres(&format!(
            "REVOKE ALL ON DATABASE {STAGING_DATABASE} FROM PUBLIC"
        ))?;
        let url = self.database_url(STAGING_DATABASE);
        migrate(&url, Some(target)).map_err(PgError::Migrate)?;
        let staged = parse_ledger_rows(&self.psql_in(
            STAGING_DATABASE,
            &format!(
                "SELECT version, pg_catalog.encode(checksum, 'hex') FROM public.{MIGRATIONS_TABLE} \
                 WHERE success ORDER BY version"
            ),
        )?)
        .map_err(PgError::IncompatibleBackup)?;
        if staged != ledger {
            return Err(PgError::IncompatibleBackup(format!(
                "the backup's database version ({target}) does not match this version of Storm \
                 Codex's migrations"
            )));
        }
        let password = random_hex()?;
        self.create_import_role(&password)?;
        // The rows the migrations seeded are replaced by the backup's.
        self.psql_in(
            STAGING_DATABASE,
            &format!(
                "DO $$ DECLARE t pg_catalog.text; BEGIN \
                   SELECT pg_catalog.string_agg(pg_catalog.format('%I.%I', schemaname, tablename), ', ') \
                     INTO t FROM pg_catalog.pg_tables \
                     WHERE schemaname = 'public' AND tablename <> '{MIGRATIONS_TABLE}'; \
                   IF t IS NOT NULL THEN EXECUTE 'TRUNCATE ' || t || ' RESTART IDENTITY CASCADE'; END IF; \
                 END $$; \
                 REVOKE CREATE ON SCHEMA public FROM PUBLIC; \
                 GRANT CONNECT ON DATABASE {STAGING_DATABASE} TO {IMPORT_ROLE}; \
                 GRANT USAGE ON SCHEMA public TO {IMPORT_ROLE}; \
                 GRANT INSERT ON ALL TABLES IN SCHEMA public TO {IMPORT_ROLE}; \
                 REVOKE INSERT ON public.{MIGRATIONS_TABLE} FROM {IMPORT_ROLE}; \
                 GRANT UPDATE ON ALL SEQUENCES IN SCHEMA public TO {IMPORT_ROLE}"
            ),
        )?;
        before_restore(&self.role_url(IMPORT_ROLE, &password, STAGING_DATABASE));
        let mut cmd = self.client_with("pg_restore", IMPORT_ROLE, &password)?;
        cmd.args([
            "-d",
            STAGING_DATABASE,
            "--data-only",
            "--no-owner",
            "--no-acl",
            "--exit-on-error",
            "--single-transaction",
            "-L",
        ])
        .arg(self.tool_path(list_file)?)
        .arg(self.tool_path(file)?);
        run(&mut cmd, "pg_restore", DUMP_LIMIT)?;
        self.check_staged()?;
        self.drop_import_role()?;
        migrate(&url, None).map_err(PgError::Migrate)
    }

    /// Check of the staging database: nothing owned by [`IMPORT_ROLE`] (a large object, or
    /// anything SQL hidden in a dump entry managed to create), no large object at all, no
    /// database-level setting.
    pub fn check_staged(&self) -> Result<(), PgError> {
        let found = self.psql_in(
            STAGING_DATABASE,
            &format!(
                "SELECT 'object owned by the import role: ' || \
                   COALESCE(pg_catalog.pg_describe_object(d.classid, d.objid, d.objsubid), \
                                       d.classid::pg_catalog.text) \
                   FROM pg_catalog.pg_shdepend d \
                   WHERE d.deptype = 'o' AND d.refobjid = \
                     (SELECT r.oid FROM pg_catalog.pg_roles r WHERE r.rolname = '{IMPORT_ROLE}') \
                 UNION ALL SELECT 'large object ' || m.oid::pg_catalog.text \
                   FROM pg_catalog.pg_largeobject_metadata m \
                 UNION ALL SELECT 'setting ' || pg_catalog.array_to_string(s.setconfig, ',') \
                   FROM pg_catalog.pg_db_role_setting s \
                   WHERE s.setdatabase = (SELECT db.oid FROM pg_catalog.pg_database db \
                                          WHERE db.datname = pg_catalog.current_database())"
            ),
        )?;
        let found: Vec<&str> = found
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if found.is_empty() {
            Ok(())
        } else {
            Err(PgError::UnsafeDump(found.join(", ")))
        }
    }

    /// True when a staged import exists (restored, not swapped in yet).
    pub fn staging_exists(&self) -> Result<bool, PgError> {
        let out = self.psql_in(
            "postgres",
            &format!("SELECT 1 FROM pg_catalog.pg_database WHERE datname = '{STAGING_DATABASE}'"),
        )?;
        Ok(out.trim() == "1")
    }

    /// Drops the staging database and the import role, if any.
    pub fn discard_import(&self) -> Result<(), PgError> {
        self.psql_postgres(&format!(
            "DROP DATABASE IF EXISTS {STAGING_DATABASE} WITH (FORCE)"
        ))?;
        self.psql_postgres(&format!("DROP ROLE IF EXISTS {IMPORT_ROLE}"))
    }

    /// Swaps the staged database in: the staging checks run again, then both renames in **one
    /// transaction** (afterwards either the staging database still exists and nothing changed,
    /// or it is the app database), then [`finish_import`](Self::finish_import). On an error,
    /// [`staging_exists`](Self::staging_exists) tells which side of the rename it happened on.
    /// Nothing may be connected to [`APP_DATABASE`] (stop the server first).
    pub fn promote_import(&self) -> Result<(), PgError> {
        self.psql_postgres(&format!("ALTER DATABASE {STAGING_DATABASE} RESET ALL"))?;
        self.check_staged()?;
        self.psql_postgres(&format!(
            "DROP DATABASE IF EXISTS {PREVIOUS_DATABASE} WITH (FORCE)"
        ))?;
        // One `-c` string with several statements runs as one transaction.
        self.psql_postgres(&format!(
            "ALTER DATABASE {APP_DATABASE} RENAME TO {PREVIOUS_DATABASE}; \
             ALTER DATABASE {STAGING_DATABASE} RENAME TO {APP_DATABASE}"
        ))?;
        self.finish_import()
    }

    /// After a promote (idempotent, also run by crash recovery): the replaced database and any
    /// leftover import role are dropped.
    pub fn finish_import(&self) -> Result<(), PgError> {
        self.psql_postgres(&format!(
            "DROP DATABASE IF EXISTS {PREVIOUS_DATABASE} WITH (FORCE)"
        ))?;
        self.psql_postgres(&format!("DROP ROLE IF EXISTS {IMPORT_ROLE}"))
    }

    /// Connection URL as `role` with `password`, on database `db`. Secret: do not log it.
    fn role_url(&self, role: &str, password: &str, db: &str) -> String {
        format!("postgres://{role}:{password}@127.0.0.1:{}/{db}", self.port)
    }

    /// Creates [`IMPORT_ROLE`] afresh with `password` (its own, random). The SQL goes through
    /// a private file (never the command line), and the session neither logs statements nor
    /// failing statements, so the password does not reach the server log.
    fn create_import_role(&self, password: &str) -> Result<(), PgError> {
        let attrs = "LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS NOINHERIT";
        let sql = format!(
            "SET log_statement = 'none';\n\
             SET log_min_error_statement = 'panic';\n\
             DROP ROLE IF EXISTS {IMPORT_ROLE};\n\
             CREATE ROLE {IMPORT_ROLE} WITH {attrs} PASSWORD '{password}';\n"
        );
        let path = self.password_file().with_file_name("import-role.sql");
        let _ = std::fs::remove_file(&path);
        write_private(&path, &sql).map_err(io_err(&path))?;
        let mut cmd = self.client("psql")?;
        cmd.args(["-d", "postgres", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-f"])
            .arg(self.tool_path(&path)?);
        let result = run(&mut cmd, "psql", CLIENT_LIMIT).map(|_| ());
        let _ = std::fs::remove_file(&path);
        result
    }

    /// Disables, strips and drops [`IMPORT_ROLE`] (its privileges in the staging database
    /// first). Idempotent.
    fn drop_import_role(&self) -> Result<(), PgError> {
        let exists = self.psql_in(
            "postgres",
            &format!("SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = '{IMPORT_ROLE}'"),
        )?;
        if exists.trim() != "1" {
            return Ok(());
        }
        self.psql_postgres(&format!("ALTER ROLE {IMPORT_ROLE} NOLOGIN PASSWORD NULL"))?;
        if self.staging_exists()? {
            self.psql_in(STAGING_DATABASE, &format!("DROP OWNED BY {IMPORT_ROLE}"))?;
        }
        self.psql_postgres(&format!("DROP ROLE {IMPORT_ROLE}"))
    }

    /// One `-c` string (several statements run as one transaction) on database `db`, as the
    /// superuser; returns the unaligned, tuples-only output.
    fn psql_in(&self, db: &str, sql: &str) -> Result<String, PgError> {
        let mut cmd = self.client("psql")?;
        cmd.args([
            "-d",
            db,
            "-X",
            "-q",
            "-t",
            "-A",
            "-v",
            "ON_ERROR_STOP=1",
            "-c",
        ])
        .arg(sql);
        run(&mut cmd, "psql", CLIENT_LIMIT)
    }

    /// One statement on the `postgres` maintenance database, as the superuser.
    fn psql_postgres(&self, sql: &str) -> Result<(), PgError> {
        let mut cmd = self.client("psql")?;
        cmd.args(["-d", "postgres", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-c"])
            .arg(sql);
        run(&mut cmd, "psql", CLIENT_LIMIT).map(|_| ())
    }

    fn pid_file(&self) -> PathBuf {
        self.data_dir.join("postmaster.pid")
    }

    fn password_file(&self) -> PathBuf {
        self.data_dir.with_file_name(PASSWORD_FILE)
    }

    /// `<data root>/logs`, the data root being the parent of the cluster directory
    /// (see `DataDir::pg` and `DataDir::logs`).
    fn logs_dir(&self) -> PathBuf {
        self.data_dir
            .parent()
            .unwrap_or(&self.data_dir)
            .join("logs")
    }

    /// `Ok(true)` when a cluster of the right major version exists, `Ok(false)` when there is
    /// none yet.
    fn check_version(&self) -> Result<bool, PgError> {
        let path = self.data_dir.join("PG_VERSION");
        match std::fs::read_to_string(&path) {
            Ok(v) if v.trim() == PG_MAJOR => Ok(true),
            Ok(v) => Err(PgError::WrongMajorVersion {
                data_dir: self.data_dir.clone(),
                found: v.trim().to_string(),
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(io_err(&path)(e)),
        }
    }

    /// Reads the password file (hex, trimmed).
    fn password(&self) -> Result<String, PgError> {
        let path = self.password_file();
        let text = std::fs::read_to_string(&path).map_err(io_err(&path))?;
        let pw = text.trim();
        if pw.is_empty() || !pw.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(PgError::InvalidPasswordFile(path));
        }
        Ok(pw.to_string())
    }

    /// Returns the password file, creating it with a fresh random password when absent.
    fn ensure_password_file(&self) -> Result<PathBuf, PgError> {
        let path = self.password_file();
        if path.exists() {
            self.password()?;
            return Ok(path);
        }
        let hex = random_hex()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io_err(parent))?;
        }
        write_private(&path, &hex).map_err(io_err(&path))?;
        Ok(path)
    }

    fn pid_file_state(&self) -> Result<PidFile, PgError> {
        let pid_file = self.pid_file();
        // Bytes, not a String: line 2 holds the data directory in the ANSI code page on
        // Windows, which is not UTF-8 for non-ASCII paths. Only the first line (ASCII PID) is used.
        let bytes = match std::fs::read(&pid_file) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(PidFile::Absent),
            Err(e) => return Err(io_err(&pid_file)(e)),
        };
        let Some(pid) = parse_pid(&bytes) else {
            return Ok(PidFile::Stale);
        };
        self.inspect_postmaster(pid)
    }

    fn remove_pid_file(&self) -> Result<(), PgError> {
        let pid_file = self.pid_file();
        match std::fs::remove_file(&pid_file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(io_err(&pid_file)(e)),
            _ => Ok(()),
        }
    }

    fn inspect_postmaster(&self, pid: u32) -> Result<PidFile, PgError> {
        let process_id = Pid::from_u32(pid);
        let mut sys = System::new().map_err(PgError::ProcessInspection)?;
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[process_id]),
            true,
            ProcessRefreshKind::nothing()
                .with_exe(UpdateKind::Always)
                .with_cmd(UpdateKind::Always),
        );
        let ownership = sys
            .process(process_id)
            .map_or(PidFile::Unknown(pid), |process| {
                // On Unix a terminated process waiting to be reaped (zombie/dead) still answers
                // `kill(pid, 0) == 0` with empty exe/cmd; treat it as confirmed dead.
                if matches!(
                    process.status(),
                    sysinfo::ProcessStatus::Zombie | sysinfo::ProcessStatus::Dead
                ) {
                    PidFile::Stale
                } else {
                    self.classify_postmaster(pid, process.exe(), process.cmd())
                }
            });
        if ownership != PidFile::Stale && process_confirmed_dead(pid) {
            return Ok(PidFile::Stale);
        }
        Ok(ownership)
    }

    fn classify_postmaster(
        &self,
        pid: u32,
        exe: Option<&Path>,
        command: &[std::ffi::OsString],
    ) -> PidFile {
        let Some(exe) = exe.filter(|path| !path.as_os_str().is_empty()) else {
            return PidFile::Unknown(pid);
        };
        let expected_name = format!("postgres{}", std::env::consts::EXE_SUFFIX);
        let expected_exe = self.bin_dir.join(&expected_name);
        // Accept any `postgres` binary name before verifying `-D <data_dir>`, so an orphaned
        // postmaster from a moved `.app` bundle (App Translocation or DMG move) is still
        // recognized as ours instead of having its live `postmaster.pid` unlinked.
        let is_postgres_exe = same_path(exe, &expected_exe)
            || exe
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(&expected_name));
        if !is_postgres_exe {
            return PidFile::Stale;
        }
        // pg_ctl always starts our postmaster with -D. A missing argument can mean the
        // command line could not be read, so require positive evidence either way.
        let Some(data_dir) = command.windows(2).find(|pair| pair[0] == "-D") else {
            return PidFile::Unknown(pid);
        };
        if same_path(Path::new(&data_dir[1]), &self.data_dir) {
            PidFile::Ours
        } else {
            PidFile::Stale
        }
    }

    /// A command for `tool` from `bin_dir`: inherited `PG*` variables removed, English
    /// messages, and on Windows no console window.
    fn command(&self, tool: &str) -> Result<Command, PgError> {
        let exe = self
            .bin_dir
            .join(format!("{tool}{}", std::env::consts::EXE_SUFFIX));
        if !exe.is_file() {
            return Err(PgError::MissingBinary(exe));
        }
        // The tool finds `share/` from its own (narrow) module path and `initdb` copies the
        // `share/` files through SQL read as UTF-8: start it by an all-ASCII path.
        let mut cmd = Command::new(self.tool_exe(&exe)?);
        for var in PG_ENV_VARS {
            cmd.env_remove(var);
        }
        cmd.env("LC_MESSAGES", "C");
        hide_console(&mut cmd);
        Ok(cmd)
    }

    /// A client tool for the server on loopback: never prompts (`-w`), password through
    /// `PGPASSWORD`, bounded connection time.
    fn client(&self, tool: &str) -> Result<Command, PgError> {
        self.client_as(tool, PG_USER)
    }

    /// [`client`](Self::client) connected as `role` (same generated password). The session's
    /// `search_path` is forced to `pg_catalog,pg_temp` (`PGOPTIONS`: a client startup option
    /// overrides `ALTER DATABASE/ROLE ... SET`), so an imported database's settings cannot
    /// make a superuser session resolve names to its objects.
    fn client_as(&self, tool: &str, role: &str) -> Result<Command, PgError> {
        self.client_with(tool, role, &self.password()?)
    }

    /// [`client_as`](Self::client_as) with an explicit password (the import role's own).
    fn client_with(&self, tool: &str, role: &str, password: &str) -> Result<Command, PgError> {
        let mut cmd = self.command(tool)?;
        cmd.env("PGOPTIONS", "-c search_path=pg_catalog,pg_temp")
            .env("PGPASSWORD", password)
            .env("PGCONNECT_TIMEOUT", CONNECT_TIMEOUT_SECS)
            .args(["-w", "-h", "127.0.0.1", "-p"])
            .arg(self.port.to_string())
            .args(["-U", role]);
        Ok(cmd)
    }
}

/// Writes `contents` to a new file readable by the current user only (Unix mode 0600; on
/// Windows the per-user data folder's ACL applies). Atomic: written to `<path>.tmp` (a
/// leftover from an interrupted write is replaced), synced, then renamed, so `path` is either
/// absent or complete. Fails if `path` already exists.
fn write_private(path: &Path, contents: &str) -> io::Result<()> {
    use std::io::Write;
    if path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "file already exists",
        ));
    }
    let mut tmp_name = path.as_os_str().to_os_string();
    tmp_name.push(".tmp");
    let tmp = PathBuf::from(tmp_name);
    match std::fs::remove_file(&tmp) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    f.write_all(contents.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// Compares two paths for identity: canonical forms when both resolve, otherwise a
/// normalised string comparison (`\` → `/`, no trailing slash, case-insensitive on Windows).
fn same_path(a: &Path, b: &Path) -> bool {
    if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return normalise(&ca) == normalise(&cb);
    }
    normalise(&std::path::absolute(a).unwrap_or_else(|_| a.to_path_buf()))
        == normalise(&std::path::absolute(b).unwrap_or_else(|_| b.to_path_buf()))
}

fn normalise(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/');
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s.to_string()
    }
}

#[cfg(windows)]
fn hide_console(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_cmd: &mut Command) {}

/// Best-effort rotation of `log` to `<stem>.prev.log` once it exceeds `max_bytes`.
fn rotate_log_if_large(log: &Path, max_bytes: u64) {
    let Ok(meta) = std::fs::metadata(log) else {
        return;
    };
    if meta.len() < max_bytes {
        return;
    }
    let prev = log.with_extension("prev.log");
    let _ = std::fs::remove_file(&prev);
    let _ = std::fs::rename(log, &prev);
}

/// Hard byte cap per pipe (stdout or stderr) in [`output_limited`]: prevents a crafted
/// `pg_dump -Fc` with high internal compression from OOM-crashing the desktop shell during
/// `pg_restore -l` or `pg_restore -t _sqlx_migrations`.
const MAX_OUTPUT_BYTES: usize = 32 << 20;

/// Waits for `child`, killing it and returning `Timeout` after `limit`.
fn wait_limited(child: Child, label: &str, limit: Duration) -> Result<ExitStatus, PgError> {
    wait_limited_capped(child, label, limit, None)
}

/// Waits for `child`, killing it on timeout or if `overflowed` is raised by a pipe reader.
fn wait_limited_capped(
    mut child: Child,
    label: &str,
    limit: Duration,
    overflowed: Option<&std::sync::atomic::AtomicBool>,
) -> Result<ExitStatus, PgError> {
    let deadline = Instant::now() + limit;
    loop {
        if overflowed.is_some_and(|f| f.load(std::sync::atomic::Ordering::Acquire)) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(PgError::CommandFailed {
                command: label.to_string(),
                status: "output limit exceeded".into(),
                stderr: format!("output exceeded the {MAX_OUTPUT_BYTES} B safety cap"),
            });
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(e) => return Err(io_err(Path::new(label))(e)),
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(PgError::Timeout {
                command: label.to_string(),
                detail: format!("no result after {} s, process killed", limit.as_secs()),
            });
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Runs `cmd` with captured output (bounded by [`MAX_OUTPUT_BYTES`] per pipe) and a wall-clock `limit`.
fn output_limited(cmd: &mut Command, label: &str, limit: Duration) -> Result<Output, PgError> {
    let program = PathBuf::from(cmd.get_program());
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(io_err(&program))?;
    let overflowed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let drain = |pipe: Option<Box<dyn Read + Send>>,
                 flag: std::sync::Arc<std::sync::atomic::AtomicBool>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(pipe) = pipe {
                let cap = (MAX_OUTPUT_BYTES as u64).saturating_add(1);
                let _ = pipe.take(cap).read_to_end(&mut buf);
                if buf.len() > MAX_OUTPUT_BYTES {
                    flag.store(true, std::sync::atomic::Ordering::Release);
                    buf.truncate(MAX_OUTPUT_BYTES);
                }
            }
            buf
        })
    };
    let stdout = drain(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
        std::sync::Arc::clone(&overflowed),
    );
    let stderr = drain(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
        std::sync::Arc::clone(&overflowed),
    );
    let status = wait_limited_capped(child, label, limit, Some(&overflowed))?;
    let stdout = stdout.join().unwrap_or_default();
    let stderr = stderr.join().unwrap_or_default();
    if overflowed.load(std::sync::atomic::Ordering::Acquire) {
        return Err(PgError::CommandFailed {
            command: label.to_string(),
            status: "output limit exceeded".into(),
            stderr: format!("output exceeded the {MAX_OUTPUT_BYTES} B safety cap"),
        });
    }
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Runs `cmd` to completion and returns its stdout, or `CommandFailed` with its stderr.
fn run(cmd: &mut Command, label: &str, limit: Duration) -> Result<String, PgError> {
    let out = output_limited(cmd, label, limit)?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Err(PgError::CommandFailed {
        command: label.to_string(),
        status: out.status.to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
    })
}

/// A failed `pg_ctl` is a `Timeout` when it used up its `-t` wait or says so ("did not start
/// in time" / "does not shut down"; messages are forced to English via `LC_MESSAGES=C`).
fn pg_ctl_error(command: &str, status: String, detail: String, elapsed: Duration) -> PgError {
    let detail = detail.trim().to_string();
    let timed_out = elapsed >= Duration::from_secs(PG_CTL_TIMEOUT_SECS)
        || detail.contains("in time")
        || detail.contains("does not shut down");
    if timed_out {
        PgError::Timeout {
            command: command.to_string(),
            detail,
        }
    } else {
        PgError::CommandFailed {
            command: command.to_string(),
            status,
            stderr: detail,
        }
    }
}

/// Entry lines of a `pg_restore -l` listing to restore: table data and sequence values in
/// `public` (and the encoding / search-path header entries), the migration ledger's data
/// excluded (read separately). `Err` lists every other entry (`KIND schema name`): a backup
/// holds no schema object. An entry line is `<id>; <catalog oid> <object oid> <KIND> <schema>
/// <name> <owner>`; the kind must match exactly and be followed by the schema field.
fn toc_data_entries(list: &str) -> Result<Vec<String>, Vec<String>> {
    let mut keep = Vec::new();
    let mut refused = Vec::new();
    for line in list.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        let rest = line
            .split_once(';')
            .map(|(_, r)| r.trim_start())
            .and_then(|r| r.split_once(' ').map(|(_, r)| r))
            .and_then(|r| r.split_once(' ').map(|(_, r)| r));
        let entry = rest.and_then(|rest| {
            ALLOWED_TOC_KINDS.iter().find_map(|kind| {
                let after = rest.strip_prefix(kind)?.strip_prefix(' ')?;
                let mut fields = after.split(' ');
                let schema = fields.next()?;
                let name = fields.next().unwrap_or_default();
                let header = matches!(*kind, "ENCODING" | "STDSTRINGS" | "SEARCHPATH");
                let ok = if header {
                    schema == "-"
                } else {
                    schema == "public"
                };
                ok.then_some((*kind, name))
            })
        });
        match entry {
            Some(("TABLE DATA", MIGRATIONS_TABLE)) => {}
            Some(_) => keep.push(line.to_string()),
            None => refused.push(rest.unwrap_or(line).to_string()),
        }
    }
    if refused.is_empty() {
        Ok(keep)
    } else {
        Err(refused)
    }
}

/// The migration ledger rows (`version`, lowercase hex checksum) of the
/// `COPY public._sqlx_migrations (...) FROM stdin;` block `pg_restore -f -` prints, sorted.
/// Every row must be a successful migration.
fn parse_ledger(text: &str) -> Result<Vec<(i64, String)>, String> {
    let bad = |why: &str| format!("unreadable database version in the backup ({why})");
    let mut lines = text.lines();
    let header = lines
        .by_ref()
        .find(|l| l.starts_with(&format!("COPY public.{MIGRATIONS_TABLE} (")))
        .ok_or_else(|| bad("no migration ledger"))?;
    let columns: Vec<&str> = header
        .split_once('(')
        .and_then(|(_, r)| r.split_once(')'))
        .map(|(cols, _)| cols.split(',').map(str::trim).collect())
        .ok_or_else(|| bad("header"))?;
    let col = |name: &str| {
        columns
            .iter()
            .position(|c| *c == name)
            .ok_or_else(|| bad(name))
    };
    let (version, success, checksum) = (col("version")?, col("success")?, col("checksum")?);
    let mut rows = Vec::new();
    for line in lines {
        if line == "\\." {
            rows.sort();
            return Ok(rows);
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let get = |i: usize| fields.get(i).copied().ok_or_else(|| bad("short row"));
        if get(success)? != "t" {
            return Err(bad("a migration did not succeed"));
        }
        let v: i64 = get(version)?.parse().map_err(|_| bad("version"))?;
        let sum = get(checksum)?
            .trim_start_matches('\\')
            .trim_start_matches('\\')
            .strip_prefix('x')
            .ok_or_else(|| bad("checksum"))?
            .to_ascii_lowercase();
        if sum.is_empty() || !sum.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad("checksum"));
        }
        rows.push((v, sum));
    }
    Err(bad("unterminated data"))
}

/// `version|hex` lines (psql unaligned output) as ledger rows, sorted.
fn parse_ledger_rows(text: &str) -> Result<Vec<(i64, String)>, String> {
    let mut rows = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (v, sum) = line
            .split_once('|')
            .ok_or_else(|| format!("unexpected ledger row {line:?}"))?;
        let v = v
            .parse()
            .map_err(|_| format!("unexpected ledger version {v:?}"))?;
        rows.push((v, sum.to_ascii_lowercase()));
    }
    rows.sort();
    Ok(rows)
}

/// `PASSWORD_BYTES` random bytes, hex-encoded.
fn random_hex() -> Result<String, PgError> {
    let mut bytes = [0u8; PASSWORD_BYTES];
    getrandom::fill(&mut bytes).map_err(|e| PgError::Random(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

// A missing sysinfo entry can also mean access was denied. Use an OS liveness
// check before treating an unidentifiable process as stale.
#[cfg(unix)]
fn process_confirmed_dead(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return true;
    };
    // SAFETY: pid is a positive PID from parse_pid; signal 0 checks existence without
    // sending a signal.
    let result = unsafe { libc::kill(pid, 0) };
    let esrch = result == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
    #[cfg(target_os = "macos")]
    {
        esrch || macos_process_is_zombie_or_gone(pid)
    }
    #[cfg(not(target_os = "macos"))]
    {
        esrch
    }
}

/// On macOS, a terminated process waiting to be reaped (zombie, `SZOMB`) still answers
/// `kill(pid, 0) == 0` while `sysinfo`/`proc_pidinfo` omit it. Querying `KERN_PROC_PID`
/// reads `kinfo_proc.kp_proc.p_stat` directly even for zombies (and returns `size == 0` once
/// reaped).
#[cfg(target_os = "macos")]
fn macos_process_is_zombie_or_gone(pid: libc::pid_t) -> bool {
    /// Leading fields of Darwin 64-bit `struct extern_proc` (first field of `kinfo_proc` in
    /// `<sys/sysctl.h>` / `<sys/proc.h>`): frozen LP64 XNU kernel ABI on x86_64 and arm64.
    #[repr(C)]
    struct ExternProcPrefix {
        p_un: [usize; 2],
        p_vmspace: usize,
        p_sigacts: usize,
        p_flag: libc::c_int,
        p_stat: libc::c_char,
    }

    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    // `sizeof(struct kinfo_proc)` is 648 bytes on 64-bit macOS; oversize buffer avoids ENOMEM.
    let mut buf = [0u8; 1024];
    let mut size = buf.len();
    // SAFETY: `mib` has 4 elements matching len 4; `buf` is writable for `size` bytes.
    let ret = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            4,
            buf.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if ret != 0 {
        return false;
    }
    if size == 0 {
        return true;
    }
    if size < std::mem::size_of::<ExternProcPrefix>() {
        return false;
    }
    // SAFETY: `sysctl` succeeded and wrote at least `size_of::<ExternProcPrefix>()` bytes;
    // `read_unaligned` handles arbitrary byte alignment safely.
    let prefix = unsafe { buf.as_ptr().cast::<ExternProcPrefix>().read_unaligned() };
    // `SZOMB` (5) in Darwin `<sys/proc.h>`.
    const SZOMB: libc::c_char = 5;
    prefix.p_stat == SZOMB
}

#[cfg(windows)]
fn process_confirmed_dead(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0};
    use windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};

    // SAFETY: OpenProcess accepts a PID. A successful call returns a handle we own.
    let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        return io::Error::last_os_error().raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32);
    }
    // A terminated process can still be opened while another handle keeps its process
    // object alive. A signalled process handle confirms exit even in this state.
    // SAFETY: handle is non-null, has SYNCHRONIZE access, and is owned here.
    unsafe {
        let exited = WaitForSingleObject(handle, 0) == WAIT_OBJECT_0;
        CloseHandle(handle);
        exited
    }
}

#[cfg(not(any(unix, windows)))]
fn process_confirmed_dead(_pid: u32) -> bool {
    false
}

/// PID on the first line of `postmaster.pid`.
fn parse_pid(bytes: &[u8]) -> Option<u32> {
    let first = bytes.split(|&b| b == b'\n').next()?;
    let pid = std::str::from_utf8(first).ok()?.trim().parse().ok()?;
    (pid != 0).then_some(pid)
}

fn validate_db_name(name: &str) -> Result<(), PgError> {
    let ok = !name.is_empty()
        && name.len() <= 63
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !name.as_bytes()[0].is_ascii_digit();
    if ok {
        Ok(())
    } else {
        Err(PgError::InvalidDatabaseName(name.to_string()))
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn toc_listing_keeps_data_entries_only() {
        let ok = "; Archive created at 2026-11-14\n\
                  ;     dbname: storm_codex\n\
                  3; 0 0 ENCODING - ENCODING\n\
                  4; 0 0 STDSTRINGS - STDSTRINGS\n\
                  5; 0 0 SEARCHPATH - SEARCHPATH\n\
                  4950; 0 16390 TABLE DATA public matches storm\n\
                  4949; 0 16380 TABLE DATA public _sqlx_migrations storm\n\
                  4951; 0 0 SEQUENCE SET public matches_id_seq storm\n";
        let kept = toc_data_entries(ok).expect("data only");
        assert_eq!(kept.len(), 5, "{kept:?}");
        assert!(kept.iter().all(|l| !l.contains("_sqlx_migrations")));
        let bad = "216; 1259 16390 TABLE public matches storm\n\
                   217; 1255 16500 FUNCTION public evil() storm\n\
                   218; 1247 16501 DOMAIN public d2 storm\n\
                   219; 2606 16502 CONSTRAINT TRIGGER public matches t storm\n\
                   220; 0 0 DEFAULT ACL - DEFAULT PRIVILEGES storm\n\
                   221; 0 16503 TABLE DATA evil matches storm\n\
                   222; 0 16504 TABLE DATAX public x storm\n\
                   223; 1259 16505 SEQUENCE public s storm\n\
                   224; 0 0 ACL - SCHEMA public storm\n\
                   garbage line\n";
        let refused = toc_data_entries(bad).expect_err("schema objects");
        assert_eq!(refused.len(), 10, "{refused:?}");
        assert!(refused[0].starts_with("TABLE public matches"));
        assert!(refused.iter().any(|r| r.starts_with("DOMAIN")));
    }

    #[test]
    fn migration_ledger_is_read_from_the_dump_text() {
        let text = "--\n-- PostgreSQL database dump\n--\n\
                    COPY public._sqlx_migrations (version, description, installed_on, success, checksum, execution_time) FROM stdin;\n\
                    2\tsecond\t2026-01-01 00:00:00+00\tt\t\\\\xABCD\t5\n\
                    1\tinit\t2026-01-01 00:00:00+00\tt\t\\\\x0102\t7\n\
                    \\.\n";
        assert_eq!(
            parse_ledger(text),
            Ok(vec![(1, "0102".to_string()), (2, "abcd".to_string())])
        );
        assert!(parse_ledger("nothing here").is_err());
        let failed = text.replace("\tt\t\\\\xABCD", "\tf\t\\\\xABCD");
        assert!(parse_ledger(&failed).is_err());
        let junk = text.replace("\\\\xABCD", "\\\\xZZ");
        assert!(parse_ledger(&junk).is_err());
        assert!(parse_ledger(&text.replace("\\.\n", "")).is_err());
        assert_eq!(
            parse_ledger_rows("2|abcd\n1|0102\n"),
            Ok(vec![(1, "0102".to_string()), (2, "abcd".to_string())])
        );
    }

    #[test]
    fn db_names_are_validated() {
        for ok in ["storm_codex", "a", "db_2"] {
            assert!(validate_db_name(ok).is_ok(), "{ok}");
        }
        for bad in ["", "Storm", "1db", "a-b", "a'b", "a b", &"x".repeat(64)] {
            assert!(validate_db_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn current_process_is_not_our_postmaster() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let pg = Postgres::new(tmp.path().join("bin"), tmp.path().join("pg"), 5432);
        assert_eq!(
            pg.inspect_postmaster(std::process::id())
                .expect("inspect process"),
            PidFile::Stale
        );
    }

    #[test]
    fn missing_process_metadata_leaves_postmaster_ownership_unknown() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bin = tmp.path().join("bin");
        let pg = Postgres::new(bin.clone(), tmp.path().join("pg"), 5432);
        let postgres = bin.join(format!("postgres{}", std::env::consts::EXE_SUFFIX));
        assert_eq!(pg.classify_postmaster(42, None, &[]), PidFile::Unknown(42));
        assert_eq!(
            pg.classify_postmaster(42, Some(&postgres), &[]),
            PidFile::Unknown(42)
        );
        // An orphaned postgres from a moved bundle running against our data dir is still Ours.
        let moved_postgres = tmp
            .path()
            .join("other-bundle")
            .join(format!("postgres{}", std::env::consts::EXE_SUFFIX));
        let cmd = vec![
            std::ffi::OsString::from(&moved_postgres),
            std::ffi::OsString::from("-D"),
            pg.data_dir.as_os_str().to_os_string(),
        ];
        assert_eq!(
            pg.classify_postmaster(42, Some(&moved_postgres), &cmd),
            PidFile::Ours
        );
        let other_cmd = vec![
            std::ffi::OsString::from(&moved_postgres),
            std::ffi::OsString::from("-D"),
            tmp.path().join("other-pg").as_os_str().to_os_string(),
        ];
        assert_eq!(
            pg.classify_postmaster(42, Some(&moved_postgres), &other_cmd),
            PidFile::Stale
        );
    }

    #[cfg(unix)]
    #[test]
    fn zombie_process_is_stale() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let pg = Postgres::new(tmp.path().join("bin"), tmp.path().to_path_buf(), 5432);
        let mut child = Command::new("true")
            .spawn()
            .expect("spawn short-lived child");
        let pid = child.id();
        let pid_id = Pid::from_u32(pid);
        let mut sys = System::new().expect("init sysinfo");
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[pid_id]),
                true,
                ProcessRefreshKind::nothing(),
            );
            let exited = match sys.process(pid_id) {
                None => true,
                Some(p) => matches!(
                    p.status(),
                    sysinfo::ProcessStatus::Zombie | sysinfo::ProcessStatus::Dead
                ),
            };
            if exited {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        let pid_file = tmp.path().join("postmaster.pid");
        std::fs::write(&pid_file, format!("{pid}\n")).expect("write PID file");
        pg.clean_stale().expect("clean stale zombie PID file");
        assert!(!pid_file.exists());
        let _ = child.wait();
    }

    #[cfg(windows)]
    #[test]
    fn terminated_process_with_an_open_handle_is_stale() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let pg = Postgres::new(tmp.path().join("bin"), tmp.path().to_path_buf(), 5432);
        let mut child = Command::new("cmd")
            .args(["/C", "exit 0"])
            .spawn()
            .expect("spawn child");
        let pid = child.id();
        assert!(child.wait().expect("wait for child").success());
        assert!(process_confirmed_dead(pid));

        let pid_file = tmp.path().join("postmaster.pid");
        std::fs::write(&pid_file, format!("{pid}\n")).expect("write PID file");
        pg.clean_stale().expect("clean stale PID file");
        assert!(!pid_file.exists());
        drop(child);
    }

    #[test]
    fn pid_is_parsed_from_a_non_utf8_pid_file() {
        // Line 2 is `C:\Zoë` in Windows-1252 (0xEB), as Postgres writes it on Windows.
        let bytes = b"4242\r\nC:\\Zo\xeb\r\n1700000000\r\n";
        assert_eq!(parse_pid(bytes), Some(4242));
        assert_eq!(parse_pid(b"garbage\n"), None);
        assert_eq!(parse_pid(b""), None);
        assert_eq!(parse_pid(b"0\n"), None);
    }

    #[test]
    fn same_path_ignores_separators_and_trailing_slash() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let a = tmp.path().join("pg");
        std::fs::create_dir_all(&a).expect("mkdir");
        let forward = PathBuf::from(format!("{}/", a.to_string_lossy().replace('\\', "/")));
        assert!(same_path(&a, &forward));
        assert!(!same_path(&a, &tmp.path().join("other")));
    }

    #[test]
    fn password_file_is_created_once_next_to_the_cluster() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let pg = Postgres::new(tmp.path().join("bin"), tmp.path().join("pg"), 5432);
        let path = pg.ensure_password_file().expect("create");
        assert_eq!(path, tmp.path().join(PASSWORD_FILE));
        let first = pg.password().expect("read");
        assert_eq!(first.len(), PASSWORD_BYTES * 2);
        pg.ensure_password_file().expect("reuse");
        assert_eq!(pg.password().expect("reread"), first);
        assert!(pg.database_url("db").contains(&format!(":{first}@")));
    }

    #[test]
    fn start_options_apply_low_ram_durable_flags() {
        let opts = Postgres::start_options(55432);
        for flag in [
            "-p 55432",
            "-c listen_addresses=127.0.0.1",
            "-c shared_buffers=32MB",
            "-c work_mem=4MB",
            "-c maintenance_work_mem=32MB",
            "-c max_connections=25",
            "-c jit=off",
            "-c max_parallel_workers=2",
            "-c max_parallel_workers_per_gather=1",
        ] {
            assert!(opts.contains(flag), "missing {flag} in {opts}");
        }
        assert!(
            !opts.contains("synchronous_commit=off") && !opts.contains("fsync=off"),
            "durability must never be weakened: {opts}"
        );
    }

    #[test]
    fn rotate_log_if_large_rotates_only_above_threshold() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let log = tmp.path().join("postgres.log");
        let prev = tmp.path().join("postgres.prev.log");
        rotate_log_if_large(&log, 10);
        assert!(!log.exists() && !prev.exists());

        std::fs::write(&log, "short").expect("write small log");
        rotate_log_if_large(&log, 10);
        assert!(log.exists() && !prev.exists());

        std::fs::write(&log, "0123456789").expect("write threshold log");
        rotate_log_if_large(&log, 10);
        assert!(!log.exists());
        assert_eq!(
            std::fs::read_to_string(&prev).expect("read prev"),
            "0123456789"
        );

        // Replaces an older prev log rather than failing.
        std::fs::write(&log, "abcdefghij").expect("write second log");
        rotate_log_if_large(&log, 10);
        assert!(!log.exists());
        assert_eq!(
            std::fs::read_to_string(&prev).expect("read new prev"),
            "abcdefghij"
        );
    }

    #[test]
    fn pg_ctl_timeout_is_classified() {
        let quick = Duration::from_secs(1);
        assert!(matches!(
            pg_ctl_error(
                "pg_ctl start",
                "exit code: 1".into(),
                "pg_ctl: server did not start in time".into(),
                quick
            ),
            PgError::Timeout { .. }
        ));
        assert!(matches!(
            pg_ctl_error(
                "pg_ctl start",
                "exit code: 1".into(),
                "pg_ctl: could not start server".into(),
                quick
            ),
            PgError::CommandFailed { .. }
        ));
        assert!(matches!(
            pg_ctl_error(
                "pg_ctl start",
                "exit code: 1".into(),
                "message localise".into(),
                Duration::from_secs(PG_CTL_TIMEOUT_SECS)
            ),
            PgError::Timeout { .. }
        ));
    }
}
