//! Welcome / import progress of the desktop app (`/welcome`, standalone mode only): progress bar, counts,
//! rejected and failed replays, and the states that need the user (no folder, not enough disk space).

use leptos::prelude::*;
use leptos::task::spawn_local;
use storm_web_core::{
    api_error::error_text,
    i18n, net,
    session::MatchSummary,
    standalone::{
        human_bytes, names_text, parse_names, phase_message, progress_percent, reprocess_message,
        Phase, Status,
    },
};

use crate::{
    layout::LiveBus,
    standalone::{rescan, use_standalone, use_status_poll, FolderEditor, CSS},
    ui::{use_operator, FolderIdentities, Link},
};

const PAGE_CSS: &str = r#"
.welcome .wbar{height:12px;border-radius:999px;background:var(--panel-2);border:1px solid var(--line);overflow:hidden;margin:6px 0 4px}
.welcome .wbar i{display:block;height:100%;background:var(--accent);transition:width .4s ease}
.welcome .wpct{font:12px var(--mono);color:var(--muted-2)}
.welcome .wtiles{display:flex;flex-wrap:wrap;gap:10px;margin-top:16px}
.welcome .wtile{min-width:120px;padding:10px 14px;border-radius:12px;background:var(--panel-2);border:1px solid var(--line)}
.welcome .wtile b{display:block;font:900 30px/1 var(--display)}
.welcome .wtile span{font:600 10px var(--mono);letter-spacing:.12em;text-transform:uppercase;color:var(--muted-2)}
.welcome .wmsg{font-size:15px;line-height:1.5;margin:0 0 12px}
.welcome .wmsg.bad{color:var(--loss-soft)}
.welcome details{margin-top:14px} .welcome summary{cursor:pointer;font:600 12px var(--mono)}
.welcome ul{margin:8px 0 0;padding-left:18px;font:12px var(--mono);line-height:1.7;overflow-wrap:anywhere}
"#;

fn tile(n: impl Fn() -> String + Send + Sync + 'static, label: String) -> impl IntoView {
    view! { <div class="wtile"><b>{n}</b><span>{label}</span></div> }
}

