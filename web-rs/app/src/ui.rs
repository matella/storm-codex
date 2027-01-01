//! Shared pieces of the app: reference data and settings, and the `ds` components used by several
//! pages (`components/ds/index.tsx`).

use leptos::{prelude::*, task::spawn_local};
use storm_web_core::{
    aggregates::{AggFilter, MODES},
    herodetail::DimTalent,
    heroes::{Dim, DimHero},
    i18n::{self, dim_url},
    maps::{DimMap, MapLabels},
    net,
    route::app_href,
};

/// Shares hero reference data and keeps the last good map while a refreshed copy loads.
pub fn provide_dim() {
    let dim = RwSignal::new(Dim::default());
    provide_context(dim);
    let data = fetch_reference_json(|| dim_url("/api/dim/heroes"), DimHero::map_from_json);
    Effect::new(move |_| {
        if let Some(Ok(m)) = data.get() {
            dim.set(Dim::new(m));
        }
    });
}

pub fn use_dim() -> RwSignal<Dim> {
    expect_context::<RwSignal<Dim>>()
}

/// Shares battleground display names (`GET /api/dim/maps`) and keeps the last good map while refreshing.
pub fn provide_maps() {
    let maps = RwSignal::new(MapLabels::default());
    provide_context(maps);
    let data = fetch_reference_json(|| dim_url("/api/dim/maps"), DimMap::map_from_json);
    Effect::new(move |_| {
        if let Some(Ok(m)) = data.get() {
            maps.set(MapLabels::new(m));
        }
    });
}

pub fn use_maps() -> RwSignal<MapLabels> {
    expect_context::<RwSignal<MapLabels>>()
}

/// Talent reference data (`GET /api/dim/talents`, about 240 kB): loaded lazily, then shared across pages.
#[derive(Clone, Copy)]
struct Talents {
    map: RwSignal<std::collections::HashMap<String, DimTalent>>,
    started: RwSignal<bool>,
    fetched_rev: RwSignal<Option<u64>>,
}

pub fn provide_talents() {
    let t = Talents {
        map: RwSignal::new(Default::default()),
        started: RwSignal::new(false),
        fetched_rev: RwSignal::new(None),
    };
    provide_context(t);
    let refresh = crate::reference::use_reference().refresh;
    Effect::new(move |_| {
        if !t.started.get() {
            return;
        }
        let rev = refresh.get();
        if t.fetched_rev.get_untracked() == Some(rev) {
            return;
        }
        t.fetched_rev.set(Some(rev));
        spawn_local(async move {
            if let Ok(v) = net::get_value(&dim_url("/api/dim/talents")).await {
                if t.fetched_rev.try_get_untracked() == Some(Some(rev)) {
                    let _ = t.map.try_set(DimTalent::map_from_json(&v));
                }
            }
        });
    });
}

/// Talents by tree id; empty until loaded (names fall back to the decamelised id meanwhile).
pub fn use_talents() -> RwSignal<std::collections::HashMap<String, DimTalent>> {
    let t = expect_context::<Talents>();
    if !t.started.get_untracked() {
        t.started.set(true);
    }
    t.map
}

/// Focuses `target` when `/` is pressed outside editable controls (ignoring Ctrl/Meta/Alt).
pub fn use_slash_focus(target: NodeRef<leptos::html::Input>) {
    let handle = window_event_listener(leptos::ev::keydown, move |ev: web_sys::KeyboardEvent| {
        if ev.key() != "/" || ev.ctrl_key() || ev.meta_key() || ev.alt_key() {
            return;
        }
        if let Some(active) = document().active_element() {
            let tag = active.tag_name();
            // i18n-ignore
            if tag.eq_ignore_ascii_case("INPUT")
                // i18n-ignore
                || tag.eq_ignore_ascii_case("TEXTAREA")
                // i18n-ignore
                || tag.eq_ignore_ascii_case("SELECT")
                // i18n-ignore
                || active.get_attribute("contenteditable").is_some_and(|v| v != "false")
            {
                return;
            }
        }
        if let Some(el) = target.get_untracked() {
            ev.prevent_default();
            let _ = el.focus();
            el.select();
        }
    });
    on_cleanup(move || handle.remove());
}

/// Runs `f` every `ms` milliseconds until the calling component is disposed (`setInterval` with its cleanup).
pub fn use_interval(ms: u32, f: impl Fn() + Clone + 'static) {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    fn tick(ms: u32, alive: Arc<AtomicBool>, f: impl Fn() + Clone + 'static) {
        net::after_ms(ms, move || {
            if alive.load(Ordering::Relaxed) {
                f();
                tick(ms, alive, f);
            }
        });
    }
    let alive = Arc::new(AtomicBool::new(true));
    let flag = alive.clone();
    on_cleanup(move || flag.store(false, Ordering::Relaxed));
    tick(ms, alive, f);
}

