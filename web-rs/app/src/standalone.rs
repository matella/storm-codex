//! Standalone (desktop) mode in the app: the import status shared by the layout, the welcome page and the
//! settings, its poller, the "This PC" settings section (with the desktop shell's backup export/import) and the
//! desktop shell's update banner. On the box
//! deployment `GET /api/standalone/status` answers 404 once at startup and nothing here shows or polls.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use leptos::{prelude::*, task::spawn_local, wasm_bindgen::JsCast};
use storm_web_core::{
    i18n, net,
    route::{app_href, app_path, startup_redirect},
    standalone::{
        autostart_args, autostart_error, backup_outcome, check_now_message, error_message,
        extras_with, extras_without, human_bytes, parse_autostart, parse_update_status, poll_ms,
        release_page_url, reloads_after, startup_target, update_failed_message, version_label,
        BackupAction, BackupOutcome, Status, StatusRequests, UpdateState, UpdateStatus,
        GET_AUTOSTART, PICK_REPLAY_FOLDER, SET_AUTOSTART, SET_UI_LOCALE,
    },
};

use crate::ui::use_interval;

/// `sessionStorage` key: the welcome redirect is decided once per session (tab).
// i18n-ignore
pub(crate) const WELCOME_DECIDED_KEY: &str = "standalone_welcome_decided";

/// Import status shared by the pages. `known` turns true after the startup request; `status` stays `None` on the
/// box deployment (404), so nothing standalone is shown there.
#[derive(Clone, Copy)]
pub struct Standalone {
    pub status: RwSignal<Option<Status>>,
    pub known: RwSignal<bool>,
    requests: RwSignal<StatusRequests>,
    last_fetched_ms: StoredValue<u64>,
}

pub fn use_standalone() -> Standalone {
    expect_context::<Standalone>()
}

/// Reads the status once (the only standalone request made on the box) and, on the first load of the session,
/// sends the user to `/welcome` while the import is not finished. Called by the layout, inside the router.
pub fn provide_standalone() -> Standalone {
    let ctx = Standalone {
        status: RwSignal::new(None),
        known: RwSignal::new(false),
        requests: RwSignal::new(StatusRequests::default()),
        last_fetched_ms: StoredValue::new(0),
    };
    provide_context(ctx);
    let nav = leptos_router::hooks::use_navigate();
    let location = leptos_router::hooks::use_location();
    spawn_local(async move {
        let status = net::get_value_or_not_found("/api/standalone/status")
            .await
            .ok()
            .flatten()
            .and_then(|v| Status::from_json(&v));
        if let Some(s) = &status {
            if net::session_get(WELCOME_DECIDED_KEY).is_none() {
                // one decision per session: redirected now, or ready -> never redirected again
                net::session_set(WELCOME_DECIDED_KEY, "1");
                let here = location.pathname.get_untracked();
                if app_path(&here) == "/" && !crate::layout::first_run_pending() {
                    if let Some(target) = startup_target(s.phase) {
                        if let Some(destination) = startup_redirect(
                            target,
                            &location.search.get_untracked(),
                            &location.hash.get_untracked(),
                        ) {
                            nav(&destination, Default::default());
                        }
                    }
                }
            }
        }
        let _ = ctx.last_fetched_ms.try_set_value(net::now_ms());
        ctx.status.set(status);
        ctx.known.set(true);
    });
    ctx
}

