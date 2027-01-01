//! Storm Codex desktop shell (Tauri v2): one instance per user, supervises the bundled
//! Postgres and `storm-codex-server` ([`supervise::Stack`]), shows the app in a window on
//! `http://127.0.0.1:<port>/` and lives in the tray. Closing the window hides it (the server
//! keeps running for OBS); Quit, app exit and Windows session end stop the stack.

// No console window in release builds (debug keeps it for logs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backup;
mod command_names;
mod commands;
mod job;
mod lifecycle;
mod locale;
mod session;
mod supervise;
mod updater;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use storm_codex_supervisor::DataDir;
#[cfg(target_os = "macos")]
use tauri::menu::SubmenuBuilder;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use crate::lifecycle::{Lifecycle, StopOutcome};
use crate::supervise::{Stack, StopBudget};
use crate::updater::{CheckError, TauriSource, TickOutcome, UpdateStatus, Updater};

pub(crate) const MAIN: &str = "main";
const LOADING: &str = "loading";
pub(crate) const TITLE: &str = "Storm Codex";

/// State shared by the startup thread, the tray, the exit hooks, the session watcher and the
/// IPC commands.
pub struct Shell {
    /// Start/stop handshake: stop once, every caller waits for its end.
    life: Lifecycle<Stack>,
    logs: OnceLock<PathBuf>,
    /// Set once the window is up, when the build carries a real updater public key.
    updater: OnceLock<Arc<Updater<TauriSource>>>,
    /// Bound port of the embedded local server (used by tray shortcuts).
    port: OnceLock<u16>,
    /// Whether the main window should open visible when startup finishes (used when `--minimized`
    /// skips creating the splash WebView2 window).
    show_on_ready: AtomicBool,
    /// Restores maximized state once when reopening after an in-app update.
    maximize_on_open: AtomicBool,
    /// Remembers a tray "Open Companion" click before the main window exists.
    open_companion_on_ready: AtomicBool,
    /// Guards against duplicate concurrent `MAIN` WebView2 creation.
    opening_main: AtomicBool,
    /// Tray menu items kept so `set_ui_locale` updates them live.
    open_item: OnceLock<MenuItem<Wry>>,
    companion_item: OnceLock<MenuItem<Wry>>,
    /// Tray "Restart to update", enabled when an update is ready.
    restart_item: OnceLock<MenuItem<Wry>>,
    quit_item: OnceLock<MenuItem<Wry>>,
}

impl Shell {
    fn new() -> Self {
        Self {
            life: Lifecycle::new(),
            logs: OnceLock::new(),
            updater: OnceLock::new(),
            port: OnceLock::new(),
            show_on_ready: AtomicBool::new(true),
            maximize_on_open: AtomicBool::new(false),
            open_companion_on_ready: AtomicBool::new(false),
            opening_main: AtomicBool::new(false),
            open_item: OnceLock::new(),
            companion_item: OnceLock::new(),
            restart_item: OnceLock::new(),
            quit_item: OnceLock::new(),
        }
    }

    pub(crate) fn apply_tray_locale(&self, code: &str) {
        let s = locale::strings(code);
        let set = |label: &str, item: &OnceLock<MenuItem<Wry>>, text: &str| {
            if let Some(item) = item.get() {
                if let Err(e) = item.set_text(text) {
                    self.log(&format!("tray label update failed ({label}): {e}"));
                }
            }
        };
        set("open", &self.open_item, s.open);
        set("open_companion", &self.companion_item, s.open_companion);
        set("restart_update", &self.restart_item, s.restart_update);
        set("quit", &self.quit_item, s.quit);
    }

    fn log(&self, msg: &str) {
        let Some(dir) = self.logs.get() else {
            eprintln!("{msg}");
            return;
        };
        log_to(dir, msg);
    }

    fn tick_updater(&self, updater: &Updater<TauriSource>) -> Result<UpdateStatus, CheckError> {
        match updater.tick(&|m| self.log(m))? {
            TickOutcome::Status(status) => Ok(status),
            TickOutcome::Downloaded(status) => {
                match self.restart_item.get().map(|item| item.set_enabled(true)) {
                    Some(Ok(())) => self.log("update ready: tray item enabled"),
                    Some(Err(err)) => {
                        self.log(&format!("update ready: failed to enable tray item: {err}"));
                    }
                    None => self.log("update ready: tray item unavailable"),
                }
                Ok(status)
            }
        }
    }
}

