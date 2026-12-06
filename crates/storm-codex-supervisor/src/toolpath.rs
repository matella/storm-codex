//! Paths handed to the Postgres tools.
//!
//! Postgres for Windows is a narrow-character program: `main(argc, argv)` receives its
//! arguments converted to the system's ANSI code page, and it finds its own `share/` folder
//! through `GetModuleFileNameA`. A character outside that code page (a Cyrillic Windows user
//! name on a Western Windows, for example) becomes `?`, so `initdb -D <data>` or even the tool's
//! own path points nowhere. Rust starts the process with the full Unicode path, but every path
//! the tool reads from its arguments or derives from its location must survive the code page.
//!
//! Surviving the code page is enough for a path a tool only **opens** (the data directory, the
//! password file, a dump, a log). The path a tool is **started by** must do more: `initdb`
//! derives `share/` from its own module path and splices that path into the SQL it feeds the
//! bootstrap backend (`COPY information_schema.sql_features FROM E'<share>/sql_features.txt'`,
//! and the same for the description files). The backend reads that SQL as UTF-8, so the path's
//! code-page bytes must themselves be valid UTF-8 — true of plain ASCII, and of anything when
//! the ANSI code page *is* UTF-8, but not of a character a Western code page holds perfectly
//! well: a user named `Stéphanie` gives `0xe9` for `é`, and the first start died on
//! `FATAL: invalid byte sequence for encoding "UTF8": 0xe9 0x70 0x68` (upstream PostgreSQL bug
//! #16926, open: the project declined a Windows-only fix).
//!
//! So [`ToolPaths::map`] returns a form that fits the code page, and [`ToolPaths::map_tool`] one
//! whose bytes are also valid UTF-8. Both return, for an absolute path, the first form that
//! meets that need:
//! 1. the path itself when it already meets it (the usual case);
//! 2. otherwise its **8.3 short form** (`GetShortPathNameW` on the deepest existing ancestor,
//!    the missing tail appended as is — so the result is checked against the need in turn: the
//!    short names are ASCII, the tail is whatever we were given);
//! 3. otherwise (8.3 names disabled on the volume, or created after the folder) an **alias**:
//!    a directory junction `<alias base>\<hash>` pointing at the deepest folder of the path
//!    whose name does not meet the need, followed by the rest of the path. The junction holds
//!    no data; the files stay where they are, so the data root, exports, imports, the
//!    uninstaller's "delete data" option and a later switch between the three forms all see the
//!    same files.
//!
//! The default alias base is `%ProgramData%\StormCodex-<user SID>`: outside the user profile
//! (whose path is the one that does not meet the need), created by this process with a
//! **protected DACL** (only the user and SYSTEM) and refused when it exists with another owner
//! or an inherited DACL, so no other local account can create or redirect a junction in it.

use std::io;
use std::path::{Component, Path, PathBuf};

/// Why a path could not be given a form the Postgres tools can read.
#[derive(Debug, thiserror::Error)]
pub enum ToolPathError {
    #[error(
        "the folder {path} cannot be passed to Postgres ({need}) and no alias could be \
         made: {reason}"
    )]
    NoAlias {
        path: PathBuf,
        need: &'static str,
        reason: String,
    },
    #[error(
        "the alias folder {0} already exists but is not this user's private folder; \
         remove it (or ask an administrator to) and start Storm Codex again"
    )]
    UnsafeAliasBase(PathBuf),
    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// `path` without its Win32 verbatim prefix: `\\?\C:\x` → `C:\x`, `\\?\UNC\srv\share\x` →
/// `\\srv\share\x`. The Tauri resource folder can come back in the verbatim form, and a Postgres
/// tool started by such a path derives the paths of its sibling tools from it and runs them
/// through the shell (`initdb` runs `"…/postgres.exe" -V`), which cannot open them. Any other
/// path, including a verbatim one with no plain form (`\\?\GLOBALROOT\…`), is returned as is.
fn plain_form(path: &Path) -> PathBuf {
    use std::path::Prefix;
    let mut parts = path.components();
    let base = match parts.next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::VerbatimDisk(letter) => format!("{}:\\", char::from(letter)),
            Prefix::VerbatimUNC(server, share) => format!(
                r"\\{}\{}\",
                server.to_string_lossy(),
                share.to_string_lossy()
            ),
            _ => return path.to_path_buf(),
        },
        _ => return path.to_path_buf(),
    };
    let mut out = PathBuf::from(base);
    for part in parts {
        if !matches!(part, Component::RootDir) {
            out.push(part);
        }
    }
    out
}