/// Polls the status while the calling page is mounted: every second during the import, every 10 s otherwise.
/// Waits for the startup request; stops for good on the box (no status) and when the page is left.
pub fn use_status_poll(ctx: Standalone) {
    fn step(ctx: Standalone, alive: Arc<AtomicBool>) {
        if !alive.load(Ordering::Relaxed) {
            return;
        }
        if !ctx.known.get_untracked() {
            net::after_ms(300, move || step(ctx, alive));
            return;
        }
        let Some(interval) = ctx
            .status
            .with_untracked(|s| s.as_ref().map(|s| poll_ms(s.phase)))
        else {
            return; // box deployment: nothing to poll
        };
        let last = ctx.last_fetched_ms.try_get_value().unwrap_or(0);
        if last > 0 {
            let elapsed = net::now_ms().saturating_sub(last);
            if elapsed < u64::from(interval) {
                let wait = (u64::from(interval) - elapsed) as u32;
                net::after_ms(wait.max(100), move || step(ctx, alive));
                return;
            }
        }
        let Some(request) = ctx
            .requests
            .try_update(StatusRequests::begin_poll)
            .flatten()
        else {
            net::after_ms(300, move || step(ctx, alive));
            return;
        };
        spawn_local(async move {
            let response = net::get_value_or_not_found("/api/standalone/status")
                .await
                .map(|opt| opt.and_then(|v| Status::from_json(&v)));
            if !alive.load(Ordering::Relaxed) {
                return;
            }
            let _ = ctx.last_fetched_ms.try_set_value(net::now_ms());
            if let Ok(status) = response {
                if ctx.requests.try_update(|r| r.accept_poll(request)) == Some(true) {
                    let absent = status.is_none();
                    if ctx.status.try_with_untracked(|old| *old != status) == Some(true) {
                        ctx.status.set(status);
                    }
                    if absent {
                        return;
                    }
                }
            }
            // A rejected reply cannot also change the polling cadence.
            let next = ctx
                .status
                .with_untracked(|s| s.as_ref().map_or(10_000, |s| poll_ms(s.phase)));
            net::after_ms(next, move || step(ctx, alive));
        });
    }
    let alive = Arc::new(AtomicBool::new(true));
    let flag = alive.clone();
    on_cleanup(move || flag.store(false, Ordering::Relaxed));
    step(ctx, alive);
}

/// `PUT /api/standalone/folders`; the new status, or the server's message (400 for a non-directory).
async fn put_folders(folders: Vec<String>) -> Result<Status, String> {
    // i18n-ignore
    let body = serde_json::json!({ "folders": folders }).to_string();
    // i18n-ignore
    match net::write("PUT", "/api/standalone/folders", Some(body), None).await {
        Ok((s, t)) if (200..300).contains(&s) => serde_json::from_str::<serde_json::Value>(&t)
            .ok()
            .and_then(|v| Status::from_json(&v))
            // i18n-ignore
            .ok_or_else(|| "invalid status".to_string()),
        Ok((s, t)) => Err(error_message(s, &t)),
        Err(_) => Err(i18n::t("standalone.network_error")),
    }
}

/// `POST /api/standalone/rescan` (202).
pub fn rescan(msg: RwSignal<Option<String>>) {
    spawn_local(async move {
        // i18n-ignore
        let m = match net::write("POST", "/api/standalone/rescan", None, None).await {
            Ok((s, _)) if (200..300).contains(&s) => i18n::t("standalone.rescan_queued"),
            // i18n-ignore
            Ok((s, t)) => format!("✗ {}", error_message(s, &t)),
            Err(_) => i18n::t("standalone.rescan_unreachable"),
        };
        msg.try_set(Some(m));
    });
}