/// Manual settings and verified folder identities have independent lifecycles: polling the
/// latter never overwrites a draft or an in-flight confirm/remove write.
#[derive(Clone, Copy)]
struct Operator {
    manual: RwSignal<Vec<String>>,
    folders: RwSignal<Vec<storm_web_core::standalone::FolderIdentity>>,
    toons: Memo<Vec<String>>,
    /// Saved `minimap_anchors` from the boot `/api/settings` fetch (`None` until loaded).
    minimap_anchors: RwSignal<Option<serde_json::Map<String, serde_json::Value>>>,
    /// Bumped when `manual` or `toons` changes *after* initial hydration so mount does not re-fetch stats 3×.
    stats_rev: RwSignal<u32>,
    poll_epoch: RwSignal<u32>,
    mutating: RwSignal<bool>,
}

pub fn provide_operator(standalone: crate::standalone::Standalone, bus: crate::layout::LiveBus) {
    let manual = RwSignal::new(Vec::<String>::new());
    let folders = RwSignal::new(Vec::<storm_web_core::standalone::FolderIdentity>::new());
    let toons = Memo::new(move |_| {
        folders.with(|folders| {
            let mut toons: Vec<_> = folders.iter().filter_map(|f| f.toon.clone()).collect();
            toons.sort_unstable();
            toons.dedup();
            toons
        })
    });
    let minimap_anchors = RwSignal::new(None::<serde_json::Map<String, serde_json::Value>>);
    let stats_rev = RwSignal::new(0u32);
    let poll_epoch = RwSignal::new(0u32);
    let mutating = RwSignal::new(false);
    provide_context(Operator {
        manual,
        folders,
        toons,
        minimap_anchors,
        stats_rev,
        poll_epoch,
        mutating,
    });
    // Track initial hydration so the server-provided baseline values do not trigger duplicate mount fetches.
    let manual_seeded = StoredValue::new_local(false);
    let boot_manual_pending = StoredValue::new_local(None::<Vec<String>>);
    Effect::new(move |prev: Option<Vec<String>>| {
        let cur = manual.get();
        if prev.is_some() {
            let is_boot = boot_manual_pending
                .try_update_value(|p| {
                    if p.as_ref() == Some(&cur) {
                        *p = None;
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
            if !is_boot {
                manual_seeded.set_value(true);
                let _ = stats_rev.try_update(|n| *n = n.wrapping_add(1));
            }
        }
        cur
    });
    let toons_seeded = StoredValue::new_local(false);
    let boot_toons_pending = StoredValue::new_local(None::<Vec<String>>);
    Effect::new(move |prev: Option<Vec<String>>| {
        let cur = toons.get();
        if prev.is_some() {
            let is_boot = boot_toons_pending
                .try_update_value(|p| {
                    if p.as_ref() == Some(&cur) {
                        *p = None;
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
            if !is_boot {
                toons_seeded.set_value(true);
                let _ = stats_rev.try_update(|n| *n = n.wrapping_add(1));
            }
        }
        cur
    });
    spawn_local(async move {
        if let Ok(v) = net::get_value("/api/settings").await {
            let anchors = v
                // i18n-ignore
                .get("minimap_anchors")
                .and_then(serde_json::Value::as_object)
                .cloned()
                .unwrap_or_default();
            let _ = minimap_anchors.try_set(Some(anchors));
            let next = storm_web_core::session::Settings::from_json(&v).operator_names;
            if manual_seeded.try_get_value() == Some(false) {
                let _ = manual_seeded.try_set_value(true);
                if manual.try_with_untracked(|cur| *cur != next) == Some(true) {
                    let _ = boot_manual_pending.try_set_value(Some(next.clone()));
                    let _ = manual.try_set(next);
                }
            }
        }
    });
    let present = Memo::new(move |_| standalone.status.with(Option::is_some));
    let folders_list = Memo::new(move |_| {
        standalone
            .status
            .with(|s| s.as_ref().map(|s| s.folders.clone()))
    });
    let pending = RwSignal::new(false);
    let rerun = RwSignal::new(false);
    let last_identity_ms = StoredValue::new(0u64);
    let refresh_inner = move |respect_interval: bool| {
        if !present.get_untracked() || mutating.get_untracked() {
            return;
        }
        if respect_interval {
            let last = last_identity_ms.try_get_value().unwrap_or(0);
            if last > 0 && net::now_ms().saturating_sub(last) < 2_500 {
                return;
            }
        }
        if pending.get_untracked() {
            rerun.set(true);
            return;
        }
        pending.set(true);
        spawn_local(async move {
            loop {
                if !present.try_get_untracked().unwrap_or(false)
                    || mutating.try_get_untracked().unwrap_or(false)
                {
                    let _ = rerun.try_set(false);
                    break;
                }
                let epoch = poll_epoch.get_untracked();
                if let Ok(next) = net::get_value("/api/standalone/identity")
                    .await
                    .map(|v| storm_web_core::standalone::FolderIdentity::list_from_json(&v))
                {
                    let _ = last_identity_ms.try_set_value(net::now_ms());
                    // Discard any poll that started before a confirm/remove mutation began.
                    if !mutating.try_get_untracked().unwrap_or(false)
                        && poll_epoch.try_get_untracked() == Some(epoch)
                        && folders.with_untracked(|current| *current != next)
                    {
                        if toons_seeded.try_get_value() == Some(false) {
                            let _ = toons_seeded.try_set_value(true);
                            let mut next_toons: Vec<_> =
                                next.iter().filter_map(|f| f.toon.clone()).collect();
                            next_toons.sort_unstable();
                            next_toons.dedup();
                            if toons.try_with_untracked(|cur| *cur != next_toons) == Some(true) {
                                let _ = boot_toons_pending.try_set_value(Some(next_toons));
                            }
                        }
                        let _ = folders.try_set(next);
                    } else if toons_seeded.try_get_value() == Some(false) {
                        let _ = toons_seeded.try_set_value(true);
                    }
                }
                if rerun.try_get_untracked() == Some(true) {
                    let _ = rerun.try_set(false);
                    continue;
                }
                break;
            }
            let _ = pending.try_set(false);
        });
    };
    let refresh = move || refresh_inner(false);
    let interval_refresh = move || refresh_inner(true);
    Effect::new(move |_| {
        present.track();
        folders_list.track();
        bus.matches.track();
        refresh();
    });
    use_interval(3_000, interval_refresh);
}

pub fn use_operator() -> RwSignal<Vec<String>> {
    expect_context::<Operator>().manual
}

pub fn use_minimap_anchors() -> RwSignal<Option<serde_json::Map<String, serde_json::Value>>> {
    expect_context::<Operator>().minimap_anchors
}

pub fn use_owner_toons() -> Memo<Vec<String>> {
    expect_context::<Operator>().toons
}

pub fn use_account_options() -> Memo<Vec<(String, String)>> {
    let op = expect_context::<Operator>();
    Memo::new(move |_| {
        op.manual.with(|manual| {
            op.folders
                .with(|folders| storm_web_core::standalone::account_options(manual, folders))
        })
    })
}

#[component]
pub fn FolderIdentities() -> impl IntoView {
    let op = expect_context::<Operator>();
    let folders = op.folders;
    let errors = RwSignal::new(std::collections::HashMap::<String, String>::new());

    let set_confirmed = move |toon: String, confirmed: bool| {
        let _ = folders.try_update(|fs| {
            for f in fs
                .iter_mut()
                .filter(|f| f.toon.as_deref() == Some(toon.as_str()))
            {
                f.confirmed = confirmed;
            }
        });
    };

    let toggle = move |toon: String, currently_confirmed: bool| {
        if op.mutating.try_get_untracked().unwrap_or(false) {
            return;
        }
        let target_names: Vec<String> = folders.with_untracked(|fs| {
            fs.iter()
                .filter(|f| f.toon.as_deref() == Some(toon.as_str()))
                .flat_map(storm_web_core::standalone::folder_names)
                .collect()
        });
        let _ = op.mutating.try_set(true);
        let _ = op.poll_epoch.try_update(|e| *e = e.wrapping_add(1));
        errors.update(|e| {
            e.remove(&toon);
        });
        set_confirmed(toon.clone(), !currently_confirmed);
        spawn_local(async move {
            let result = if currently_confirmed {
                net::write(
                    // i18n-ignore
                    "DELETE",
                    &format!(
                        "/api/admin/identity/confirm/{}",
                        storm_web_core::route::uri_component(&toon)
                    ),
                    None,
                    None,
                )
                .await
            } else {
                // i18n-ignore
                let body = serde_json::json!({ "toon": toon }).to_string();
                // i18n-ignore
                net::write("POST", "/api/admin/identity/confirm", Some(body), None).await
            };
            match result {
                Ok((s, _)) if (200..300).contains(&s) => {
                    // Sync the account's detected name(s) with `operator_names` so "My identity"
                    // and the first-launch in-game names input reflect the action immediately.
                    if !target_names.is_empty() {
                        let current = op.manual.try_get_untracked().unwrap_or_default();
                        let next_names = if currently_confirmed {
                            let keep: Vec<String> = folders
                                .try_with_untracked(|fs| {
                                    fs.iter()
                                        .filter(|f| {
                                            f.confirmed && f.toon.as_deref() != Some(toon.as_str())
                                        })
                                        .flat_map(storm_web_core::standalone::folder_names)
                                        .collect()
                                })
                                .unwrap_or_default();
                            storm_web_core::standalone::remove_identity_names(
                                &current,
                                &target_names,
                                &keep,
                            )
                        } else {
                            storm_web_core::standalone::merge_identity_names(
                                &current,
                                &target_names,
                            )
                        };
                        if next_names != current {
                            let body = serde_json::json!({
                                // i18n-ignore
                                "operator_names": next_names
                            })
                            .to_string();
                            match net::write(
                                // i18n-ignore
                                "PUT",
                                "/api/admin/settings",
                                Some(body),
                                None,
                            )
                            .await
                            {
                                Ok((ms, _)) if (200..300).contains(&ms) => {
                                    let _ = op.manual.try_set(next_names);
                                }
                                Ok((ms, _)) => {
                                    let status = ms.to_string();
                                    let _ = errors.try_update(|e| {
                                        e.insert(
                                            toon.clone(),
                                            i18n::t_args(
                                                "identity.save_http_error",
                                                &[("status", &status)],
                                            ),
                                        );
                                    });
                                }
                                Err(_) => {
                                    let _ = errors.try_update(|e| {
                                        e.insert(
                                            toon.clone(),
                                            i18n::t("identity.save_unreachable"),
                                        );
                                    });
                                }
                            }
                        }
                    }
                    // Refresh from the server so dropped-folder confirmed entries disappear cleanly on Remove.
                    if let Ok(next) = net::get_json::<serde_json::Value>("/api/standalone/identity")
                        .await
                        .map(|v| storm_web_core::standalone::FolderIdentity::list_from_json(&v))
                    {
                        let _ = folders.try_set(next);
                    }
                }
                Ok((s, _)) => {
                    set_confirmed(toon.clone(), currently_confirmed);
                    let status = s.to_string();
                    let _ = errors.try_update(|e| {
                        e.insert(
                            toon.clone(),
                            i18n::t_args("identity.save_http_error", &[("status", &status)]),
                        );
                    });
                }
                Err(_) => {
                    set_confirmed(toon.clone(), currently_confirmed);
                    let _ = errors.try_update(|e| {
                        e.insert(toon.clone(), i18n::t("identity.save_unreachable"));
                    });
                }
            }
            let _ = op.poll_epoch.try_update(|e| *e = e.wrapping_add(1));
            let _ = op.mutating.try_set(false);
        });
    };

    view! {
        <div class="sa-sub">{i18n::t("identity.detected_heading")}</div>
        {move || folders.with(|folders| {
            if folders.is_empty() {
                return view! { <div class="sa-none">{i18n::t("identity.none_yet")}</div> }.into_any();
            }
            folders.iter().map(|f| {
                let toon = f.toon.clone();
                let confirmed = f.confirmed;
                let error = toon.as_ref().and_then(|t| errors.with(|e| e.get(t).cloned()));
                let all_names = storm_web_core::standalone::folder_names(f);
                let display_name = if all_names.is_empty() {
                    i18n::t("identity.owner_not_detected")
                } else {
                    all_names.join(", ")
                };
                let folder_label = if f.folder.is_empty() {
                    toon.clone().unwrap_or_default()
                } else {
                    f.folder.clone()
                };
                view! {
                    <div class="sa-folder">
                        <span class="mono">{folder_label}</span>
                        <span>{display_name}</span>
                        {toon.map(|t| {
                            let click_toon = t.clone();
                            view! {
                                <span class="sa-identity-toggle">
                                    {if confirmed {
                                        view! { <span class="sa-ok">{i18n::t("identity.added_badge")}</span> }.into_any()
                                    } else {
                                        ().into_any()
                                    }}
                                    <button type="button" class="ds-btn"
                                        disabled=move || op.mutating.get()
                                        on:click=move |_| toggle(click_toon.clone(), confirmed)>
                                        {if confirmed { i18n::t("common.remove") } else { i18n::t("identity.add_button") }}
                                    </button>
                                </span>
                            }
                        })}
                        {error.map(|e| view! { <span class="sa-err">{e}</span> })}
                    </div>
                }
            }).collect_view().into_any()
        })}
    }
}

/// Portrait tone: the ring and the slash of a ban (`Tone` in ds/index.tsx).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Ban,
    Pick,
    Them,
    Plain,
    Loss,
    Red,
    Blue,
}

impl Tone {
    fn class(self) -> &'static str {
        match self {
            // i18n-ignore
            Tone::Ban => "ban",
            // i18n-ignore
            Tone::Pick => "pick",
            // i18n-ignore
            Tone::Them => "them",
            // i18n-ignore
            Tone::Loss => "loss",
            // i18n-ignore
            Tone::Red => "red",
            // i18n-ignore
            Tone::Blue => "blue",
            // i18n-ignore
            Tone::Plain => "plain",
        }
    }
}

/// Initials shown when a hero has no portrait.
pub fn initials(h: &str) -> String {
    let words: Vec<String> = h
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() {
                c
            } else {
                '\0'
            }
        })
        .filter(|c| *c != '\0')
        .collect::<String>()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let s: String = if words.len() > 1 {
        words.iter().filter_map(|w| w.chars().next()).collect()
    } else {
        words.first().cloned().unwrap_or_default()
    };
    let s: String = s.chars().take(2).collect::<String>().to_uppercase();
    if s.is_empty() {
        "?".into()
    } else {
        s
    }
}

/// Revision-keyed portrait URLs retry an earlier missing image and bypass a cached old one.
pub(crate) fn portrait_src(path: &str, revision: Option<&str>) -> String {
    match revision.filter(|_| path.starts_with("/images/heroes/")) {
        Some(revision) => format!(
            // i18n-ignore
            "{path}?ref={}",
            storm_web_core::route::uri_component(revision)
        ),
        None => path.to_owned(),
    }
}

/// Hero portrait with the ring of its universe; initials when there is no icon or it fails to load.
/// A9/A20: `eager` loads the above-the-fold cover/first-row portraits immediately with `fetchpriority="high"`
/// (the rest stay `loading="lazy"`); `captioned` marks the portrait decorative (`alt=""`) when the hero name is
/// already printed next to it, avoiding redundant alt text for screen readers.
#[component]
pub fn Portrait(
    #[prop(into)] hero: String,
    #[prop(default = 40)] size: u32,
    #[prop(default = Tone::Plain)] tone: Tone,
    #[prop(optional)] class: &'static str,
    #[prop(default = false)] eager: bool,
    #[prop(default = false)] captioned: bool,
) -> impl IntoView {
    let dim = use_dim();
    let broken = RwSignal::new(None::<String>);
    let revision = crate::reference::use_reference().revision;
    let h = hero.clone();
    let icon = move || {
        dim.with(|d| {
            d.icon(&h)
                .map(|p| revision.with(|r| portrait_src(p, r.as_deref())))
        })
    };
    let h2 = hero.clone();
    let ring = move || dim.with(|d| d.ring(Some(&h2)));
    let style = move || format!("--s: {size}px; --ring: {}", ring());
    let label = Signal::derive(move || dim.with(|d| d.label(&hero)));
    // i18n-ignore
    let loading = if eager { "eager" } else { "lazy" };
    // i18n-ignore
    let fetchpriority = if eager { "high" } else { "auto" };
    // i18n-ignore
    let decoding = "async";
    view! {
        <span class=format!("ds-pt ds-pt-{}{}{class}", tone.class(), if class.is_empty() { "" } else { " " }) style=style title=move || label.get()>
            {move || match icon() {
                Some(src) if !broken.with(|b| b.as_ref() == Some(&src)) => view! {
                    <img src=src.clone() alt=move || if captioned { String::new() } else { label.get() } loading=loading decoding=decoding fetchpriority=fetchpriority on:error=move |_| broken.set(Some(src.clone())) />
                }.into_any(),
                _ => view! { <span class="ds-ini">{move || initials(&label.get())}</span> }.into_any(),
            }}
            {(tone == Tone::Ban).then(|| view! { <i class="ds-slash"></i> })}
        </span>
    }
}

/// Round hero portrait with the colour of its universe (`Avatar`); initials when there is no icon or it fails.
#[component]
pub fn Avatar(hero: Option<String>, #[prop(default = 24)] size: u32) -> impl IntoView {
    let dim = use_dim();
    let broken = RwSignal::new(None::<String>);
    let revision = crate::reference::use_reference().revision;
    let h = hero.clone();
    let ring = Signal::derive(move || dim.with(|d| d.ring_var(h.as_deref())));
    let border = Signal::derive(move || {
        // i18n-ignore
        format!("{}px solid {}", (size as f64 / 16.0).max(1.5), ring.get())
    });
    let h = hero.clone();
    let icon = move || {
        dim.with(|d| {
            h.as_deref()
                .and_then(|x| d.icon(x))
                .map(|p| revision.with(|r| portrait_src(p, r.as_deref())))
        })
    };
    let label = Signal::derive(move || {
        hero.as_deref()
            .map(|h| dim.with(|d| d.label(h)))
            .unwrap_or_default()
    });
    // i18n-ignore
    let decoding = "async";
    view! {
        {move || match icon() {
            Some(src) if !broken.with(|b| b.as_ref() == Some(&src)) => view! {
                <img src=src.clone() alt=move || label.get() title=move || label.get() loading="lazy" decoding=decoding on:error=move |_| broken.set(Some(src.clone()))
                    style=move || format!("width: {size}px; height: {size}px; border-radius: 50%; object-fit: cover; border: {}; background: #181a22; flex-shrink: 0", border.get()) />
            }.into_any(),
            _ => view! {
                <span class="av" title=move || label.get()
                    style=move || format!("width: {size}px; height: {size}px; border: {}; color: {}; background: #181a22; font-size: {}px", border.get(), ring.get(), size as f64 * 0.34)>{move || initials(&label.get())}</span>
            }.into_any(),
        }}
    }
}

/// Section heading with its two-digit number. `sub` is plain text; `children`, when given, replace it with rich
/// content (a pill that toggles a list).
#[component]
pub fn SecHead(
    num: u32,
    #[prop(into)] title: String,
    #[prop(optional, into)] sub: Option<String>,
    #[prop(optional)] children: Option<ChildrenFn>,
) -> impl IntoView {
    view! {
        <div class="ds-sec-hd">
            <span class="num">{format!("{num:02}")}</span>
            <h2>{title}</h2>
            {match (children, sub) {
                (Some(c), _) => Some(view! { <small>{c()}</small> }.into_any()),
                (None, Some(s)) => Some(view! { <small>{s}</small> }.into_any()),
                (None, None) => None,
            }}
        </div>
    }
}

/// Link to an app page. A plain `<a>` with the real `/v2/...` href: the router takes over the click (client-side
/// navigation) and the browser still handles middle-click, copy link and open in a new tab.
#[component]
pub fn Link(
    #[prop(into)] to: String,
    #[prop(optional, into)] class: Signal<String>,
    #[prop(optional, into)] style: String,
    children: Children,
) -> impl IntoView {
    view! { <a href=app_href(&to) class=class style=style>{children()}</a> }
}

/// Shared index of reference data. Detail URLs remain available through the existing links.
#[component]
pub fn AtlasNav() -> impl IntoView {
    use storm_web_core::i18n::t;
    view! {
        <nav class="nexus-atlas-nav" aria-label=t("nexus.atlas")>
            <crate::layout::RailLink to="/maps" label=t("nav.maps") />
            <crate::layout::RailLink to="/heroes" label=t("nav.heroes") />
            <crate::layout::RailLink to="/patches" label=t("nav.patches") />
        </nav>
    }
}

pub type AnyJson = std::rc::Rc<dyn std::any::Any>;

/// Future type shared by all type-erased JSON resources so `LocalResource::new` monomorphizes once.
pub type AnyJsonFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<AnyJson, String>>>>;

/// Marker stored inside [`AnyJson`] when a conditional fetch is currently idle/skipped.
struct Skipped;

/// Sentinel value indicating a conditional [`JsonResource`] fetch was skipped.
pub fn skipped_json() -> AnyJson {
    std::rc::Rc::new(Skipped)
}

/// Type-erased JSON fetch resource backed by a single `LocalResource` monomorphization.
pub struct JsonResource<T> {
    raw: LocalResource<Result<AnyJson, String>>,
    _marker: std::marker::PhantomData<fn() -> T>,
}

impl<T> Clone for JsonResource<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for JsonResource<T> {}

impl<T: 'static> JsonResource<T> {
    pub fn get(&self) -> Option<Result<T, String>>
    where
        T: Clone,
    {
        self.raw.with(|opt| match opt.as_ref()? {
            Ok(v) => v.downcast_ref::<T>().cloned().map(Ok),
            Err(e) => Some(Err(e.clone())),
        })
    }

    pub fn is_ok(&self) -> Option<bool> {
        self.raw.with(|opt| match opt.as_ref()? {
            Ok(v) if v.is::<Skipped>() => None,
            Ok(_) => Some(true),
            Err(_) => Some(false),
        })
    }

    pub fn refetch(&self) {
        self.raw.refetch();
    }
}

fn fetch_boxed(url: Box<dyn Fn() -> String>) -> LocalResource<Result<serde_json::Value, String>> {
    LocalResource::new(move || {
        let u = url();
        async move { net::get_value(&u).await }
    })
}

fn fetch_any(load: Box<dyn Fn() -> AnyJsonFuture>) -> LocalResource<Result<AnyJson, String>> {
    LocalResource::new(load)
}

fn fetch_json_boxed(
    url: Box<dyn Fn() -> String>,
    parse: std::rc::Rc<dyn Fn(&serde_json::Value) -> AnyJson>,
) -> LocalResource<Result<AnyJson, String>> {
    fetch_any(Box::new(move || {
        let u = url();
        let parse = std::rc::Rc::clone(&parse);
        Box::pin(async move { net::get_value(&u).await.map(|v| parse(&v)) })
    }))
}

fn wrap_json_resource<T: 'static>(
    url: Box<dyn Fn() -> String>,
    parse: fn(&serde_json::Value) -> T,
) -> JsonResource<T> {
    let raw = fetch_json_boxed(
        url,
        std::rc::Rc::new(move |v| std::rc::Rc::new(parse(v)) as AnyJson),
    );
    JsonResource {
        raw,
        _marker: std::marker::PhantomData,
    }
}