fn log_to(dir: &Path, msg: &str) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let line = format!("[{secs}] {msg}\n");
    eprint!("{line}");
    let _ = std::fs::create_dir_all(dir);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("desktop.log"))
    {
        let _ = f.write_all(line.as_bytes());
    }
}

/// The terminating paths share one stop attempt, whichever caller runs it.
pub fn stop_stack(shell: &Shell, why: &str, budget: StopBudget) {
    let _ = stop_stack_checked(shell, why, budget);
}

/// Uses the shared terminating stop attempt and reports a failure to the updater.
pub fn stop_stack_checked(shell: &Shell, why: &str, budget: StopBudget) -> Result<(), String> {
    let outcome = shell.life.stop_for_exit(budget, |outcome| match outcome {
        StopOutcome::Stopped(used, Ok(())) => {
            shell.log(&format!("stopped ({why}, {used:?} budget)"))
        }
        StopOutcome::Stopped(used, Err(e)) => {
            shell.log(&format!("stop failed ({why}, {used:?} budget): {e}"))
        }
        StopOutcome::NothingRunning => {}
    });
    match outcome {
        StopOutcome::Stopped(_, Err(e)) => Err(e.to_string()),
        _ => Ok(()),
    }
}

fn main() {
    let shell = Arc::new(Shell::new());

    let mut builder = tauri::Builder::default();
    // Registered first (plugin requirement). A second launch only focuses this instance: two
    // shells on one data folder would fight over Postgres (`Postgres::start` restarts a
    // running cluster).
    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_window(app);
        }));
    }
    let setup_shell = shell.clone();
    // A tray-only start (autostart entry): no window until the user opens one.
    let minimized_arg = commands::starts_minimized(std::env::args_os());
    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![commands::MINIMIZED_ARG]),
        ));
    }
    let app = builder
        .manage(shell.clone())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::update_status,
            commands::app_version,
            commands::check_for_update_now,
            commands::install_update,
            commands::export_data,
            commands::import_data,
            commands::pick_replay_folder,
            commands::set_autostart,
            commands::get_autostart,
            commands::set_ui_locale,
        ])
        .on_window_event(|window, event| {
            // The close button hides to the tray; the server keeps running (OBS sources).
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            install_macos_menu(app.handle())?;
            let data_dir = data_root(app.handle()).ok();
            let initial_locale = data_dir
                .as_deref()
                .map(locale::read_saved_locale)
                .unwrap_or("en");
            let reopen = data_dir
                .as_deref()
                .and_then(commands::take_open_after_update);
            let minimized = commands::effective_starts_minimized(minimized_arg, reopen);
            setup_shell.maximize_on_open.store(
                matches!(reopen, Some(commands::ReopenAfterUpdate::Maximized)),
                Ordering::Release,
            );
            setup_shell
                .show_on_ready
                .store(!minimized, Ordering::Release);
            // Skip spawning a hidden splash WebView2 on `--minimized` autostart launches.
            if !minimized {
                create_loading_window(app.handle(), true, initial_locale)?;
            }
            create_tray(app.handle(), setup_shell.clone(), initial_locale)?;
            #[cfg(windows)]
            session::watch_session_end(setup_shell.clone());
            let handle = app.handle().clone();
            let shell = setup_shell.clone();
            std::thread::spawn(move || startup(handle, shell));
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(e) => {
            eprintln!("Storm Codex could not start: {e}");
            std::process::exit(1);
        }
    };
    app.run(move |handle, event| match event {
        // Clicking the Dock icon while the window is hidden reopens the window on macOS.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } => show_window(handle),
        // No window left (none is ever closed, only hidden): stay in the tray on non-macOS.
        // On macOS, window close is already intercepted by CloseRequested -> hide(), so
        // ExitRequested only fires on explicit Cmd+Q / Dock Quit / logout and must stop cleanly.
        #[cfg(not(target_os = "macos"))]
        RunEvent::ExitRequested { api, code, .. } if code.is_none() => {
            let _ = handle;
            api.prevent_exit();
        }
        RunEvent::ExitRequested { .. } => stop_stack(&shell, "exit requested", StopBudget::Full),
        RunEvent::Exit => stop_stack(&shell, "exit", StopBudget::Full),
        _ => {
            let _ = handle;
        }
    });
}