/// Replay folders: the scanned ones (detected, or found under an extra folder) read-only, and the extra folders
/// the user saved, with add (path typed in) and remove. Only the extras are sent back (`PUT` body); the server's
/// refusal is shown inline.
#[component]
pub fn FolderEditor() -> impl IntoView {
    let ctx = use_standalone();
    let path = RwSignal::new(String::new());
    let error = RwSignal::new(None::<String>);
    let busy = Memo::new(move |_| ctx.requests.with(StatusRequests::saving));
    // memos: the rows are rebuilt only when a list changes, not at every poll
    let scanned = Memo::new(move |_| {
        ctx.status
            .with(|s| s.as_ref().map(|s| s.folders.clone()).unwrap_or_default())
    });
    let extras = Memo::new(move |_| {
        ctx.status.with(|s| {
            s.as_ref()
                .map(|s| s.extra_folders.clone())
                .unwrap_or_default()
        })
    });
    let save = move |next: Vec<String>, clear_input: bool| {
        if ctx.requests.try_update(StatusRequests::begin_save) != Some(true) {
            return;
        }
        spawn_local(async move {
            match put_folders(next).await {
                Ok(s) => {
                    ctx.status.try_set(Some(s));
                    error.try_set(None);
                    if clear_input {
                        path.try_set(String::new());
                    }
                }
                Err(e) => {
                    error.try_set(Some(e));
                }
            }
            ctx.requests.update(StatusRequests::finish_save);
        });
    };
    let add = move || {
        let next = ctx
            .status
            .with_untracked(|s| s.as_ref().map(|s| extras_with(s, &path.get_untracked())));
        match next {
            Some(Ok(next)) => save(next, true),
            Some(Err(e)) => error.set(Some(e)),
            None => {}
        }
    };
    let remove = move |target: &str| {
        if let Some(next) = ctx
            .status
            .with_untracked(|s| s.as_ref().map(|s| extras_without(s, target)))
        {
            save(next, false);
        }
    };
    let has_shell = tauri_invoke().is_some();
    let browse = move || {
        if ctx.requests.with_untracked(StatusRequests::saving) {
            return;
        }
        spawn_local(async move {
            match invoke(PICK_REPLAY_FOLDER).await {
                Ok(serde_json::Value::String(chosen)) => {
                    let next = ctx
                        .status
                        .try_with_untracked(|s| s.as_ref().map(|s| extras_with(s, &chosen)))
                        .flatten();
                    match next {
                        Some(Ok(next)) => save(next, false),
                        Some(Err(e)) => {
                            let _ = error.try_set(Some(e));
                        }
                        None => {}
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    let _ = error.try_set(Some(e));
                }
            }
        });
    };
    view! {
        <div class="sa-folders">
            <div class="sa-sub">{i18n::t("standalone.scanned_folders_sub")}</div>
            {move || {
                let list = scanned.get();
                if list.is_empty() {
                    view! { <div class="sa-none">{i18n::t("standalone.no_folder_yet")}</div> }.into_any()
                } else {
                    list.into_iter()
                        .map(|f| view! { <div class="sa-folder"><span class="mono">{f}</span></div> })
                        .collect_view()
                        .into_any()
                }
            }}
            <div class="sa-sub" style="margin-top: 10px">{i18n::t("standalone.extra_folders_sub")}</div>
            {move || {
                let list = extras.get();
                if list.is_empty() {
                    view! { <div class="sa-none">{i18n::t("standalone.none_added")}</div> }.into_any()
                } else {
                    list.into_iter()
                        .map(|f| {
                            let target = f.clone();
                            view! {
                                <div class="sa-folder">
                                    <span class="mono">{f}</span>
                                    <button class="ds-btn small danger" disabled=move || busy.get()
                                        on:click=move |_| remove(&target)>{i18n::t("common.remove")}</button>
                                </div>
                            }
                        })
                        .collect_view()
                        .into_any()
                }
            }}
            <div class="sa-row">
                <input class="ds-input" style="flex: 1; min-width: 240px" aria-label=i18n::t("standalone.folder_placeholder") placeholder=i18n::t("standalone.folder_placeholder")
                    prop:value=move || path.get() on:input=move |e| path.set(event_target_value(&e))
                    // i18n-ignore
                    on:keydown=move |e| if e.key() == "Enter" { add() } />
                {has_shell.then(|| view! {
                    <button type="button" class="ds-btn" disabled=move || busy.get()
                        on:click=move |_| browse()>{i18n::t("standalone.browse_folder")}</button>
                })}
                <button class="ds-btn primary" disabled=move || busy.get() on:click=move |_| add()>{i18n::t("standalone.add_folder")}</button>
            </div>
            // i18n-ignore
            {move || error.get().map(|e| view! { <div class="sa-err">{format!("✗ {e}")}</div> })}
        </div>
    }
}

/// Styles shared by the welcome page and the "This PC" section.
pub const CSS: &str = r#"
.sa-folders{display:flex;flex-direction:column;gap:8px}
.sa-folder{display:flex;align-items:center;gap:10px;padding:8px 0;border-bottom:1px solid var(--line)}
.sa-folder .mono{flex:1;min-width:0;overflow-wrap:anywhere;font-size:12px}
.sa-row{display:flex;flex-wrap:wrap;gap:8px;align-items:center}
.sa-err{font:12px var(--mono);color:var(--loss-soft)}
.sa-ok{font:12px var(--mono);color:var(--win)}
.sa-none{font:12px var(--mono);color:var(--kicker)}
.sa-sub{font:600 11px var(--mono);color:var(--muted-2)}
.sa-kv{display:grid;grid-template-columns:max-content 1fr;gap:6px 16px;font-size:13px}
.sa-kv .mono{font-size:12px;overflow-wrap:anywhere}
.sa-privacy{margin:14px 0 0;font-weight:600}
.sa-update{display:flex;align-items:center;gap:12px;flex-wrap:wrap;padding:8px 16px;background:rgba(93,202,165,.1);border-bottom:1px solid rgba(93,202,165,.35);font-size:13px}
.sa-update-notes{flex-basis:100%;white-space:pre-line;margin:0;line-height:1.5}
.sa-version{display:flex;align-items:center;gap:12px;flex-wrap:wrap;padding:8px 16px;border-bottom:1px solid var(--line);font-size:13px}
"#;

/// OBS browser-source URLs, built from the running origin (never a fixed port).
fn obs_urls() -> Vec<(String, String)> {
    let o = net::origin();
    [
        (i18n::t("standalone.obs_cast_overlay"), "/cast/overlay"),
        (i18n::t("standalone.obs_queue"), "/queue"),
        (i18n::t("standalone.obs_ticker"), "/ticker"),
        (i18n::t("standalone.obs_widget"), "/widget"),
    ]
    .into_iter()
    .map(|(label, path)| (label, format!("{o}{}", app_href(path))))
    .collect()
}

/// Settings section "This PC" (Admin page), shown only in standalone mode.
#[component]
pub fn ThisPc(num: Signal<u32>) -> impl IntoView {
    let ctx = use_standalone();
    use_status_poll(ctx);
    let msg = RwSignal::new(None::<String>);
    let desktop_ver = RwSignal::new(None::<String>);
    if tauri_invoke().is_some() {
        spawn_local(async move {
            // i18n-ignore
            if let Ok(v) = invoke("app_version").await {
                let _ = desktop_ver.try_set(v.as_str().map(str::to_string));
            }
        });
    }
    view! {
        <Show when=move || ctx.status.with(Option::is_some)>
            <style>{CSS}</style>
            <crate::pages::admin::Sec num=num title=i18n::t("standalone.this_pc") note=ViewFn::from(|| i18n::t("standalone.desktop_app"))>
                <div class="ds-panel">
                    <div class="ds-label">{i18n::t("standalone.replay_folders")}</div>
                    <FolderEditor />
                    <div class="sa-row" style="margin-top: 14px">
                        <button class="ds-btn" on:click=move |_| rescan(msg)>{i18n::t("standalone.rescan_now")}</button>
                        {move || msg.get().map(|m| {
                            // i18n-ignore
                            let class = if m.starts_with('✓') { "sa-ok" } else { "sa-err" };
                            view! { <span class=class>{m}</span> }
                        })}
                    </div>
                    <Autostart />
                    <Backup />
                    <crate::reference::ReferenceControls />
                    <div class="ds-label" style="margin-top: 18px">{i18n::t("standalone.about")}</div>
                    <div class="sa-kv">
                        <span>{i18n::t("standalone.data_location")}</span>
                        <span class="mono">{move || ctx.status.with(|s| s.as_ref().map(|s| s.data_dir.clone()).unwrap_or_default())}</span>
                        <span>{i18n::t("standalone.app_version")}</span>
                        <span class="mono">{move || desktop_ver.get().or_else(|| ctx.status.with(|s| s.as_ref().map(|s| s.version.clone()))).unwrap_or_default()}</span>
                    </div>
                    <p class="sa-privacy">{i18n::t("standalone.privacy_note")}</p>
                    <div class="ds-label" style="margin-top: 18px">{i18n::t("standalone.obs_sources")}</div>
                    <div class="sa-kv">
                        {obs_urls().into_iter().map(|(label, url)| view! {
                            <span>{label}</span>
                            <span class="mono" style="user-select: all">{url}</span>
                        }).collect_view()}
                    </div>
                </div>
            </crate::pages::admin::Sec>
        </Show>
    }
}

/// `window.__TAURI__.core` and its `invoke`, read defensively (absent in a browser and on the box).
fn tauri_invoke() -> Option<(leptos::wasm_bindgen::JsValue, js_sys::Function)> {
    // i18n-ignore
    let tauri = js_sys::Reflect::get(&js_sys::global(), &"__TAURI__".into()).ok()?;
    if !tauri.is_object() {
        return None;
    }
    // i18n-ignore
    let core = js_sys::Reflect::get(&tauri, &"core".into()).ok()?;
    if !core.is_object() {
        return None;
    }
    // i18n-ignore
    let invoke = js_sys::Reflect::get(&core, &"invoke".into())
        .ok()?
        .dyn_into::<js_sys::Function>()
        .ok()?;
    Some((core, invoke))
}

/// Readable reason of a rejected Tauri call: the string itself, an `Error`'s `message`, or the value as JSON.
fn rejection_reason(e: &leptos::wasm_bindgen::JsValue) -> String {
    if let Some(text) = e.as_string() {
        return text;
    }
    if e.is_object() {
        // i18n-ignore
        if let Some(m) = js_sys::Reflect::get(e, &"message".into())
            .ok()
            .and_then(|m| m.as_string())
        {
            return m;
        }
    }
    js_sys::JSON::stringify(e)
        .ok()
        .and_then(|s| s.as_string())
        .unwrap_or_default()
}

/// Syncs the active UI locale to the desktop shell so its tray menu and next startup splash match.
pub fn sync_shell_locale() {
    sync_shell_locale_code(i18n::active().code());
}

/// Syncs `code` to the desktop shell when running inside Tauri (no-op in a browser).
pub fn sync_shell_locale_code(code: &'static str) {
    if tauri_invoke().is_none() {
        return;
    }
    spawn_local(async move {
        // i18n-ignore
        let _ = invoke_with(SET_UI_LOCALE, Some(serde_json::json!({ "locale": code }))).await;
    });
}

/// Calls a Tauri command. `Ok` with the answer as JSON (`Null` when it resolved with `undefined` or a value JSON
/// cannot hold), `Err` with the reason when the shell is missing, the call throws or the promise rejects. Never
/// panics whatever `window.__TAURI__` looks like.
async fn invoke(cmd: &str) -> Result<serde_json::Value, String> {
    invoke_with(cmd, None).await
}

/// [`invoke`] with an argument object (`args`, JSON).
async fn invoke_with(
    cmd: &str,
    args: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let (core, f) = tauri_invoke().ok_or_else(|| i18n::t("standalone.shell_unavailable"))?;
    let ret = match args {
        None => f.call1(&core, &cmd.into()),
        Some(a) => {
            let js = js_sys::JSON::parse(&a.to_string()).map_err(|e| rejection_reason(&e))?;
            f.call2(&core, &cmd.into(), &js)
        }
    }
    .map_err(|e| rejection_reason(&e))?;
    let value = wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&ret))
        .await
        .map_err(|e| rejection_reason(&e))?;
    Ok(js_sys::JSON::stringify(&value)
        .ok()
        .and_then(|t| t.as_string())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(serde_json::Value::Null))
}