fn wrap_opt_json_resource<T: 'static>(
    url: Box<dyn Fn() -> Option<String>>,
    parse: fn(&serde_json::Value) -> T,
) -> JsonResource<T> {
    let raw = fetch_any(Box::new(move || {
        let u = url();
        Box::pin(async move {
            match u {
                Some(u) => net::get_value(&u)
                    .await
                    .map(|v| std::rc::Rc::new(parse(&v)) as AnyJson),
                None => Ok(skipped_json()),
            }
        })
    }));
    JsonResource {
        raw,
        _marker: std::marker::PhantomData,
    }
}

/// Conditional JSON fetch: returns `None` from [`JsonResource::get`] while `url()` yields `None`.
pub fn fetch_opt_json<T: 'static>(
    url: impl Fn() -> Option<String> + 'static,
    parse: fn(&serde_json::Value) -> T,
) -> JsonResource<T> {
    wrap_opt_json_resource(Box::new(url), parse)
}

/// Conditional [`fetch_reference_json`]: tracks reference refreshes only while `url()` is `Some`.
pub fn fetch_opt_reference_json<T: 'static>(
    url: impl Fn() -> Option<String> + 'static,
    parse: fn(&serde_json::Value) -> T,
) -> JsonResource<T> {
    let refresh = crate::reference::use_reference().refresh;
    let url: Box<dyn Fn() -> Option<String>> = Box::new(url);
    wrap_opt_json_resource(
        Box::new(move || {
            let target = url();
            if target.is_some() {
                refresh.track();
            }
            target
        }),
        parse,
    )
}