/// Resolves the folders, starts the stack, then swaps the loading window for the app window.
/// Any failure is shown in a native dialog naming the log folder, and the app exits.
fn startup(app: AppHandle, shell: Arc<Shell>) {
    let result = (|| -> Result<Stack, String> {
        let data_root = data_root(&app)?;
        let logs = DataDir::new(data_root.clone()).logs();
        let _ = shell.logs.set(logs);
        match commands::apply_autostart_default(&data_root.join(commands::AUTOSTART_MARKER), |on| {
            commands::set_autostart_now(&app, on)
        }) {
            Ok(true) => shell.log("autostart set to its default (off)"),
            Ok(false) => {}
            Err(e) => shell.log(&format!("autostart default not applied: {e}")),
        }
        let resources = resource_dir(&app)?;
        shell.log(&format!(
            "starting: resources {}, data {}",
            resources.display(),
            data_root.display()
        ));
        Stack::start(&resources, &data_root).map_err(|e| e.to_string())
    })();
    let (stack, failure) = match result {
        Ok(stack) => (Some(stack), None),
        Err(e) => (None, Some(e)),
    };
    let port = stack.as_ref().map(Stack::port);
    if !shell.life.finish_start(stack) {
        return; // Quit or session end meanwhile: that caller stops what was started.
    }
    let opened = match (port, failure) {
        (Some(port), _) => {
            // Register the IPC capability for this exact origin BEFORE publishing `shell.port`
            // so a lazy tray open can never create `MAIN` without its capability ready.
            if let Err(e) = app.add_capability(commands::main_capability(MAIN, port)) {
                Err(format!("could not register IPC capability: {e}"))
            } else {
                let _ = shell.port.set(port);
                shell.log(&format!("server healthy on 127.0.0.1:{port}"));
                let loading_visible = app
                    .get_webview_window(LOADING)
                    .map(|w| w.is_visible().unwrap_or(true));
                let show_on_ready = shell.show_on_ready.load(Ordering::Acquire);
                if should_defer_main_window(loading_visible, show_on_ready) {
                    if let Some(loading) = app.get_webview_window(LOADING) {
                        // `destroy`, not `close`: close is turned into hide by the window event handler.
                        let _ = loading.destroy();
                    }
                    shell.log("startup complete: main window deferred until opened from tray");
                    Ok(())
                } else if let Some(_guard) = claim_opening_main(&shell) {
                    let path = initial_main_path(
                        shell.open_companion_on_ready.swap(false, Ordering::AcqRel),
                    );
                    open_main_window_at(&app, &shell, port, path, true)
                        .map_err(|e| format!("could not open the window: {e}"))
                } else {
                    // A tray open already claimed `MAIN` creation right after `shell.port.set`.
                    Ok(())
                }
            }
        }
        (None, failure) => Err(failure.unwrap_or_else(|| "unknown error".into())),
    };
    if let Err(e) = opened {
        shell.log(&format!("startup failed: {e}"));
        stop_stack(&shell, "startup failed", StopBudget::Full);
        let logs = shell
            .logs
            .get()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "(unknown)".into());
        app.dialog()
            .message(format!(
                "Storm Codex could not start.\n\n{e}\n\nLog files: {logs}"
            ))
            .kind(MessageDialogKind::Error)
            .title(TITLE)
            .blocking_show();
        app.exit(1);
        return;
    }
    start_updater(&app, &shell);
}

/// Starts the update loop (first check now that the window is up, then every 6 h), unless the
/// build carries no real updater public key: updates are then unavailable (`update_status`
/// answers `none`), with one log line.
fn start_updater(app: &AppHandle, shell: &Arc<Shell>) {
    let pubkey = app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("pubkey"))
        .and_then(|k| k.as_str())
        .unwrap_or_default();
    if !updater::pubkey_is_usable(pubkey) {
        shell.log("updates disabled: this build has no updater public key");
        return;
    }
    let updater = Arc::new(Updater::new(TauriSource { app: app.clone() }));
    if shell.updater.set(updater.clone()).is_err() {
        return;
    }
    let thread_shell = shell.clone();
    let spawned = std::thread::Builder::new()
        .name("updater".into())
        .spawn(move || loop {
            // Failures were logged by the updater, and a busy cycle needs no scheduled retry.
            let _ = thread_shell.tick_updater(&updater);
            std::thread::sleep(updater::CHECK_INTERVAL);
        });
    if let Err(e) = spawned {
        shell.log(&format!("updater thread not started: {e}"));
    }
}