/// How [`ToolPaths::map`] may rewrite a path (see the module documentation).
#[derive(Debug, Clone)]
pub struct ToolPaths {
    short_names: bool,
    /// `None` = the default `%ProgramData%\StormCodex-<SID>`, resolved when first needed.
    alias_base: Option<PathBuf>,
}

impl Default for ToolPaths {
    fn default() -> Self {
        Self::system()
    }
}

impl ToolPaths {
    /// Short names first, then the default alias base.
    pub fn system() -> Self {
        Self {
            short_names: true,
            alias_base: None,
        }
    }

    /// Explicit settings, for tests and diagnosis: `short_names: false` forces the alias for
    /// any path that does not fit; `alias_base` replaces `%ProgramData%\StormCodex-<SID>` (it
    /// gets the same private-folder checks).
    pub fn new(short_names: bool, alias_base: PathBuf) -> Self {
        Self {
            short_names,
            alias_base: Some(alias_base),
        }
    }

    /// A form of `path` every character of which fits the ANSI code page, naming the same file:
    /// for a path a tool **opens** (data directory, password file, dump, log).
    pub fn map(&self, path: &Path) -> Result<PathBuf, ToolPathError> {
        self.map_for(path, Need::CodePage)
    }

    /// A form of `path` whose code-page bytes are also valid UTF-8, naming the same file: for the
    /// path a tool is **started by**, which `initdb` turns into `share/` and puts in the SQL the
    /// bootstrap backend reads as UTF-8 (see the module documentation).
    pub fn map_tool(&self, path: &Path) -> Result<PathBuf, ToolPathError> {
        self.map_for(path, Need::Utf8Bytes)
    }

    fn map_for(&self, path: &Path, need: Need) -> Result<PathBuf, ToolPathError> {
        let path = std::path::absolute(path).map_err(|source| ToolPathError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let path = plain_form(&path);
        if need.met_by(&path) {
            return Ok(path);
        }
        if self.short_names {
            if let Some(short) = short_form(&path) {
                if need.met_by(&short) {
                    return Ok(short);
                }
            }
        }
        self.alias(&path, need)
    }

    fn alias(&self, path: &Path, need: Need) -> Result<PathBuf, ToolPathError> {
        let no_alias = |reason: String| ToolPathError::NoAlias {
            path: path.to_path_buf(),
            need: need.requirement(),
            reason,
        };
        // Anchor = the path up to its last component that does not meet it; the rest does.
        let parts: Vec<Component<'_>> = path.components().collect();
        let last_bad = parts
            .iter()
            .rposition(|c| !need.met_by(Path::new(c.as_os_str())))
            .ok_or_else(|| no_alias("no component needs an alias".into()))?;
        let anchor: PathBuf = parts[..=last_bad].iter().collect();
        let rest: PathBuf = parts[last_bad + 1..].iter().collect();
        if !anchor.is_dir() {
            return Err(no_alias(format!("{} is not a folder", anchor.display())));
        }
        let base = match &self.alias_base {
            Some(base) => base.clone(),
            None => default_alias_base().map_err(no_alias)?,
        };
        if !need.met_by(&base) {
            return Err(no_alias(format!(
                "the alias folder {} does not meet it either",
                base.display()
            )));
        }
        ensure_private_dir(&base)?;
        let link = base.join(format!("{:016x}", path_hash(&anchor)));
        ensure_junction(&link, &anchor, need.requirement())?;
        Ok(link.join(rest))
    }
}

/// What a path must satisfy to be usable by a Postgres tool (see the module documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    /// Every character survives the ANSI code page: enough for a path a tool opens.
    CodePage,
    /// The code-page bytes are valid UTF-8 as well (plain ASCII, or an ANSI code page that is
    /// itself UTF-8): required of the path a tool is started by, which ends up in UTF-8 SQL.
    Utf8Bytes,
}