/// Custom async loader sharing the single [`JsonResource`] `LocalResource` monomorphization.
pub fn fetch_erased_json<T: 'static>(
    load: impl Fn() -> AnyJsonFuture + 'static,
) -> JsonResource<T> {
    JsonResource {
        raw: fetch_any(Box::new(load)),
        _marker: std::marker::PhantomData,
    }
}

fn reference_boxed(url: Box<dyn Fn() -> String>) -> Box<dyn Fn() -> String> {
    let refresh = crate::reference::use_reference().refresh;
    Box::new(move || {
        refresh.track();
        url()
    })
}

fn operator_stats_boxed(url: Box<dyn Fn() -> String>) -> Box<dyn Fn() -> String> {
    let op = expect_context::<Operator>();
    let matches = expect_context::<crate::layout::LiveBus>().matches;
    let refresh = crate::reference::use_reference().refresh;
    Box::new(move || {
        refresh.track();
        matches.track();
        op.stats_rev.track();
        url()
    })
}

/// `GET url`, read again whenever a signal read by `url` changes (the page's filter, a live-bus counter): what a
/// `useQuery` with a key does in React. `None` while loading.
pub fn fetch(
    url: impl Fn() -> String + 'static,
) -> LocalResource<Result<serde_json::Value, String>> {
    fetch_boxed(Box::new(url))
}