/// `app_local_data_dir()` (covered by the uninstaller's "delete app data" option). Debug
/// builds accept `STORM_CODEX_DATA_ROOT` to keep dev runs out of the real profile.
pub(crate) fn data_root(app: &AppHandle) -> Result<PathBuf, String> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("STORM_CODEX_DATA_ROOT") {
        return Ok(PathBuf::from(dir));
    }
    app.path()
        .app_local_data_dir()
        .map_err(|e| format!("no local app data folder: {e}"))
}

/// The bundle's resource folder. Debug builds accept `STORM_CODEX_RESOURCE_DIR` (a folder with
/// the server binary, `postgres/`, `web/`, `minimaps/`).
fn resource_dir(app: &AppHandle) -> Result<PathBuf, String> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("STORM_CODEX_RESOURCE_DIR") {
        return Ok(PathBuf::from(dir));
    }
    app.path()
        .resource_dir()
        .map_err(|e| format!("no resource folder: {e}"))
}

fn create_loading_window(app: &AppHandle, visible: bool, locale_code: &str) -> tauri::Result<()> {
    let url = format!("loading.html?lang={locale_code}");
    WebviewWindowBuilder::new(app, LOADING, WebviewUrl::App(url.into()))
        .title(TITLE)
        .inner_size(420.0, 260.0)
        .resizable(false)
        .center()
        .visible(visible)
        .build()?;
    Ok(())
}

fn main_window_visible(loading_visible: Option<bool>, show_on_ready: bool) -> bool {
    loading_visible.unwrap_or(show_on_ready)
}

fn should_defer_main_window(loading_visible: Option<bool>, show_on_ready: bool) -> bool {
    !main_window_visible(loading_visible, show_on_ready)
}

fn initial_main_path(open_companion: bool) -> &'static str {
    if open_companion {
        "/companion"
    } else {
        "/"
    }
}

struct OpeningMainGuard(Arc<Shell>);

impl Drop for OpeningMainGuard {
    fn drop(&mut self) {
        self.0.opening_main.store(false, Ordering::Release);
    }
}

fn claim_opening_main(shell: &Arc<Shell>) -> Option<OpeningMainGuard> {
    shell
        .opening_main
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .ok()
        .map(|_| OpeningMainGuard(shell.clone()))
}

fn focus_window(window: &tauri::WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

fn navigate_companion(shell: &Shell, window: &tauri::WebviewWindow, port: u16) {
    if let Ok(url) = format!("http://127.0.0.1:{port}/companion").parse() {
        if let Err(e) = window.navigate(url) {
            shell.log(&format!("could not open companion: {e}"));
        }
    }
}

/// Opens the app window on the local server at `path` and closes any loading window.
/// Idempotent: if `MAIN` already exists, shows it (and navigates to `/companion` when requested).
/// Callers must hold [`OpeningMainGuard`] so concurrent callers cannot race `build()`.
/// Navigation is guarded: only `http://127.0.0.1:<port>` loads in the window (it is the only
/// origin the IPC capability, registered once in `startup()`, trusts); web links open in the
/// system browser.
fn open_main_window_at(
    app: &AppHandle,
    shell: &Arc<Shell>,
    port: u16,
    path: &str,
    visible: bool,
) -> Result<(), String> {
    if !shell.life.can_show_window() {
        return Ok(());
    }
    let queued_companion = shell.open_companion_on_ready.swap(false, Ordering::AcqRel);
    let effective_path = initial_main_path(path == "/companion" || queued_companion);
    if let Some(window) = app.get_webview_window(MAIN) {
        if effective_path == "/companion" {
            navigate_companion(shell, &window, port);
        }
        if visible {
            focus_window(&window);
        }
        return Ok(());
    }
    let url: tauri::Url = format!("http://127.0.0.1:{port}{effective_path}")
        .parse()
        .map_err(|e| format!("{e}"))?;
    let maximized = visible && shell.maximize_on_open.swap(false, Ordering::AcqRel);
    let builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::External(url))
        .title(TITLE)
        .inner_size(1280.0, 800.0)
        .min_inner_size(800.0, 560.0)
        .center()
        .visible(visible)
        .maximized(maximized)
        .on_navigation({
            let shell = shell.clone();
            move |url| commands::guard_navigation(&shell, url, port)
        })
        .on_new_window({
            let shell = shell.clone();
            move |url, _features| {
                // `window.open` / `target=_blank`: never a second webview.
                commands::open_outside(&shell, &url);
                NewWindowResponse::Deny
            }
        });
    #[cfg(target_os = "macos")]
    let builder = {
        // WKWebView cancels every `<a download>` when no download handler is registered.
        // Route downloads into the user's Downloads folder with a non-clobbering filename.
        let shell = shell.clone();
        builder.on_download(move |webview, event| {
            match event {
                tauri::webview::DownloadEvent::Requested { destination, .. } => {
                    let dir = webview
                        .app_handle()
                        .path()
                        .download_dir()
                        .or_else(|_| webview.app_handle().path().desktop_dir())
                        .unwrap_or_else(|_| std::env::temp_dir());
                    let file_name = destination
                        .file_name()
                        .filter(|n| !n.is_empty())
                        .map(|n| n.to_os_string())
                        .unwrap_or_else(|| std::ffi::OsString::from("download"));
                    *destination = unique_download_path(&dir, &file_name);
                    shell.log(&format!("download started: {}", destination.display()));
                }
                tauri::webview::DownloadEvent::Finished { path, success, .. } => {
                    if success {
                        if let Some(p) = path {
                            shell.log(&format!("download finished: {}", p.display()));
                        }
                    } else {
                        shell.log("download failed");
                    }
                }
                _ => {}
            }
            true
        })
    };
    let window = builder.build().map_err(|e| e.to_string())?;
    if let Some(loading) = app.get_webview_window(LOADING) {
        // `destroy`, not `close`: close is turned into hide by the window event handler.
        let _ = loading.destroy();
    }
    if !shell.life.can_show_window() {
        let _ = window.hide();
        return Ok(());
    }
    // Pick up a rapid "Open Companion" click that arrived while WebView2 was building.
    if shell.open_companion_on_ready.swap(false, Ordering::AcqRel) {
        navigate_companion(shell, &window, port);
        focus_window(&window);
    } else if visible {
        let _ = window.set_focus();
    }
    Ok(())
}