impl Need {
    /// ASCII survives every Windows code page, and a UTF-8 code page holds everything, so
    /// `Utf8Bytes` implies `CodePage`: it needs no code-page check of its own.
    fn met_by(self, path: &Path) -> bool {
        match self {
            Self::CodePage => fits_ansi(path),
            Self::Utf8Bytes => sys::bytes_are_utf8(path),
        }
    }

    /// What such a path could not meet, for the error message.
    fn requirement(self) -> &'static str {
        match self {
            Self::CodePage => "its name does not fit the Windows ANSI code page",
            Self::Utf8Bytes => "Postgres' tools must be started by an all-ASCII path",
        }
    }
}

/// FNV-1a over the lower-cased path: stable across builds (unlike `DefaultHasher`), so the same
/// folder always gets the same alias.
fn path_hash(path: &Path) -> u64 {
    let text = path.to_string_lossy().to_lowercase();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// The deepest existing ancestor of `path` (itself included) in 8.3 form, plus the missing tail.
fn short_form(path: &Path) -> Option<PathBuf> {
    let mut existing = path.to_path_buf();
    let mut tail = Vec::new();
    while !existing.exists() {
        tail.push(existing.file_name()?.to_os_string());
        existing = existing.parent()?.to_path_buf();
    }
    let mut short = sys::short_path(&existing)?;
    for part in tail.iter().rev() {
        short.push(part);
    }
    Some(short)
}

/// Whether every character of `path` survives a round trip through the ANSI code page.
pub(crate) fn fits_ansi(path: &Path) -> bool {
    sys::fits_ansi(path)
}

fn default_alias_base() -> Result<PathBuf, String> {
    let program_data = std::env::var_os("ProgramData")
        .or_else(|| std::env::var_os("ALLUSERSPROFILE"))
        .ok_or_else(|| "%ProgramData% is not set".to_string())?;
    let sid = sys::user_sid()?;
    Ok(PathBuf::from(program_data).join(format!("StormCodex-{sid}")))
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> ToolPathError + '_ {
    move |source| ToolPathError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Creates `dir` with a protected DACL (this user and SYSTEM only), or checks that an existing
/// one is such a folder owned by this user.
fn ensure_private_dir(dir: &Path) -> Result<(), ToolPathError> {
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(io_err(parent))?;
    }
    match sys::create_private_dir(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let meta = std::fs::symlink_metadata(dir).map_err(io_err(dir))?;
            if meta.is_dir() && !meta.file_type().is_symlink() && sys::is_private_dir(dir) {
                Ok(())
            } else {
                Err(ToolPathError::UnsafeAliasBase(dir.to_path_buf()))
            }
        }
        Err(e) => Err(io_err(dir)(e)),
    }
}

/// Makes `link` a junction to `target` (replacing a junction that points elsewhere); `need`
/// only labels the failure, which is reported as "no alias could be made".
fn ensure_junction(link: &Path, target: &Path, need: &'static str) -> Result<(), ToolPathError> {
    if std::fs::symlink_metadata(link).is_ok() {
        if same_target(link, target) {
            return Ok(());
        }
        // Ours to replace: only this user can write in the private alias folder.
        std::fs::remove_dir(link)
            .or_else(|_| std::fs::remove_file(link))
            .map_err(io_err(link))?;
    }
    sys::create_junction(link, target).map_err(io_err(link))?;
    if same_target(link, target) {
        Ok(())
    } else {
        Err(ToolPathError::NoAlias {
            path: target.to_path_buf(),
            need,
            reason: format!("{} does not lead to it", link.display()),
        })
    }
}