/// Like [`fetch`], decoding through `serde_json::Value` + a `from_json` reader to avoid per-type `Deserialize` codegen.
pub fn fetch_json<T: 'static>(
    url: impl Fn() -> String + 'static,
    parse: fn(&serde_json::Value) -> T,
) -> JsonResource<T> {
    wrap_json_resource(Box::new(url), parse)
}

/// Re-read an active view after a standalone activation without remounting the page: reference dimensions, and
/// reads whose hero attribution a reference activation can repair in place (match detail, 2D replay, aggregates).
/// Keyed on `ReferenceSync::refresh`, so the first status poll does not read the page a second time.
pub fn fetch_reference(
    url: impl Fn() -> String + 'static,
) -> LocalResource<Result<serde_json::Value, String>> {
    fetch_boxed(reference_boxed(Box::new(url)))
}

/// Like [`fetch_reference`], decoding through `serde_json::Value` + a `from_json` reader.
pub fn fetch_reference_json<T: 'static>(
    url: impl Fn() -> String + 'static,
    parse: fn(&serde_json::Value) -> T,
) -> JsonResource<T> {
    wrap_json_resource(reference_boxed(Box::new(url)), parse)
}

/// Statistics read from the current replay corpus and operator settings, not just from a filter URL.
/// Reference activation can repair hero attribution in place, so they also follow the reference revision.
/// Decodes through `serde_json::Value` + a `from_json` reader to avoid per-type `Deserialize` codegen.
pub fn fetch_operator_stats_json<T: 'static>(
    url: impl Fn() -> String + 'static,
    parse: fn(&serde_json::Value) -> T,
) -> JsonResource<T> {
    wrap_json_resource(operator_stats_boxed(Box::new(url)), parse)
}