/// "Start with Windows" checkbox of the "This PC" section: reads `get_autostart` once, writes `set_autostart({enabled})`.
/// Rendered only inside the shell (`window.__TAURI__`); disabled until the current value is known and while a change
/// runs; a refused change puts the box back and shows the reason inline.
#[component]
fn Autostart() -> impl IntoView {
    let on = RwSignal::new(None::<bool>);
    let busy = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let shell = tauri_invoke().is_some();
    if shell {
        spawn_local(async move {
            match invoke(GET_AUTOSTART).await {
                Ok(v) => {
                    let _ = on.try_set(parse_autostart(&v));
                }
                Err(reason) => {
                    let _ = error.try_set(Some(autostart_error(&reason)));
                }
            }
        });
    }
    let change = move |enabled: bool| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        error.set(None);
        spawn_local(async move {
            match invoke_with(SET_AUTOSTART, Some(autostart_args(enabled))).await {
                Ok(_) => {
                    let _ = on.try_set(Some(enabled));
                }
                Err(reason) => {
                    // The browser already toggled the box; re-setting the old value re-runs
                    // `prop:checked` (`set` always notifies) and puts it back.
                    let _ = on.try_set(Some(!enabled));
                    let _ = error.try_set(Some(autostart_error(&reason)));
                }
            }
            let _ = busy.try_set(false);
        });
    };
    shell.then(|| {
        view! {
            <div class="ds-label" style="margin-top: 18px">{i18n::t("standalone.startup")}</div>
            <div class="sa-row">
                <label>
                    <input type="checkbox"
                        prop:checked=move || on.get().unwrap_or(false)
                        disabled=move || on.get().is_none() || busy.get()
                        on:change=move |ev| change(event_target_checked(&ev)) />
                    {i18n::t("standalone.autostart_label")}
                </label>
                {move || error.get().map(|m| view! { <span class="sa-err">{m}</span> })}
            </div>
        }
    })
}