/// The page body. Only the values are reactive: the elements stay mounted across the polls, so an opened list
/// stays open and the progress bar animates.
#[component]
fn Body() -> impl IntoView {
    let status = use_standalone().status;
    // reads one value of the current status (the default before the first answer)
    fn read<T: Default>(status: RwSignal<Option<Status>>, f: impl Fn(&Status) -> T) -> T {
        status.with(|s| s.as_ref().map(f).unwrap_or_default())
    }
    let phase = Memo::new(move |_| status.with(|s| s.as_ref().map(|s| s.phase)));
    let pct = move || read(status, |s| progress_percent(s.done, s.total));
    let rejected = Memo::new(move |_| read(status, |s| s.rejected.clone()));
    let failed = Memo::new(move |_| read(status, |s| s.failed.clone()));
    let space = move || {
        read(status, |s| match (s.phase, s.free_bytes, s.needed_bytes) {
            (Phase::DiskFull, Some(free), Some(needed)) => {
                let free = human_bytes(free);
                let needed = human_bytes(needed);
                Some(i18n::t_args(
                    "welcome.disk_space",
                    &[("free", &free), ("needed", &needed)],
                ))
            }
            _ => None,
        })
    };
    let msg = RwSignal::new(None::<String>);
    view! {
        <div class="ds-panel">
            <p class=move || if phase.get() == Some(Phase::Error) { "wmsg bad" } else { "wmsg" }>
                <span class="ds-activity" role="status">
                    {move || matches!(phase.get(), Some(Phase::Seeding | Phase::Importing))
                        .then(|| view! { <crate::loading::ActivityMark /> })}
                    {move || status.with(|s| s.as_ref().is_some_and(|s|
                        s.phase == Phase::Ready && s.failed.is_empty()))
                        .then(|| view! { <crate::loading::ActivityMark complete=true /> })}
                    {move || read(status, phase_message)}
                </span>
            </p>
            {move || status.get().as_ref().and_then(reprocess_message).map(|m| view! { <p class="wmsg">{m}</p> })}
            // i18n-ignore
            <div style:display=move || if status.with(|s| s.as_ref().is_some_and(|s| matches!(s.phase, Phase::NoFolders | Phase::Error) || (s.phase == Phase::Ready && s.total == 0))) { "none" } else { "block" }>
                <div class="wbar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow=move || pct().to_string()>
                    <i style:width=move || format!("{}%", pct())></i>
                </div>
                <div class="wpct">{move || read(status, |s| {
                    let pct = progress_percent(s.done, s.total).to_string();
                    let done = s.done.to_string();
                    let total = s.total.to_string();
                    i18n::t_plural(
                        "welcome.progress",
                        i64::try_from(s.total).unwrap_or(i64::MAX),
                        &[("pct", &pct), ("done", &done), ("total", &total)],
                    )
                })}</div>
            </div>
            <div class="wtiles">
                {tile(move || read(status, |s| format!("{}/{}", s.done, s.total)), i18n::t("welcome.tile_processed"))}
                {tile(move || read(status, |s| s.duplicates.to_string()), i18n::t("welcome.tile_already_known"))}
                {tile(move || rejected.with(Vec::len).to_string(), i18n::t("welcome.tile_rejected"))}
                {tile(move || failed.with(Vec::len).to_string(), i18n::t("welcome.tile_failed"))}
            </div>
            // i18n-ignore
            <details style:display=move || if rejected.with(Vec::is_empty) { "none" } else { "block" }>
                <summary>{move || {
                    let count = rejected.with(Vec::len).to_string();
                    i18n::t_args("welcome.rejected_summary", &[("count", &count)])
                }}</summary>
                <ul>{move || rejected.get().into_iter().map(|r| view! { <li>{format!("{} — {}", r.file, error_text(&r.reason, &[]))}</li> }).collect_view()}</ul>
            </details>
            // i18n-ignore
            <details style:display=move || if failed.with(Vec::is_empty) { "none" } else { "block" }>
                <summary>{move || {
                    let count = failed.with(Vec::len).to_string();
                    i18n::t_args("welcome.failed_summary", &[("count", &count)])
                }}</summary>
                <ul>{move || failed.get().into_iter().map(|f| view! { <li>{f}</li> }).collect_view()}</ul>
            </details>
            <Show when=move || space().is_some()>
                <div class="sa-row" style="margin-top: 16px">
                    <span class="mono">{move || space().unwrap_or_default()}</span>
                    <button class="ds-btn" on:click=move |_| rescan(msg)>{i18n::t("standalone.rescan_now")}</button>
                    {move || msg.get().map(|m| {
                        // i18n-ignore
                        let class = if m.starts_with('✓') { "sa-ok" } else { "sa-err" };
                        view! { <span class=class>{m}</span> }
                    })}
                </div>
            </Show>
        </div>
    }
}

/// Saves `typed` into `operator_names` when it holds a dirty draft differing from `operator`.
pub(crate) fn save_manual_names_if_dirty(
    typed: RwSignal<Option<String>>,
    operator: RwSignal<Vec<String>>,
) {
    let Some(draft) = typed.try_get_untracked().flatten() else {
        return;
    };
    let names = parse_names(&draft);
    if operator.with_untracked(|cur| *cur == names) {
        let _ = typed.try_set(None);
        return;
    }
    // i18n-ignore
    let body = serde_json::json!({ "operator_names": names }).to_string();
    spawn_local(async move {
        // i18n-ignore
        if let Ok((s, _)) = net::write("PUT", "/api/admin/settings", Some(body), None).await {
            if (200..300).contains(&s) {
                let _ = operator.try_set(names);
                if typed.try_get_untracked().flatten().as_deref() == Some(draft.as_str()) {
                    let _ = typed.try_set(None);
                }
            }
        }
    });
}