/// Track the revisions that invalidate operator statistics, including for custom reads.
pub(crate) fn operator_stats_url(
    url: impl Fn() -> String + 'static,
) -> impl Fn() -> String + 'static {
    let op = expect_context::<Operator>();
    let matches = expect_context::<crate::layout::LiveBus>().matches;
    let refresh = crate::reference::use_reference().refresh;
    move || {
        refresh.track();
        matches.track();
        op.stats_rev.track();
        url()
    }
}

/// Snapshot the archive URL and revision together, before any async read. A generation also changes
/// when a refresh keeps the same URL (import, reference activation or operator settings).
pub fn archive_generation(url: impl Fn() -> String + Send + Sync + 'static) -> Memo<(u64, String)> {
    let op = expect_context::<Operator>();
    let matches = expect_context::<crate::layout::LiveBus>().matches;
    let refresh = crate::reference::use_reference().refresh;
    Memo::new(move |previous: Option<&(u64, String)>| {
        refresh.track();
        matches.track();
        op.stats_rev.track();
        (previous.map_or(1, |(n, _)| n + 1), url())
    })
}

/// Style that gives a tile the in-game minimap of a map (`mapArt`).
pub fn map_art(map: &str) -> String {
    if !storm_web_core::aggregates::has_map_art(map) {
        return String::new();
    }
    format!(
        "--img: url('{}')",
        storm_web_core::aggregates::minimap_image(map)
    )
}