/// Ensures the main window is shown at `path` (lazily creating its WebView2 off the tray
/// callback thread when startup deferred it).
fn ensure_main_window(app: &AppHandle, shell: &Arc<Shell>, path: &'static str) {
    if !shell.life.can_show_window() {
        return;
    }
    shell.show_on_ready.store(true, Ordering::Release);
    if path == "/companion" {
        shell.open_companion_on_ready.store(true, Ordering::Release);
    }
    if let Some(window) = app.get_webview_window(MAIN) {
        if path == "/companion" {
            shell
                .open_companion_on_ready
                .store(false, Ordering::Release);
            if let Some(&port) = shell.port.get() {
                navigate_companion(shell, &window, port);
            }
        }
        focus_window(&window);
        return;
    }
    if let Some(&port) = shell.port.get() {
        let Some(guard) = claim_opening_main(shell) else {
            return; // Another thread is already building `MAIN` and will pick up queued intent.
        };
        let app = app.clone();
        let thread_shell = shell.clone();
        let spawned = std::thread::Builder::new()
            .name("open-main".into())
            .spawn(move || {
                let _guard = guard;
                if let Err(e) = open_main_window_at(&app, &thread_shell, port, path, true) {
                    thread_shell.log(&format!("could not open the window: {e}"));
                }
            });
        if let Err(e) = spawned {
            shell.log(&format!("could not spawn window thread: {e}"));
        }
        return;
    }
    if let Some(loading) = app.get_webview_window(LOADING) {
        focus_window(&loading);
    }
}

/// Shows and focuses the app window (or the loading window while starting).
fn show_window(app: &AppHandle) {
    let Some(shell) = app.try_state::<Arc<Shell>>() else {
        return;
    };
    ensure_main_window(app, shell.inner(), "/");
}

/// Picks a non-clobbering path inside `dir` for a downloaded file.
#[cfg(target_os = "macos")]
fn unique_download_path(dir: &std::path::Path, file_name: &std::ffi::OsStr) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let path = std::path::Path::new(file_name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".into());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for i in 1..=9999u32 {
        let next = dir.join(format!("{stem} ({i}){ext}"));
        if !next.exists() {
            return next;
        }
    }
    candidate
}

/// Minimal macOS application menu so standard Cmd+Q and WKWebView clipboard shortcuts
/// (Cmd+C/V/X/A/Z) work out of the box.
#[cfg(target_os = "macos")]
fn install_macos_menu(app: &AppHandle) -> tauri::Result<()> {
    let app_menu = SubmenuBuilder::new(app, TITLE)
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;
    let edit_menu = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let menu = Menu::with_items(app, &[&app_menu, &edit_menu])?;
    app.set_menu(menu)?;
    Ok(())
}