/// Manual names are independent of the read-only folder detections, even while a draft is dirty.
#[component]
pub(crate) fn Identity(#[prop(optional)] draft: Option<RwSignal<Option<String>>>) -> impl IntoView {
    let operator = use_operator();
    let typed = draft.unwrap_or_else(|| RwSignal::new(None::<String>));
    let msg = RwSignal::new(None::<String>);
    let value = move || typed.get().unwrap_or_else(|| names_text(&operator.get()));
    let save = move || {
        let draft = typed.get_untracked();
        let names = parse_names(&value());
        // i18n-ignore
        let body = serde_json::json!({ "operator_names": names }).to_string();
        spawn_local(async move {
            // i18n-ignore
            let m = match net::write("PUT", "/api/admin/settings", Some(body), None).await {
                Ok((s, _)) if (200..300).contains(&s) => {
                    operator.set(names);
                    // the page may have been left during the request (disposed draft: nothing to clear)
                    if typed.try_get_untracked() == Some(draft) {
                        let _ = typed.try_set(None);
                    }
                    i18n::t("welcome.saved")
                }
                Ok((s, _)) => {
                    let status = s.to_string();
                    i18n::t_args("identity.save_http_error", &[("status", &status)])
                }
                Err(_) => i18n::t("identity.save_unreachable"),
            };
            let _ = msg.try_set(Some(m));
        });
    };
    view! {
        <div class="ds-panel" style="margin-top: 14px">
            <FolderIdentities />
            <div class="ds-label" style="margin-top: 14px">{i18n::t("welcome.manual_names_label")}</div>
            <p class="sa-none" style="margin: 0 0 10px">{i18n::t("welcome.manual_names_hint")}</p>
            <div class="sa-row">
                <input class="ds-input" style="min-width: 260px" placeholder=i18n::t("welcome.manual_names_placeholder")
                    prop:value=value on:input=move |ev| typed.set(Some(event_target_value(&ev)))
                    // i18n-ignore
                    on:keydown=move |ev| if ev.key() == "Enter" { ev.prevent_default(); save(); } />
                <button class="ds-btn" on:click=move |_| save()>{i18n::t("common.save")}</button>
                {move || msg.get().map(|m| {
                    // i18n-ignore
                    let class = if m.starts_with('✓') { "sa-ok" } else { "sa-err" };
                    view! { <span class=class>{m}</span> }
                })}
            </div>
        </div>
    }
}

#[derive(Clone)]
pub(crate) enum ReplayLookup {
    Found(i64, Option<String>),
    Empty,
    Failed,
}

pub(super) fn use_first_replay() -> Action<(), ReplayLookup> {
    let status = use_standalone().status;
    let imported = Memo::new(move |_| status.with(|s| s.as_ref().map(|s| s.done)));
    let bus = expect_context::<LiveBus>();
    let lookup = Action::new_local(|_: &()| async {
        match net::get_json::<serde_json::Value>("/api/matches?limit=1")
            .await
            .map(|v| MatchSummary::list_from_json(&v))
        {
            Ok(items) => items
                .into_iter()
                .find(|item| item.id > 0)
                .map_or(ReplayLookup::Empty, |item| {
                    ReplayLookup::Found(item.id, item.map)
                }),
            Err(_) => ReplayLookup::Failed,
        }
    });
    let result = lookup.value();
    let pending = lookup.pending();
    let last_request = StoredValue::new(None);
    // Finish the current read before checking for newer imports. Once a match is visible,
    // keep the link steady even when other files finish indexing.
    Effect::new(move |_| {
        let Some(done) = imported.get() else { return };
        let generation = (done, bus.matches.get());
        if !pending.get()
            && !result.with(|r| matches!(r, Some(ReplayLookup::Found(..))))
            && last_request.get_value() != Some(generation)
        {
            last_request.set_value(Some(generation));
            lookup.dispatch_local(());
        }
    });
    lookup
}