/// "Backup" block of the "This PC" section: export and import through the desktop shell's `export_data` /
/// `import_data` commands, called with **no argument** (the shell opens the native dialogs and asks for the import
/// confirmation itself). Rendered only inside the shell (`window.__TAURI__`); one command at a time, both buttons
/// disabled while it runs; the outcome (or the shell's rejection text) is shown inline; a finished import reloads
/// the page, whose data it replaced.
#[component]
fn Backup() -> impl IntoView {
    let busy = RwSignal::new(None::<BackupAction>);
    let outcome = RwSignal::new(None::<BackupOutcome>);
    let run = move |action: BackupAction| {
        if busy.get_untracked().is_some() {
            return;
        }
        busy.set(Some(action));
        outcome.set(None);
        spawn_local(async move {
            let result = invoke(action.command()).await;
            let out = backup_outcome(action, result.as_ref().map(|_| ()).map_err(String::as_str));
            if reloads_after(action, &out) {
                net::after_ms(1500, net::reload);
            }
            let _ = outcome.try_set(Some(out));
            let _ = busy.try_set(None);
        });
    };
    let label = move |action: BackupAction, idle: String| {
        move || {
            if busy.get() == Some(action) {
                match action {
                    BackupAction::Export => i18n::t("loading.backup"),
                    BackupAction::Import => i18n::t("loading.restore"),
                }
            } else {
                idle.clone()
            }
        }
    };
    tauri_invoke().is_some().then(|| {
        view! {
            <div class="ds-label" style="margin-top: 18px">{i18n::t("standalone.backup")}</div>
            <div class="sa-row">
                <button class="ds-btn" disabled=move || busy.get().is_some()
                    on:click=move |_| run(BackupAction::Export)>{move || (busy.get()==Some(BackupAction::Export)).then(|| view! { <crate::loading::ActivityMark /> })}{label(BackupAction::Export, i18n::t("standalone.export_data"))}</button>
                <button class="ds-btn" disabled=move || busy.get().is_some()
                    on:click=move |_| run(BackupAction::Import)>{move || (busy.get()==Some(BackupAction::Import)).then(|| view! { <crate::loading::ActivityMark /> })}{label(BackupAction::Import, i18n::t("standalone.import_backup"))}</button>
                {move || outcome.get().map(|o| {
                    let class = match o {
                        // i18n-ignore
                        BackupOutcome::Done(_) => "sa-ok",
                        // i18n-ignore
                        BackupOutcome::Cancelled(_) => "sa-none",
                        // i18n-ignore
                        BackupOutcome::Failed(_) => "sa-err",
                    };
                    view! { <span class=class>{o.text().to_string()}</span> }
                })}
            </div>
            <div class="sa-none" style="margin-top: 6px">
                {i18n::t("standalone.backup_note")}
            </div>
        }
    })
}