fn same_target(link: &Path, target: &Path) -> bool {
    match (std::fs::canonicalize(link), std::fs::canonicalize(target)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod sys {
    //! Win32 calls (`windows-sys`). Every buffer is sized by the API's own length query.

    use std::ffi::OsString;
    use std::io;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{
        CloseHandle, LocalFree, ERROR_ALREADY_EXISTS, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Globalization::{
        GetACP, WideCharToMultiByte, CP_ACP, WC_NO_BEST_FIT_CHARS,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        AclSizeInformation, GetAce, GetAclInformation, GetSecurityDescriptorControl,
        GetTokenInformation, TokenUser, ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION,
        DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
        SECURITY_ATTRIBUTES, SE_DACL_PRESENT, SE_DACL_PROTECTED, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateDirectoryW, CreateFileW, GetFileInformationByHandle, GetShortPathNameW,
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, READ_CONTROL,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows_sys::Win32::System::IO::DeviceIoControl;

    /// `FSCTL_SET_REPARSE_POINT` (winioctl.h).
    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    /// `IO_REPARSE_TAG_MOUNT_POINT` (winnt.h): a directory junction.
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    /// `ACCESS_ALLOWED_ACE_TYPE` / `ACCESS_DENIED_ACE_TYPE` (winnt.h).
    const ACCESS_ALLOWED_ACE_TYPE: u32 = 0x00;
    const ACCESS_DENIED_ACE_TYPE: u32 = 0x01;
    /// UTF-8 as the ANSI code page (the "Beta: Use Unicode UTF-8" option): everything fits.
    const CP_UTF8: u32 = 65001;

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    /// Whether the system's ANSI code page is UTF-8 ("Beta: Use Unicode UTF-8"): the tools then
    /// receive the path's UTF-8 form, which both holds every character and is valid UTF-8.
    fn acp_is_utf8() -> bool {
        // SAFETY: plain query, no pointers.
        unsafe { GetACP() == CP_UTF8 }
    }

    /// Whether the bytes a tool receives for `path` are valid UTF-8, so a tool started by it can
    /// splice it into the SQL the bootstrap backend reads as UTF-8.
    pub fn bytes_are_utf8(path: &Path) -> bool {
        acp_is_utf8() || path.as_os_str().encode_wide().all(|unit| unit < 0x80)
    }

    pub fn fits_ansi(path: &Path) -> bool {
        if acp_is_utf8() {
            return true;
        }
        let text: Vec<u16> = path.as_os_str().encode_wide().collect();
        if text.is_empty() {
            return true;
        }
        let Ok(len) = i32::try_from(text.len()) else {
            return false;
        };
        let mut used_default = 0;
        // SAFETY: `text` is valid for `len` UTF-16 units; a null output buffer of size 0 asks
        // for the size only; `used_default` is a valid BOOL out-pointer (allowed for CP_ACP).
        let n = unsafe {
            WideCharToMultiByte(
                CP_ACP,
                WC_NO_BEST_FIT_CHARS,
                text.as_ptr(),
                len,
                null_mut(),
                0,
                null(),
                &mut used_default,
            )
        };
        n > 0 && used_default == 0
    }

    pub fn short_path(path: &Path) -> Option<PathBuf> {
        let long = wide(path.as_os_str());
        // SAFETY: `long` is NUL-terminated; a null buffer of size 0 returns the needed size.
        let needed = unsafe { GetShortPathNameW(long.as_ptr(), null_mut(), 0) };
        if needed == 0 {
            return None;
        }
        let mut buf = vec![0u16; needed as usize];
        // SAFETY: `buf` holds `needed` units, as reported above.
        let n = unsafe { GetShortPathNameW(long.as_ptr(), buf.as_mut_ptr(), needed) };
        if n == 0 || n >= needed {
            return None;
        }
        buf.truncate(n as usize);
        Some(PathBuf::from(OsString::from_wide(&buf)))
    }

    /// Closes a handle on drop.
    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle was returned open by the API and is closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// Frees a `LocalAlloc`ed pointer on drop.
    struct Local(*mut core::ffi::c_void);
    impl Drop for Local {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: allocated by the API with LocalAlloc, freed once.
                unsafe { LocalFree(self.0) };
            }
        }
    }

    /// The current user's SID (token user) in string form (`S-1-5-21-…`).
    fn token_user_sid() -> io::Result<String> {
        let mut token: HANDLE = null_mut();
        // SAFETY: pseudo-handle of the current process; `token` is a valid out-pointer.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = Handle(token);
        let mut len = 0u32;
        // SAFETY: size query with a null buffer.
        unsafe { GetTokenInformation(token.0, TokenUser, null_mut(), 0, &mut len) };
        if len == 0 {
            return Err(io::Error::last_os_error());
        }
        // u64 storage keeps the TOKEN_USER header aligned.
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        // SAFETY: `buf` holds at least `len` bytes.
        if unsafe {
            GetTokenInformation(token.0, TokenUser, buf.as_mut_ptr().cast(), len, &mut len)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the API filled a TOKEN_USER at the start of `buf`; its SID points inside it.
        let sid = unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
        sid_string(sid)
    }

    fn sid_string(sid: PSID) -> io::Result<String> {
        let mut out: *mut u16 = null_mut();
        // SAFETY: `sid` is a valid SID; `out` receives a LocalAlloc'ed NUL-terminated string.
        if unsafe { ConvertSidToStringSidW(sid, &mut out) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let owned = Local(out.cast());
        let mut len = 0;
        // SAFETY: NUL-terminated string from the API.
        while unsafe { *out.add(len) } != 0 {
            len += 1;
        }
        // SAFETY: `len` units before the NUL are initialised.
        let units = unsafe { std::slice::from_raw_parts(out, len) };
        let text = String::from_utf16_lossy(units);
        drop(owned);
        Ok(text)
    }

    pub fn user_sid() -> Result<String, String> {
        token_user_sid().map_err(|e| format!("cannot read the user's SID: {e}"))
    }

    pub fn create_private_dir(dir: &Path) -> io::Result<()> {
        let sid = user_sid().map_err(io::Error::other)?;
        // Owner = the user; protected DACL: full control for the user and SYSTEM only,
        // inherited by everything created inside.
        let sddl = format!("O:{sid}D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)");
        let sddl_w = wide(std::ffi::OsStr::new(&sddl));
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: NUL-terminated SDDL; `sd` receives a LocalAlloc'ed descriptor.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl_w.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let _sd = Local(sd);
        let attrs = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let path = wide(dir.as_os_str());
        // SAFETY: NUL-terminated path, valid attributes for the call's duration.
        if unsafe { CreateDirectoryW(path.as_ptr(), &attrs) } == 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_ALREADY_EXISTS as i32) {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, err));
            }
            return Err(err);
        }
        Ok(())
    }

    /// Owned by the current user, non-reparse directory, with a present, protected DACL whose
    /// allow ACEs grant access only to the current user, SYSTEM, or Administrators.
    pub fn is_private_dir(dir: &Path) -> bool {
        let Ok(sid) = user_sid() else { return false };
        let path = wide(dir.as_os_str());
        // Open without following reparse points so ownership/DACL inspection applies to the
        // actual directory entry (no TOCTOU swap via symlink/junction).
        // SAFETY: NUL-terminated path; valid flags; returned handle closed by `Handle` drop.
        let raw_handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                READ_CONTROL,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                null_mut(),
            )
        };
        if raw_handle == INVALID_HANDLE_VALUE || raw_handle.is_null() {
            return false;
        }
        let handle = Handle(raw_handle);

        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: valid open handle and writable `info` struct.
        if unsafe { GetFileInformationByHandle(handle.0, &mut info) } == 0 {
            return false;
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0
            || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return false;
        }

        let mut owner: PSID = null_mut();
        let mut dacl: *mut ACL = null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: valid handle; out-pointers valid; `sd` is LocalAlloc'ed by the API and
        // `owner`/`dacl` point inside it.
        let rc = unsafe {
            GetSecurityInfo(
                handle.0,
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                null_mut(),
                &mut dacl,
                null_mut(),
                &mut sd,
            )
        };
        if rc != 0 || dacl.is_null() {
            return false;
        }
        let _sd = Local(sd);
        let Ok(owner_text) = sid_string(owner) else {
            return false;
        };
        let mut control = 0u16;
        let mut revision = 0u32;
        // SAFETY: valid descriptor from the API; out-pointers valid.
        let ok = unsafe { GetSecurityDescriptorControl(sd, &mut control, &mut revision) } != 0;
        if !ok
            || owner_text != sid
            || control & SE_DACL_PRESENT == 0
            || control & SE_DACL_PROTECTED == 0
        {
            return false;
        }

        // Inspect every ACE: reject any allow ACE for principals outside {current user, SYSTEM, Administrators}.
        let mut acl_info: ACL_SIZE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: `dacl` is a valid non-null ACL inside `sd`.
        if unsafe {
            GetAclInformation(
                dacl,
                (&mut acl_info as *mut ACL_SIZE_INFORMATION).cast(),
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        } == 0
        {
            return false;
        }
        for i in 0..acl_info.AceCount {
            let mut ace_ptr: *mut std::ffi::c_void = null_mut();
            // SAFETY: `i < acl_info.AceCount` on valid `dacl`.
            if unsafe { GetAce(dacl, i, &mut ace_ptr) } == 0 || ace_ptr.is_null() {
                return false;
            }
            // SAFETY: every ACE begins with `ACE_HEADER`.
            let header = unsafe { *(ace_ptr.cast::<ACE_HEADER>()) };
            let ace_type = u32::from(header.AceType);
            if ace_type == ACCESS_DENIED_ACE_TYPE {
                continue;
            }
            if ace_type != ACCESS_ALLOWED_ACE_TYPE {
                return false;
            }
            // SAFETY: `AceType == ACCESS_ALLOWED_ACE_TYPE`; `SidStart` is the start of the SID.
            let ace_sid = unsafe {
                let ace = ace_ptr.cast::<ACCESS_ALLOWED_ACE>();
                std::ptr::addr_of!((*ace).SidStart) as PSID
            };
            let Ok(ace_sid_text) = sid_string(ace_sid) else {
                return false;
            };
            let allowed =
                ace_sid_text == sid || ace_sid_text == "S-1-5-18" || ace_sid_text == "S-1-5-32-544";
            if !allowed {
                return false;
            }
        }
        true
    }

    /// Creates `link` as an empty directory turned into a junction to `target` (absolute).
    pub fn create_junction(link: &Path, target: &Path) -> io::Result<()> {
        std::fs::create_dir(link)?;
        let result = set_mount_point(link, target);
        if result.is_err() {
            let _ = std::fs::remove_dir(link);
        }
        result
    }

    fn set_mount_point(link: &Path, target: &Path) -> io::Result<()> {
        let target = std::path::absolute(target)?;
        let print: Vec<u16> = target.as_os_str().encode_wide().collect();
        let mut substitute: Vec<u16> = r"\??\".encode_utf16().collect();
        substitute.extend_from_slice(&print);
        let to_u16 = |n: usize| {
            u16::try_from(n).map_err(|_| io::Error::other("junction target path too long"))
        };
        let sub_bytes = to_u16(substitute.len() * 2)?;
        let print_bytes = to_u16(print.len() * 2)?;
        // PathBuffer = substitute NUL print NUL.
        let path_buffer_bytes = to_u16((substitute.len() + 1 + print.len() + 1) * 2)?;
        let data_len = to_u16(8 + usize::from(path_buffer_bytes))?;
        let mut buf: Vec<u8> = Vec::with_capacity(8 + usize::from(data_len));
        buf.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
        buf.extend_from_slice(&data_len.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes()); // Reserved
        buf.extend_from_slice(&0u16.to_le_bytes()); // SubstituteNameOffset
        buf.extend_from_slice(&sub_bytes.to_le_bytes());
        buf.extend_from_slice(&(sub_bytes + 2).to_le_bytes()); // PrintNameOffset
        buf.extend_from_slice(&print_bytes.to_le_bytes());
        for unit in substitute
            .iter()
            .chain(std::iter::once(&0))
            .chain(print.iter())
            .chain(std::iter::once(&0))
        {
            buf.extend_from_slice(&unit.to_le_bytes());
        }
        let path = wide(link.as_os_str());
        // SAFETY: NUL-terminated path; no security attributes; no template.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_WRITE,
                0,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let handle = Handle(handle);
        let len = u32::try_from(buf.len()).map_err(io::Error::other)?;
        let mut returned = 0u32;
        // SAFETY: `buf` is a complete REPARSE_DATA_BUFFER of `len` bytes; no output buffer.
        if unsafe {
            DeviceIoControl(
                handle.0,
                FSCTL_SET_REPARSE_POINT,
                buf.as_ptr().cast(),
                len,
                null_mut(),
                0,
                &mut returned,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod sys {
    //! Elsewhere the tools take paths as bytes: nothing to rewrite.

    use std::io;
    use std::path::{Path, PathBuf};

    pub fn fits_ansi(_path: &Path) -> bool {
        true
    }
    pub fn bytes_are_utf8(_path: &Path) -> bool {
        true
    }
    pub fn short_path(_path: &Path) -> Option<PathBuf> {
        None
    }
    pub fn user_sid() -> Result<String, String> {
        Err("no SID outside Windows".into())
    }
    pub fn create_private_dir(dir: &Path) -> io::Result<()> {
        std::fs::create_dir(dir)
    }
    pub fn is_private_dir(_dir: &Path) -> bool {
        false
    }
    pub fn create_junction(link: &Path, target: &Path) -> io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }
}

#[cfg(all(test, windows))]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const CYRILLIC: &str = "Пользователь";

    const ACCENTED: &str = "Stéphanie";

    /// The tests need a code page that cannot hold Cyrillic (true on Western Windows and CI).
    fn cyrillic_does_not_fit() -> bool {
        let fits = fits_ansi(Path::new(CYRILLIC));
        if fits {
            eprintln!("this machine's ANSI code page holds Cyrillic: test skipped");
        }
        !fits
    }

    /// The accent tests need the Western situation the bug comes from: a code page that holds
    /// `é` (so the path is usable as is by a tool that only opens it) in a byte that is not
    /// valid UTF-8 (so a tool started by it feeds the backend an invalid byte).
    fn accents_fit_but_are_not_utf8() -> bool {
        let path = Path::new(ACCENTED);
        let ok = fits_ansi(path) && !sys::bytes_are_utf8(path);
        if !ok {
            eprintln!("this machine's ANSI code page is UTF-8 or has no accents: test skipped");
        }
        ok
    }

    #[test]
    fn an_ascii_path_is_unchanged_for_both_needs() {
        let tmp = tempfile::tempdir().expect("tempdir");
        if !sys::bytes_are_utf8(tmp.path()) {
            eprintln!("the temp folder itself is not ASCII: test skipped");
            return;
        }
        let tp = ToolPaths::new(true, tmp.path().join("alias"));
        let plain = tmp.path().join("Storm Codex").join("pg");
        assert_eq!(tp.map(&plain).expect("map"), plain);
        assert_eq!(tp.map_tool(&plain).expect("map_tool"), plain);
        assert!(!tmp.path().join("alias").exists(), "no alias made");
    }

    /// An accented profile fits a Western code page (`é` → `0xe9`), so a path a tool only opens
    /// may keep it. The path a tool is **started by** may not: `initdb` derives `share/` from it
    /// and copies those files through SQL the bootstrap backend reads as UTF-8, where `0xe9` is
    /// `FATAL: invalid byte sequence for encoding "UTF8"` (upstream bug #16926). A clean install
    /// under `C:\Users\Stéphanie` died there.
    #[test]
    fn an_accented_path_is_kept_for_data_and_made_ascii_for_the_tools() {
        if !accents_fit_but_are_not_utf8() {
            return;
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        if !sys::bytes_are_utf8(tmp.path()) {
            eprintln!("the temp folder itself is not ASCII: test skipped");
            return;
        }
        let dir = tmp.path().join(ACCENTED).join("Storm Codex");
        std::fs::create_dir_all(&dir).expect("mkdir");

        for tp in [
            ToolPaths::new(true, tmp.path().join("alias-short")),
            // 8.3 names disabled: the junction must anchor on the accented folder too
            ToolPaths::new(false, tmp.path().join("alias-junction")),
        ] {
            let data = dir.join("pg");
            assert_eq!(tp.map(&data).expect("map"), data, "opened paths are kept");

            let exe = dir.join("initdb.exe");
            let mapped = tp.map_tool(&exe).expect("map_tool");
            assert!(sys::bytes_are_utf8(&mapped), "{mapped:?}");
            assert!(mapped.ends_with("initdb.exe"), "tail kept: {mapped:?}");
            assert_eq!(
                std::fs::canonicalize(mapped.parent().expect("parent")).expect("canon mapped"),
                std::fs::canonicalize(&dir).expect("canon dir"),
                "{mapped:?} must name the same folder"
            );
        }
    }

    /// The installed app's resource folder can come back as `\\?\C:\…` (seen on the first
    /// installer: `initdb` started by that path ran `"//?/C:/…/postgres.exe" -V` through the
    /// shell, which cannot open it). Tools get the plain form.
    #[test]
    fn a_verbatim_path_is_given_in_its_plain_form() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let tp = ToolPaths::new(true, tmp.path().join("alias"));
        let plain = tmp.path().join("Storm Codex").join("postgres").join("bin");
        let verbatim = PathBuf::from(format!(r"\\?\{}", plain.display()));
        assert_eq!(tp.map(&verbatim).expect("map"), plain);
        assert_eq!(
            tp.map(Path::new(r"\\?\UNC\server\share\pg")).expect("map"),
            PathBuf::from(r"\\server\share\pg")
        );
        // a verbatim path with no plain form (a device namespace) is left alone
        assert_eq!(
            tp.map(Path::new(r"\\?\GLOBALROOT\Device\x")).expect("map"),
            PathBuf::from(r"\\?\GLOBALROOT\Device\x")
        );
    }

    #[test]
    fn a_path_outside_the_code_page_maps_to_one_that_fits_and_names_the_same_folder() {
        if !cyrillic_does_not_fit() {
            return;
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join(CYRILLIC).join("data");
        std::fs::create_dir_all(&dir).expect("mkdir");
        let tp = ToolPaths::new(true, tmp.path().join("alias"));
        let mapped = tp.map(&dir.join("pg")).expect("map");
        assert!(fits_ansi(&mapped), "{mapped:?}");
        assert!(mapped.ends_with("pg"), "missing tail kept: {mapped:?}");
        assert_eq!(
            std::fs::canonicalize(mapped.parent().expect("parent")).expect("canon mapped"),
            std::fs::canonicalize(&dir).expect("canon dir")
        );
    }

    #[test]
    fn without_short_names_a_private_junction_is_made_once_and_reused() {
        if !cyrillic_does_not_fit() {
            return;
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        let profile = tmp.path().join(CYRILLIC);
        let data = profile.join("AppData").join("data");
        std::fs::create_dir_all(&data).expect("mkdir");
        std::fs::write(data.join("marker"), b"x").expect("write");
        let base = tmp.path().join("alias");
        let tp = ToolPaths::new(false, base.clone());

        let mapped = tp.map(&data.join("marker")).expect("map");
        assert!(fits_ansi(&mapped), "{mapped:?}");
        assert!(mapped.starts_with(&base), "{mapped:?}");
        assert_eq!(std::fs::read(&mapped).expect("read through alias"), b"x");
        // anchored at the folder that does not fit: the rest of the path is kept
        assert!(mapped.ends_with(Path::new("AppData").join("data").join("marker")));
        assert!(
            sys::is_private_dir(&base),
            "alias base has a protected DACL"
        );
        assert_eq!(tp.map(&data.join("marker")).expect("again"), mapped);
        // another file under the same folder uses the same junction
        let other = tp.map(&profile.join("Programs")).expect("other");
        assert_eq!(other.parent(), mapped.ancestors().nth(3));
    }

    #[test]
    fn a_junction_pointing_elsewhere_is_replaced() {
        if !cyrillic_does_not_fit() {
            return;
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join(CYRILLIC);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let elsewhere = tmp.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).expect("mkdir");
        let base = tmp.path().join("alias");
        let tp = ToolPaths::new(false, base.clone());
        let mapped = tp.map(&dir).expect("map");
        std::fs::remove_dir(&mapped).expect("remove junction");
        sys::create_junction(&mapped, &elsewhere).expect("junction elsewhere");
        assert_eq!(tp.map(&dir).expect("map again"), mapped);
        assert_eq!(
            std::fs::canonicalize(&mapped).expect("canon"),
            std::fs::canonicalize(&dir).expect("canon dir")
        );
    }

    #[test]
    fn an_alias_base_that_is_not_private_is_refused() {
        if !cyrillic_does_not_fit() {
            return;
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join(CYRILLIC);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let base = tmp.path().join("alias");
        std::fs::create_dir_all(&base).expect("plain dir, inherited DACL");
        let tp = ToolPaths::new(false, base.clone());
        match tp.map(&dir) {
            Err(ToolPathError::UnsafeAliasBase(p)) => assert_eq!(p, base),
            other => panic!("expected UnsafeAliasBase, got {other:?}"),
        }
    }

    #[test]
    fn path_hash_is_stable_and_case_insensitive() {
        assert_eq!(
            path_hash(Path::new(r"C:\Users\Пользователь")),
            path_hash(Path::new(r"c:\users\ПОЛЬЗОВАТЕЛЬ"))
        );
        assert_eq!(path_hash(Path::new("")), 0xcbf2_9ce4_8422_2325);
    }
}