/// Shows the main window and navigates it to `/companion` when the server port is known.
fn open_companion(app: &AppHandle, shell: &Arc<Shell>) {
    ensure_main_window(app, shell, "/companion");
}

fn create_tray(app: &AppHandle, shell: Arc<Shell>, locale_code: &str) -> tauri::Result<()> {
    let strings = locale::strings(locale_code);
    let open = MenuItem::with_id(app, "open", strings.open, true, None::<&str>)?;
    let _ = shell.open_item.set(open.clone());
    let companion = MenuItem::with_id(
        app,
        "open_companion",
        strings.open_companion,
        true,
        None::<&str>,
    )?;
    let _ = shell.companion_item.set(companion.clone());
    // Enabled by the updater once an update is downloaded and ready.
    let restart = MenuItem::with_id(
        app,
        "restart_update",
        strings.restart_update,
        false,
        None::<&str>,
    )?;
    let _ = shell.restart_item.set(restart.clone());
    let quit = MenuItem::with_id(app, "quit", strings.quit, true, None::<&str>)?;
    let _ = shell.quit_item.set(quit.clone());
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &companion, &restart, &separator, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip(TITLE)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event({
            let shell = shell.clone();
            move |app, event| match event.id().as_ref() {
                "open" => show_window(app),
                "open_companion" => open_companion(app, &shell),
                "restart_update" => {
                    let app = app.clone();
                    std::thread::spawn(move || {
                        if let Err(e) = commands::run_install(&app) {
                            if let Some(shell) = app.try_state::<Arc<Shell>>() {
                                shell.log(&format!("restart to update: {e}"));
                            }
                        }
                    });
                }
                "quit" => quit_app(app, shell.clone()),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Hides the windows, stops the stack off the UI thread, then exits.
fn quit_app(app: &AppHandle, shell: Arc<Shell>) {
    if !shell.life.request_stop() {
        return;
    }
    for window in app.webview_windows().values() {
        let _ = window.hide();
    }
    let app = app.clone();
    std::thread::spawn(move || {
        stop_stack(&shell, "quit", StopBudget::Full);
        app.exit(0);
    });
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    use super::{
        claim_opening_main, initial_main_path, main_window_visible, should_defer_main_window, Shell,
    };

    #[test]
    fn main_window_visibility_respects_loading_window_or_minimized_intent() {
        // Loading window present (normal launch): its current visibility wins.
        assert!(main_window_visible(Some(true), false));
        assert!(main_window_visible(Some(true), true));
        assert!(!main_window_visible(Some(false), true));
        assert!(!main_window_visible(Some(false), false));
        // Loading window skipped (--minimized): falls back to whether the user opened the tray.
        assert!(!main_window_visible(None, false));
        assert!(main_window_visible(None, true));
    }

    #[test]
    fn should_defer_main_window_is_inverse_of_visibility() {
        assert!(!should_defer_main_window(Some(true), false));
        assert!(!should_defer_main_window(Some(true), true));
        assert!(should_defer_main_window(Some(false), true));
        assert!(should_defer_main_window(Some(false), false));
        assert!(should_defer_main_window(None, false));
        assert!(!should_defer_main_window(None, true));
    }

    #[test]
    fn initial_main_path_selects_root_or_companion() {
        assert_eq!(initial_main_path(false), "/");
        assert_eq!(initial_main_path(true), "/companion");
    }

    #[test]
    fn claim_opening_main_guards_concurrency_and_resets_on_drop_and_panic() {
        let shell = Arc::new(Shell::new());

        let guard = claim_opening_main(&shell);
        assert!(guard.is_some(), "first claim succeeds");
        assert!(shell.opening_main.load(Ordering::Acquire));
        assert!(
            claim_opening_main(&shell).is_none(),
            "second concurrent claim rejected"
        );
        drop(guard);
        assert!(!shell.opening_main.load(Ordering::Acquire));

        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let guard = claim_opening_main(&shell);
            assert!(guard.is_some(), "claim after drop succeeds");
            assert!(shell.opening_main.load(Ordering::Acquire));
            panic!("simulated failure");
        }));
        assert!(panicked.is_err());
        assert!(
            !shell.opening_main.load(Ordering::Acquire),
            "drop guard resets flag on unwind"
        );

        assert!(
            claim_opening_main(&shell).is_some(),
            "claim after unwind succeeds"
        );
    }
}