/// Pill that is "on" when `on` is true.
pub(crate) fn pill_class(on: bool) -> &'static str {
    if on {
        // i18n-ignore
        "ds-pill on"
    } else {
        // i18n-ignore
        "ds-pill"
    }
}

/// Filter bar shared by the aggregates (Heroes, Hero, Maps): mode, own games, account, dates (`AggFilterBar`).
/// `mine_label` adapts the wording ("My heroes" vs "My games").
#[component]
pub fn AggFilterBar(
    value: RwSignal<AggFilter>,
    #[prop(optional, into)] mine_label: Option<String>,
) -> impl IntoView {
    let mine_label = mine_label.unwrap_or_else(|| i18n::t("filter.mine_only"));
    let accounts = use_account_options();
    view! {
        <div class="ds-filterbar">
            {MODES
                .iter()
                .map(|&(label, m)| view! {
                    <button type="button" class=move || pill_class(value.with(|v| v.mode == m)) aria-pressed=move || value.with(|v| v.mode == m).to_string() on:click=move |_| value.update(|v| v.mode = m)>{i18n::tk(label)}</button>
                })
                .collect_view()}
            <span class="ds-sep"></span>
            <button type="button" class=move || pill_class(value.with(|v| v.mine)) aria-pressed=move || value.with(|v| v.mine).to_string() on:click=move |_| value.update(|v| v.mine = !v.mine)>{mine_label}</button>
            {move || {
                let list = accounts.get();
                (list.len() > 1).then(|| view! {
                    <select class="ds-input" prop:value=move || value.with(|v| v.account.clone().unwrap_or_default()) on:change=move |e| {
                        let v = event_target_value(&e);
                        value.update(|f| f.account = (!v.is_empty()).then_some(v));
                    }>
                        <option value="" selected=move || value.with(|v| v.account.is_none())>{i18n::t("filter.all_accounts")}</option>
                        {list.into_iter().map(|(a1, a)| {
                            let a2 = a1.clone();
                            view! { <option value=a1 selected=move || value.with(|v| v.account.as_deref() == Some(a2.as_str()))>{a}</option> }
                        }).collect_view()}
                    </select>
                })
            }}
            <label>{i18n::t("filter.from")}<input type="date" class="ds-input"
                prop:value=move || value.with(|v| v.from.clone().unwrap_or_default())
                on:input=move |e| { let v = event_target_value(&e); value.update(|f| f.from = (!v.is_empty()).then_some(v)); } /></label>
            <label>{i18n::t("filter.to")}<input type="date" class="ds-input"
                prop:value=move || value.with(|v| v.to.clone().unwrap_or_default())
                on:input=move |e| { let v = event_target_value(&e); value.update(|f| f.to = (!v.is_empty()).then_some(v)); } /></label>
            <Show when=move || value.with(|v| v.is_active())>
                <button type="button" class="ds-pill" on:click=move |_| value.set(AggFilter::default())>{i18n::t("filter.reset")}</button>
            </Show>
        </div>
    }
}