/// Setup and Welcome share the same archive answer for their link, destination and folder recovery.
#[component]
pub(super) fn FirstReplay(
    lookup: Action<(), ReplayLookup>,
    #[prop(optional)] on_review: Option<Callback<()>>,
) -> impl IntoView {
    let status = use_standalone().status;
    let map_labels = crate::ui::use_maps();
    let result = lookup.value();
    let pending = lookup.pending();
    let empty = move || {
        result.with(|r| matches!(r, Some(ReplayLookup::Empty)))
            && status.with(|s| {
                s.as_ref()
                    .is_some_and(|s| matches!(s.phase, Phase::Ready | Phase::NoFolders))
            })
    };
    let failed = move || result.with(|r| matches!(r, Some(ReplayLookup::Failed)));
    view! {
        <div class="ds-panel nexus-first-replay">
            <div>
                <strong>{i18n::t("first_replay.title")}</strong>
                <p>{move || match result.get() {
                    Some(ReplayLookup::Found(_, Some(map))) => map_labels.with(|ml| ml.label(&map)),
                    Some(ReplayLookup::Failed) => i18n::t("first_replay.unavailable"),
                    _ if empty() => i18n::t("first_replay.empty"),
                    _ => i18n::t("first_replay.sample_hint"),
                }}</p>
            </div>
            {move || if let Some(ReplayLookup::Found(id, _)) = result.get() { view! {
                <Link to=format!("/match/{id}?moment=0") class="ds-btn primary"
                    on:click=move |_| { if let Some(review) = on_review { review.run(()); } }>
                    {i18n::t("first_replay.review")}
                </Link>
            }.into_any() } else { view! {
                <Link to="/matches" class="ds-btn"
                    on:click=move |_| { if let Some(review) = on_review { review.run(()); } }>
                    {i18n::t("nav.matches")}
                </Link>
            }.into_any() }}
            <Show when=empty>
                <Link to="/setup?step=folders" class="ds-btn">{i18n::t("first_replay.choose_folder")}</Link>
            </Show>
            <Show when=failed>
                <button type="button" class="ds-btn" disabled=move || pending.get() on:click=move |_| { lookup.dispatch_local(()); }>
                    {i18n::t("first_replay.retry")}
                </button>
            </Show>
            <a class="ds-btn" target="_blank" rel="noreferrer" href="https://matella.github.io/storm-codex/#replay-preview">
                {i18n::t("first_replay.sample")}
            </a>
        </div>
    }
}

#[component]
pub fn Welcome() -> impl IntoView {
    let ctx = use_standalone();
    use_status_poll(ctx);
    let lookup = use_first_replay();
    let result = lookup.value();
    // the folder editor stays mounted while the status refreshes every second (keeps the typed path)
    let needs_folder = Memo::new(move |_| {
        ctx.status.with(|s| {
            s.as_ref().is_some_and(|s| {
                s.phase == Phase::NoFolders
                    || (s.phase == Phase::Ready
                        && result.with(|r| matches!(r, Some(ReplayLookup::Empty))))
            })
        })
    });
    let present = Memo::new(move |_| ctx.status.with(Option::is_some));
    view! {
        <div class="ds-page welcome">
            <style>{CSS}{PAGE_CSS}</style>
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("welcome.kicker")}</div>
                <h1 class="ds-title" style="cursor: default; font-size: clamp(44px, 7vw, 88px)">{i18n::t("welcome.title")}</h1>
                <div class="ds-subtitle" style="cursor: default">{i18n::t("welcome.subtitle")}</div>
            </header>
            <section class="ds-sec" style="margin-top: 34px">
                <Show when=move || !ctx.known.get()>
                    <div class="sa-none" role="status"><crate::loading::ActivityText label=i18n::t("loading.starting") /></div>
                </Show>
                <Show when=move || ctx.known.get() && !present.get()>
                    <div class="sa-none">{i18n::t("welcome.desktop_only")}</div>
                </Show>
                <Show when=move || present.get()>
                    <FirstReplay lookup=lookup />
                    <Body />
                    <Identity />
                </Show>
                <Show when=move || needs_folder.get()>
                    <div class="ds-panel" style="margin-top: 14px">
                        <div class="ds-label">{i18n::t("welcome.add_folder_title")}</div>
                        <p class="sa-none" style="margin: 0 0 10px">{i18n::t("welcome.add_folder_hint")}</p>
                        <FolderEditor />
                    </div>
                </Show>
            </section>
            <div class="sa-row" style="margin-top: 22px">
                <Link to="/" class="pill on">{i18n::t("welcome.continue")}</Link>
                <Link to="/admin" class="pill">{i18n::t("welcome.settings")}</Link>
            </div>
        </div>
    }
}