// i18n-ignore
const DEFERRED_UPDATE_KEY: &str = "deferred_update";

/// Version display and update controls of the desktop shell, rendered once, globally: always shows the running
/// build's version (`app_version`, fetched once on mount) and, while no update is ready, a "Check for updates"
/// button (`check_for_update_now`) with a brief busy state and an inline "You're up to date" confirmation when
/// nothing was found. Once an update is ready it shows the existing "Restart to update" banner instead. Polls
/// `update_status` every two seconds when `window.__TAURI__` exists; outside the shell it renders nothing and never
/// polls or fetches.
#[component]
pub fn UpdateBanner() -> impl IntoView {
    let shell = tauri_invoke().is_some();
    let update = RwSignal::new(UpdateStatus::default());
    let version = RwSignal::new(None::<String>);
    let busy = RwSignal::new(false);
    let checking = RwSignal::new(false);
    let failure = RwSignal::new(None::<String>);
    let check_message = RwSignal::new(None::<String>);
    let show_notes = RwSignal::new(false);
    let deferred = RwSignal::new(net::session_get(DEFERRED_UPDATE_KEY));
    let dismissed = move || update.with(|u| u.version.is_some() && u.version == deferred.get());
    let progress = move || update.with(|u| u.progress);
    let poll_epoch = RwSignal::new(0u32);
    if shell {
        let check = move || {
            let epoch = poll_epoch.get_untracked().wrapping_add(1);
            poll_epoch.set(epoch);
            spawn_local(async move {
                // i18n-ignore
                if let Ok(v) = invoke("update_status").await {
                    if poll_epoch.get_untracked() == epoch {
                        let next = parse_update_status(&v);
                        if update.with_untracked(|current| {
                            current.state != next.state || current.version != next.version
                        }) {
                            failure.set(None);
                            check_message.set(None);
                        }
                        if update.with_untracked(|current| current != &next) {
                            update.set(next);
                        }
                    }
                }
            })
        };
        check();
        use_interval(2_000, check);
        spawn_local(async move {
            // i18n-ignore
            if let Ok(v) = invoke("app_version").await {
                version.set(v.as_str().map(str::to_string));
            }
        });
    }
    let install = move |_| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        failure.set(None);
        spawn_local(async move {
            // on success the shell restarts the app: the button stays disabled meanwhile
            // i18n-ignore
            if let Err(reason) = invoke("install_update").await {
                failure.set(Some(update_failed_message(&reason)));
                busy.set(false);
            }
        })
    };
    let check_now = move |_| {
        if checking.get_untracked() {
            return;
        }
        checking.set(true);
        check_message.set(None);
        failure.set(None);
        spawn_local(async move {
            // i18n-ignore
            match invoke("check_for_update_now").await {
                Ok(v) => {
                    let status = parse_update_status(&v);
                    poll_epoch.update(|epoch| *epoch = epoch.wrapping_add(1));
                    check_message.set(check_now_message(&status));
                    update.set(status);
                }
                Err(reason) => failure.set(Some(update_failed_message(&reason))),
            }
            checking.set(false);
        });
    };
    view! {
        <style>{CSS}</style>
        <Show when=move || shell && update.with(|u| matches!(u.state, UpdateState::None | UpdateState::Failed))>
            <div class="sa-version">
                {move || version.get().and_then(|v| version_label(&v)).map(|l| view! {
                    // i18n-ignore
                    <span class="mono">"Storm Codex "{l}</span>
                })}
                <button class="ds-btn small" disabled=move || checking.get() on:click=check_now>
                    {move || checking.get().then(|| view! { <crate::loading::ActivityText label=i18n::t("loading.updates") /> })}
                    {move || (!checking.get()).then(|| {
                        if update.with(|u| u.state == UpdateState::Failed) {
                            i18n::t("update.retry")
                        } else {
                            i18n::t("update.check")
                        }
                    })}
                </button>
                {move || (update.with(|u| u.state == UpdateState::Failed) && failure.with(Option::is_none))
                    .then(|| view! { <span role="status" class="sa-err">{i18n::t("update.download_failed")}</span> })}
                {move || (update.with(|u| u.state == UpdateState::None)).then(|| check_message.get()).flatten()
                    .map(|m| view! { <span class="sa-none" role="status">{m}</span> })}
                {move || failure.get().map(|m| view! { <span class="sa-err">{m}</span> })}
            </div>
        </Show>
        <Show when=move || update.with(|u| matches!(u.state, UpdateState::Downloading | UpdateState::Verifying))>
            <div class="sa-update">
                <span role="status" class="ds-activity"><crate::loading::ActivityMark />{move || {
                    if update.with(|u| u.state == UpdateState::Verifying) {
                        i18n::t("update.verifying")
                    } else {
                        i18n::t("update.downloading")
                    }
                }}</span>
                <progress max="100" value=move || progress().and_then(|p| p.percent()).map(|p| p.to_string())
                    aria-label=i18n::t("update.progress")></progress>
                {move || progress().filter(|p| p.downloaded_bytes > 0).map(|p| {
                    let done = human_bytes(p.downloaded_bytes);
                    p.total_bytes.map_or(done.clone(), |total| format!("{done} / {}", human_bytes(total)))
                })}
            </div>
        </Show>
        <Show when=move || update.with(|u| u.state == UpdateState::Ready) && dismissed()>
            <div class="sa-version"><button type="button" class="ds-btn small" on:click=move |_| {
                net::session_set(DEFERRED_UPDATE_KEY, "");
                deferred.set(None);
            }>{i18n::t("update.available")}</button></div>
        </Show>
        <Show when=move || update.with(|u| u.state == UpdateState::Ready) && !dismissed()>
            <div class="sa-update">
                <span>{move || match update.with(|u| u.version.clone()) {
                    Some(v) => i18n::t_args("update.ready_version", &[("version", &v)]),
                    None => i18n::t("update.ready_generic"),
                }}</span>
                <button class="ds-btn primary small" disabled=move || busy.get() on:click=install>
                    {move || busy.get().then(|| view! { <crate::loading::ActivityText label=i18n::t("loading.restart") /> })}
                    {move || (!busy.get()).then(|| i18n::t("update.restart_button"))}
                </button>
                {move || update.with(|u| u.version.is_some()).then(|| view! {
                    <button type="button" class="ds-btn small" disabled=move || busy.get() on:click=move |_| {
                        if let Some(version) = update.with_untracked(|u| u.version.clone()) {
                            net::session_set(DEFERRED_UPDATE_KEY, &version);
                            deferred.set(Some(version));
                        }
                    }>{i18n::t("update.later")}</button>
                })}
                {move || update.with(|u| u.notes.is_some()).then(|| view! {
                    <button class="ds-btn small" aria-expanded=move || show_notes.get().to_string()
                        on:click=move |_| show_notes.update(|s| *s = !*s)>
                        {move || if show_notes.get() { i18n::t("update.hide_notes") } else { i18n::t("update.show_notes") }}
                    </button>
                })}
                // target=_blank: the desktop shell opens it in the system browser
                {move || update.with(|u| u.version.as_deref().and_then(release_page_url)).map(|href| view! {
                    <a href=href target="_blank" rel="noreferrer">{i18n::t("update.release_page")}</a>
                })}
                {move || failure.get().map(|m| view! { <span class="sa-err">{m}</span> })}
                // plain text node (escaped), never HTML
                {move || show_notes.get().then(|| update.with(|u| u.notes.clone())).flatten().map(|n| view! {
                    <p class="sa-update-notes">{n}</p>
                })}
            </div>
        </Show>
    }
}
