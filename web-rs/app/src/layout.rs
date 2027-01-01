//! Top bar, live channel, toast and the two help modals. Port of `components/Layout.tsx`, `Onboarding.tsx` and
//! `WhatsNew.tsx`.

use leptos::{prelude::*, wasm_bindgen, wasm_bindgen::JsCast, web_sys};
use leptos_router::{components::Outlet, hooks::use_location, hooks::use_navigate};
use storm_web_core::{
    i18n::{self, ChipNotice, Locale, SwitchOutcome},
    live::{effects, reopen_effects, Effects},
    net,
    route::{
        app_base, app_href, app_path, first_run_pending_from, is_app_route, page_title,
        rail_active, startup_redirect, NavEntry, NAV,
    },
    whatsnew::{entries_since, APP_VERSION},
};

use crate::{
    pages::setup::SetupDone,
    reference::provide_reference,
    standalone::{provide_standalone, UpdateBanner},
    ui::{provide_dim, provide_maps, provide_operator, provide_talents, Link},
};
use storm_web_core::standalone::Phase;

// i18n-ignore
pub(crate) const SETUP_DONE_KEY: &str = "setup_done";
// i18n-ignore
pub(crate) const ONBOARDING_KEY: &str = "onboarding_done";
// i18n-ignore
pub(crate) const WHATSNEW_KEY: &str = "whatsnew_seen";

/// Trigger for opening the guided-tour `<Onboarding />` dialog from child pages (such as `/setup` Ready).
#[derive(Clone, Copy)]
pub(crate) struct TourTrigger(pub RwSignal<bool>);

pub(crate) fn first_run_pending() -> bool {
    first_run_pending_from(
        net::storage_get(SETUP_DONE_KEY).is_some(),
        net::storage_get(ONBOARDING_KEY).is_some(),
        net::session_get(SETUP_DONE_KEY).is_some(),
        net::session_get(ONBOARDING_KEY).is_some(),
    )
}

/// The signals pages read to know that data changed on the server (what `invalidateQueries` does in React): a page
/// reads its signal inside its fetch and so fetches again on each change.
#[derive(Clone, Copy)]
pub struct LiveBus {
    pub matches: RwSignal<u32>,
    pub patches: RwSignal<u32>,
    pub draft: RwSignal<u32>,
    pub cast: RwSignal<u32>,
    pub live: RwSignal<u32>,
    pub lobby: RwSignal<u32>,
}

fn bump(s: RwSignal<u32>) {
    s.update(|n| *n += 1);
}

/// A21: whether the browser both supports `document.startViewTransition` and the user allows motion
/// (`prefers-reduced-motion: reduce` skips it, as the spec requires). Feature-detected at call time (the
/// pinned `web-sys` has no typed binding for this newly-available API) so unsupported browsers (and the
/// reduced-motion case) fall back to plain navigation with no behaviour change.
fn start_view_transition_fn() -> Option<js_sys::Function> {
    let window = web_sys::window()?;
    let reduced = window
        // i18n-ignore
        .match_media("(prefers-reduced-motion: reduce)")
        .ok()
        .flatten()
        .is_some_and(|m| m.matches());
    if reduced {
        return None;
    }
    let document = window.document()?;
    let v = js_sys::Reflect::get(
        &document,
        &wasm_bindgen::JsValue::from_str("startViewTransition"),
    )
    .ok()?;
    v.is_function().then(|| v.unchecked_into())
}

/// A21: same-document view transitions on internal navigations, as progressive enhancement. A capture-phase
/// click listener on the app root runs before the router's own delegated click handling; when the API is
/// unsupported or motion is reduced, it does nothing and the normal click (and the router's handling of it)
/// proceeds unchanged. Same-origin links outside the app's routes are always handed to the browser (see below).
fn view_transition_click(
    ev: web_sys::MouseEvent,
    navigate: impl Fn(&str, leptos_router::NavigateOptions) + 'static,
) {
    if ev.default_prevented()
        || ev.button() != 0
        || ev.ctrl_key()
        || ev.meta_key()
        || ev.shift_key()
        || ev.alt_key()
    {
        return;
    }
    let Some(target) = ev
        .target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
    else {
        return;
    };
    let Some(a) = target
        // i18n-ignore
        .closest("a[href]")
        .ok()
        .flatten()
        .and_then(|e| e.dyn_into::<web_sys::HtmlAnchorElement>().ok())
    else {
        return;
    };
    // i18n-ignore
    if !a.target().is_empty() || a.has_attribute("download") {
        return;
    }
    // same-origin check: HtmlAnchorElement resolves `.origin()` against the current document
    let page_origin = web_sys::window().and_then(|w| w.location().origin().ok());
    if page_origin.as_deref() != Some(a.origin().as_str()) {
        return;
    }
    // A same-origin link outside the app's routes (`/api/...` exports, OBS sources) is a real document: load it as
    // the browser would. Merely returning is not enough, because the router's own click handling would still take
    // it over as an in-app navigation (blank page, no request) unless the link carries `download`/`target`.
    if !is_app_route(app_base(), &a.pathname()) {
        ev.prevent_default();
        if let Some(w) = web_sys::window() {
            let _ = w.location().assign(&a.href());
        }
        return;
    }
    // Avoid overlapping a document view transition with `/setup`'s own step-panel animation so
    // rapid `Continue` / stepper clicks stay responsive.
    let dest_pathname = a.pathname();
    let dest_path = app_path(&dest_pathname);
    let here_path = web_sys::window()
        .and_then(|w| w.location().pathname().ok())
        .map(|p| app_path(&p).to_owned());
    if dest_path == "/setup" && here_path.as_deref() == Some("/setup") {
        return;
    }
    let Some(start) = start_view_transition_fn() else {
        return;
    };
    // The fragment is part of the destination: `/match/42#msg-4821` comes from the chat search and
    // names a row of that match's chat feed. Dropping it here would navigate to the page and lose
    // the anchor, which is why it is carried over with the search string.
    let path = format!("{}{}{}", app_path(&a.pathname()), a.search(), a.hash());
    ev.prevent_default();
    let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
        navigate(&path, Default::default());
    });
    let this = web_sys::window()
        .and_then(|w| w.document())
        .map(wasm_bindgen::JsValue::from);
    let _ = start.call1(
        this.as_ref().unwrap_or(&wasm_bindgen::JsValue::UNDEFINED),
        cb.unchecked_ref(),
    );
}

fn nexus_view(path: &str) -> &'static str {
    match path.trim_matches('/').split('/').next() {
        // i18n-ignore
        Some("") | Some("companion") | Some("live") => "play",
        // i18n-ignore
        Some("matches" | "match") => "replays",
        Some(
            // i18n-ignore
            "chat" | "players" | "player" | "heroes" | "hero" | "maps" | "patches" | "patch"
            // i18n-ignore
            | "hero-changes" | "synergies" | "records" | "compare" | "trends" | "leagues",
        // i18n-ignore
        ) => "research",
        // i18n-ignore
        Some("scouting" | "cast" | "overlay-builder") => "production",
        // i18n-ignore
        _ => "settings",
    }
}

#[component]
pub(crate) fn RailLink(to: &'static str, label: String) -> impl IntoView {
    let loc = use_location();
    let on = move || rail_active(app_path(&loc.pathname.get()), to);
    view! {
        <a href=app_href(to) class=move || if on() { "on" } else { "" }
            aria-current=move || on().then_some("page")>{label}</a>
    }
}

#[component]
pub fn Layout() -> impl IntoView {
    // desktop app: import status (404 on the box: nothing shown), first-load redirect to /welcome
    crate::standalone::sync_shell_locale();
    let standalone = provide_standalone();
    provide_reference(standalone);
    provide_talents();
    provide_dim(); // reference data (universe rings)
    provide_maps(); // battleground display names
    let bus = LiveBus {
        matches: RwSignal::new(0),
        patches: RwSignal::new(0),
        draft: RwSignal::new(0),
        cast: RwSignal::new(0),
        live: RwSignal::new(0),
        lobby: RwSignal::new(0),
    };
    provide_context(bus);
    provide_operator(standalone, bus);
    let importing = move || {
        standalone
            .status
            .with(|s| s.as_ref().is_some_and(|s| s.phase != Phase::Ready))
    };
    let online = RwSignal::new(false);
    let flash = RwSignal::new(None::<(String, Option<&'static str>)>);
    let flash_generation = RwSignal::new(0u32);
    let new_patch = RwSignal::new(false);
    let tour = RwSignal::new(false);
    provide_context(TourTrigger(tour));
    let setup_done = RwSignal::new(!first_run_pending());
    provide_context(SetupDone(setup_done));

    let apply = move |e: Effects| {
        for (on, sig) in [
            (e.matches_changed, bus.matches),
            (e.patches_changed, bus.patches),
            (e.draft_changed, bus.draft),
            (e.cast_changed, bus.cast),
            (e.live_changed, bus.live),
            (e.lobby_changed, bus.lobby),
        ] {
            if on {
                bump(sig);
            }
        }
        if e.online {
            online.set(true);
        }
        if e.new_patch {
            new_patch.set(true);
        }
        if let Some(text) = e.flash {
            // Identical messages still have distinct lifetimes (e.g. replays on the same map).
            let generation = flash_generation.get_untracked().wrapping_add(1);
            flash_generation.set(generation);
            flash.set(Some((text, e.flash_to)));
            net::after_ms(6000, move || {
                if flash_generation.get_untracked() == generation {
                    flash.set(None);
                }
            });
        }
    };
    let opened = RwSignal::new(false); // has the channel connected once already
    net::start_live_full(move |ev| {
        // i18n-ignore
        if ev.kind == "open" {
            // after a reconnection, what was missed in between is read again
            apply(reopen_effects(opened.get_untracked()));
            opened.set(true);
            online.set(true);
        // i18n-ignore
        } else if ev.kind == "close" {
            online.set(false);
        } else {
            apply(effects(&ev.kind, ev.map.as_deref(), ev.name.as_deref()));
        }
    });

    // A21: capture-phase click listener (runs before the router's own delegated click handling) for
    // progressive-enhancement view transitions on internal navigations. `use_navigate()` is called here,
    // inside this component's render, where the Router context is live -- not inside the handler itself,
    // which later fires as a bare DOM callback with no active reactive Owner and would panic looking up
    // that context.
    let root_ref = NodeRef::<leptos::html::Div>::new();
    let navigate = use_navigate();
    let setup_navigate = navigate.clone();
    Effect::new(move |_| {
        let Some(el) = root_ref.get() else { return };
        let target: &web_sys::EventTarget = el.as_ref();
        let navigate = navigate.clone();
        let cb = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web_sys::MouseEvent| {
            view_transition_click(ev, navigate.clone())
        })
            as Box<dyn FnMut(web_sys::MouseEvent)>);
        let _ = target.add_event_listener_with_callback_and_bool(
            // i18n-ignore
            "click",
            cb.as_ref().unchecked_ref(),
            true,
        );
        // The layout mounts once for the app's whole lifetime (it wraps every route), so this listener
        // is never removed; `forget` keeps the closure alive for as long as it can fire.
        cb.forget();
    });

    // the dot disappears when the Patch Notes page is visited
    let loc = use_location();
    Effect::new(move |_| {
        if !matches!(app_path(&loc.pathname.get()), "/" | "/welcome")
            || setup_done.get_untracked()
            || !first_run_pending()
        {
            return;
        }
        if let Some(destination) = startup_redirect("/setup", &loc.search.get(), &loc.hash.get()) {
            setup_navigate(
                &destination,
                leptos_router::NavigateOptions {
                    replace: true,
                    ..Default::default()
                },
            );
        }
    });
    let rail_open = RwSignal::new(false);
    let rail_toggle = NodeRef::<leptos::html::Button>::new();
    Effect::new(move |_| {
        rail_open.set(false);
        if app_path(&loc.pathname.get()).starts_with("/patches") {
            new_patch.set(false);
        }
    });

    // Grouped/dropdown nav: which category (if any) is currently open. Closed on outside
    // click, Escape, leaving the group with focus, or picking an item.
    let nav_open = RwSignal::new(None::<i18n::Key>);
    Effect::new(move |_| {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let click_cb =
            wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web_sys::MouseEvent| {
                if nav_open.get_untracked().is_none() {
                    return;
                }
                let inside = ev
                    .target()
                    .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                    // i18n-ignore
                    .and_then(|t| t.closest(".ds-navgroup").ok().flatten())
                    .is_some();
                if !inside {
                    nav_open.set(None);
                }
            })
                as Box<dyn FnMut(web_sys::MouseEvent)>);
        let _ =
            document.add_event_listener_with_callback("click", click_cb.as_ref().unchecked_ref());
        click_cb.forget();

        let key_cb =
            wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web_sys::KeyboardEvent| {
                // i18n-ignore
                if ev.key() != "Escape" {
                    return;
                }
                if nav_open.get_untracked().is_none() {
                    if rail_open.get_untracked() {
                        rail_open.set(false);
                        if let Some(button) = rail_toggle.get_untracked() {
                            let _ = button.focus();
                        }
                    }
                    return;
                }
                // The key event originates at the focused element. Only return focus from
                // the open disclosure, not from another trigger or the rest of the page.
                let trigger = ev
                    .target()
                    .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                    // i18n-ignore
                    .and_then(|t| t.closest(".ds-navgroup").ok().flatten())
                    .and_then(|g| {
                        g.query_selector("button[aria-expanded=true]")
                            .ok()
                            .flatten()
                    })
                    .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok());
                if let Some(trigger) = trigger {
                    let _ = trigger.focus();
                }
                nav_open.set(None);
            })
                as Box<dyn FnMut(web_sys::KeyboardEvent)>);
        let _ =
            document.add_event_listener_with_callback("keydown", key_cb.as_ref().unchecked_ref());
        key_cb.forget();
    });

    // A6: per-route document.title (was always "Storm Codex"), and focus moved to the page heading so
    // screen readers and keyboard users get a cue that the route changed.
    Effect::new(move |_| {
        let title = i18n::tk(page_title(app_path(&loc.pathname.get())));
        if let Some(document) = web_sys::window().and_then(|w| w.document()) {
            // i18n-ignore
            document.set_title(&format!("{title} · Storm Codex"));
            if let Ok(Some(h)) = document.query_selector("#main h1, #main .ds-title") {
                if h.get_attribute("tabindex").is_none() {
                    let _ = h.set_attribute("tabindex", "-1");
                }
                if let Some(el) = h.dyn_ref::<web_sys::HtmlElement>() {
                    let _ = el.focus();
                }
            }
        }
    });

    view! {
        <div class="ds-app" node_ref=root_ref>
            <a class="ds-skip" href="#main">{i18n::t("layout.skip_to_content")}</a>
            <header class="ds-top">
                // i18n-ignore
                <Link to="/" class="ds-brand"><crate::loading::ActivityMark working=false />"STORM "<b>"CODEX"</b></Link>
                <div class="ds-top-tools">
                    <button type="button" class="ds-btn nexus-nav-toggle" node_ref=rail_toggle
                        aria-controls="nexus-navigation" aria-expanded=move || rail_open.get().to_string()
                        on:click=move |_| rail_open.update(|open| *open = !*open)>{i18n::t("nexus.navigation")}</button>
                    <button type="button" class="ds-help" title=i18n::t("layout.help_title") aria-label=i18n::t("layout.help_title") on:click=move |_| tour.set(true)>"?"</button>
                    <LangChip />
                    <span class=move || if online.get() { "ds-live" } else { "ds-live off" }>
                        <i></i>
                        {move || if online.get() { i18n::t("layout.online") } else { i18n::t("layout.offline") }}
                    </span>
                </div>
            </header>

            <div class="nexus-workspace">
                <aside id="nexus-navigation" class="nexus-rail" data-open=move || rail_open.get().to_string()>
                    <nav class="ds-topnav" aria-label=i18n::t("layout.main_nav")>
                        {NAV.iter().map(|entry| match entry {
                            NavEntry::Section(label) => view! {
                                <span class="nexus-nav-label">{i18n::tk(*label)}</span>
                            }.into_any(),
                            NavEntry::Top(to, label) => view! {
                                <RailLink to=*to label=i18n::tk(*label) />
                            }.into_any(),
                            NavEntry::Group(label, items) => view! {
                                <NavGroup label=*label items=*items open=nav_open new_patch=new_patch />
                            }.into_any(),
                        }).collect_view()}
                        <Show when=move || setup_done.get()
                            fallback=|| view! { <RailLink to="/setup" label=i18n::t("nexus.first_run") /> }>
                            <RailLink to="/setup" label=i18n::t("nav.setup") />
                        </Show>
                        <Show when=importing>
                            <RailLink to="/welcome" label=i18n::t("nexus.replay_import") />
                        </Show>
                        <a href="https://matella.github.io/storm-codex/" target="_blank" rel="noreferrer">{i18n::t("nexus.download")}</a>
                        <a href="https://buymeacoffee.com/matella" target="_blank" rel="noreferrer">{i18n::t("nexus.support")}</a>
                    </nav>
                </aside>
                <div class="nexus-content">
                    <UpdateBanner />
                    <main class="ds-shell" id="main" tabindex="-1"
                        data-nexus-view=move || nexus_view(app_path(&loc.pathname.get()))>
                        {move || flash.get().map(|(t, to)| match to {
                            Some(path) => view! {
                                <Link to=path class="ds-flash" on:click=move |_| flash.set(None)>{t}</Link>
                            }.into_any(),
                            None => view! { <div class="ds-flash">{t}</div> }.into_any(),
                        })}
                        <Outlet />
                    </main>
                </div>
            </div>
            <Onboarding force=tour />
            <WhatsNew />
        </div>
    }
}

/// The picker label: the endonym from the catalog key `lang.<code>`. `Qps` (debug builds only) has no catalog
/// key, so it shows its own code.
fn option_label(l: Locale) -> String {
    #[cfg(debug_assertions)]
    if l == Locale::Qps {
        return l.code().to_string();
    }
    // i18n-ignore
    i18n::t(&format!("lang.{}", l.code()))
}

/// Language chip: a `<select>` of the shipped locales by endonym. Switching persists the choice and reloads once (the catalog
/// is resolved at startup); when storage is blocked it stays put and explains why instead of looping.
/// A `?lang=` override would win again after a plain reload, so picking a language navigates to the URL without it.
#[component]
fn LangChip() -> impl IntoView {
    let blocked = RwSignal::new(false);
    let switching = RwSignal::new(false);
    // What the user asked for, read once at startup: the stored choice and the `?lang=` override.
    let search = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default();
    let stored = net::storage_get(i18n::LANG_KEY);
    let requested = i18n::resolve_locale(&search, stored.as_deref(), i18n::shipped());
    let pick = move |target: Locale| {
        // Not `target == active()`: after a failed catalog English is in force without being asked for,
        // and picking English from the select must persist it, or the fallback returns on every load.
        if i18n::switch_is_noop(target, requested) {
            return;
        }
        match i18n::switch_outcome(target, requested, i18n::store_locale(target)) {
            SwitchOutcome::Reload => {
                blocked.set(false);
                if let Some(w) = web_sys::window() {
                    let loc = w.location();
                    let cleaned = loc.href().ok().and_then(|h| i18n::href_without_lang(&h));
                    // `replace`, not `assign`: the overridden URL must not linger in history.
                    switching.set(true);
                    let result = match cleaned {
                        Some(url) => loc.replace(&url),
                        None => loc.reload(),
                    };
                    if result.is_err() {
                        switching.set(false);
                    }
                }
            }
            SwitchOutcome::Blocked => blocked.set(true),
            // Unreachable today: `pick` returns early on `switch_is_noop`, which is exactly the case
            // `switch_outcome` maps to `NoChange`. The arm stays so the match is exhaustive and stays
            // correct if that early return is ever removed; do not delete it as dead code.
            SwitchOutcome::NoChange => {}
        }
    };
    // Ruling R33: a silent fallback must tell the user it happened. The decision is
    // `i18n::chip_notice`; this only renders it.
    let notice = move || match i18n::chip_notice(
        &search,
        stored.as_deref(),
        i18n::shipped(),
        i18n::active(),
        blocked.get(),
    ) {
        ChipNotice::None => String::new(),
        ChipNotice::StorageBlocked => i18n::t("lang.blocked"),
        ChipNotice::CatalogUnavailable => i18n::t("lang.unavailable"),
    };
    // The DOM value is mapped back by exact match against the shipped codes and trusted no further.
    let on_change = move |e: web_sys::Event| {
        let v = event_target_value(&e);
        if let Some(&l) = i18n::shipped().iter().find(|l| l.code() == v) {
            pick(l);
            // A native select keeps what the user picked. When the choice could not be saved the page does not
            // reload, so the control goes back to `requested` (the language the user had chosen, the select's initial
            // state) beside the note instead of showing an unsaved one.
            if blocked.get_untracked() {
                event_target::<web_sys::HtmlSelectElement>(&e).set_value(requested.code());
            }
        }
    };
    view! {
        <span class="ds-lang">
            <select class="ds-lang-select" aria-label=i18n::t("lang.switch") on:change=on_change>
                {i18n::shipped()
                    .iter()
                    .map(|&l| {
                        view! {
                            <option value=l.code() selected=l == requested>{option_label(l)}</option>
                        }
                    })
                    .collect_view()}
            </select>
            // Always in the DOM so a screen reader registers the live region before its text changes.
            // Visible text (not `title`), so touch and keyboard users see it too; styled only when non-empty.
            <span class="ds-lang-note" role="status" aria-live="polite">{notice}</span>
        </span>
        {move || switching.get().then(|| view! { <crate::loading::ActivityMark /> })}
    }
}

/// One category of the navigation rail (for example, "Stats"): a disclosure button (ARIA
/// Authoring Practices "Disclosure" pattern -- a plain toggle button plus a normal list of links,
/// not a full `menu`/`menuitem` role that would need its own arrow-key model) that shows/hides a
/// list of tabs. The trigger highlights when the current route is one of its items, so users still
/// know where they are with the group collapsed. Closing on outside click/Escape and on picking an
/// item is handled by the caller (`Layout`) via the shared `open` signal.
#[component]
fn NavGroup(
    label: i18n::Key,
    items: &'static [(&'static str, i18n::Key)],
    open: RwSignal<Option<i18n::Key>>,
    new_patch: RwSignal<bool>,
) -> impl IntoView {
    let loc = use_location();
    let is_open = move || open.get() == Some(label);
    let active = move || {
        let pathname = loc.pathname.get();
        let p = app_path(&pathname);
        items.iter().any(|&(to, _)| rail_active(p, to))
    };
    // The id comes from the key's stable slug (`ds-navgroup-stats` in every language), never from the
    // translated label: that changes with the language and may contain spaces, which break `aria-controls`.
    // i18n-ignore
    let menu_id = format!("ds-navgroup-{}", label.dom_slug());
    let group = NodeRef::<leptos::html::Div>::new();
    view! {
        <div class="ds-navgroup" node_ref=group on:focusout=move |ev: web_sys::FocusEvent| {
            if open.get_untracked() != Some(label) {
                return;
            }
            let next = ev.related_target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
            if !group.get_untracked().is_some_and(|g| g.contains(next.as_ref())) {
                open.set(None);
            }
        }>
            <button
                type="button"
                class=move || if active() { "on" } else { "" }
                aria-expanded=move || is_open().to_string()
                aria-controls=menu_id.clone()
                on:click=move |_| open.update(|o| *o = if *o == Some(label) { None } else { Some(label) })
            >
                {i18n::tk(label)}
                <i class="ds-navgroup-caret" aria-hidden="true">"▾"</i>
            </button>
            <ul class="ds-navmenu" id=menu_id hidden=move || !is_open()>
                {items
                    .iter()
                    .map(|&(to, item_label)| {
                        let on = move || rail_active(app_path(&loc.pathname.get()), to);
                        view! {
                            <li>
                                <a href=app_href(to) class=move || if on() { "on".to_string() } else { String::new() }
                                    aria-current=move || on().then_some("page")
                                    on:click=move |_| open.set(None)>
                                    {i18n::tk(item_label)}
                                    {(to == "/patches").then(|| view! {
                                        <Show when=move || new_patch.get()>
                                            <i class="dot" title=i18n::t("layout.new_patch")></i>
                                        </Show>
                                    })}
                                </a>
                            </li>
                        }
                    })
                    .collect_view()}
            </ul>
        </div>
    }
}

#[component]
fn Step(n: u32, #[prop(into)] title: String, children: Children) -> impl IntoView {
    view! {
        <div style="display: flex; gap: 12px; margin-bottom: 14px">
            <span class="mono" style="flex-shrink: 0; width: 24px; height: 24px; border-radius: 999px; background: var(--accent); color: #0b0d12; display: flex; align-items: center; justify-content: center; font-weight: 700; font-size: 12px">{n}</span>
            <div>
                <div style="font-weight: 600; margin-bottom: 2px">{title}</div>
                <div style="font-size: 13px; color: var(--text-2); line-height: 1.5">{children()}</div>
            </div>
        </div>
    }
}

/// Optional help with the box's uploader and broadcast sources.
#[component]
fn Onboarding(force: RwSignal<bool>) -> impl IntoView {
    let standalone = crate::standalone::use_standalone();
    let desktop = Memo::new(move |_| standalone.status.with(Option::is_some));
    let close = move || force.set(false);
    let dialog_ref = NodeRef::<leptos::html::Dialog>::new();
    Effect::new(move |_| {
        let Some(d) = dialog_ref.get() else { return };
        if force.get() {
            if !d.open() {
                let _ = d.show_modal();
            }
        } else if d.open() {
            d.close();
        }
    });
    view! {
        // not opened automatically on desktop standalone; steps 1-2 adapt when opened manually or from /setup
        <dialog node_ref=dialog_ref class="sa-dialog" on:close=move |_| close() on:click=move |e| {
            let t: web_sys::Element = event_target(&e);
            if dialog_ref.get().is_some_and(|d| t == **d) { close(); }
        } style="background: var(--surface); border: 1px solid var(--hairline-strong); border-radius: 14px; padding: 0; max-width: 560px; max-height: 82vh; overflow-y: auto; color: inherit; margin: auto; box-shadow: 0 20px 60px rgba(0,0,0,.6)">
            <div style="padding: 22px 26px">
                    <div style="display: flex; align-items: baseline; gap: 10px; margin-bottom: 16px">
                        <h2 style="margin: 0">{i18n::t("onboarding.title")}</h2>
                        <button type="button" class="pill" style="margin-left: auto" on:click=move |_| close()>{i18n::t("onboarding.skip")}</button>
                    </div>
                    {move || if desktop.get() {
                        view! {
                            <Step n=1 title=i18n::t("onboarding.desktop_step1_title")>
                                {i18n::t("onboarding.desktop_step1_prefix")}<Link to="/admin" on:click=move |_| close() style="color: var(--accent); text-decoration: underline">{i18n::t("onboarding.desktop_step1_link")}</Link>
                                {i18n::t("onboarding.desktop_step1_suffix")}
                            </Step>
                            <Step n=2 title=i18n::t("onboarding.desktop_step2_title")>
                                {i18n::t("onboarding.desktop_step2_prefix")}<Link to="/admin" on:click=move |_| close() style="color: var(--accent); text-decoration: underline">{i18n::t("onboarding.desktop_step2_link")}</Link>
                                {i18n::t("onboarding.desktop_step2_suffix")}
                            </Step>
                        }.into_any()
                    } else {
                        view! {
                            <Step n=1 title=i18n::t("onboarding.step1_title")>
                                {i18n::t("onboarding.step1_prefix")}<Link to="/admin" on:click=move |_| close() style="color: var(--accent); text-decoration: underline">{i18n::t("onboarding.step1_link")}</Link>
                                {i18n::t("onboarding.step1_suffix")}
                            </Step>
                            <Step n=2 title=i18n::t("onboarding.step2_title")>
                                {i18n::t("onboarding.step2_prefix")}<Link to="/admin" on:click=move |_| close() style="color: var(--accent); text-decoration: underline">{i18n::t("onboarding.step2_link")}</Link>
                                {i18n::t("onboarding.step2_suffix")}
                            </Step>
                        }.into_any()
                    }}
                    <Step n=3 title=i18n::t("onboarding.step3_title")>
                        {i18n::t("onboarding.step3_prefix")}<span class="mono">{move || format!("{}{}", net::origin(), app_href("/cast/overlay"))}</span>
                        {i18n::t("onboarding.step3_mid")}<span class="mono">"/cast"</span>
                        {i18n::t("onboarding.step3_suffix")}
                        <div class="mono" style="font-size: 11px; margin-top: 6px; line-height: 1.8">
                            // i18n-ignore
                            {move || { let o = net::origin(); format!("{o}{} · {o}{} · {o}{}?me=<name>", app_href("/queue"), app_href("/ticker"), app_href("/widget")) }}
                        </div>
                    </Step>
                    <div style="display: flex; justify-content: flex-end; margin-top: 8px">
                        <Link to="/admin" on:click=move |_| close() class="pill on">{i18n::t("onboarding.get_started")}</Link>
                    </div>
            </div>
        </dialog>
    }
}

/// "What's new": on opening, when the current version is newer than the last seen one, shows what changed. Only for
/// an existing user (onboarding done), so there is no double modal on the first run. A4: real `<dialog>`.
#[component]
fn WhatsNew() -> impl IntoView {
    let seen = net::storage_get(WHATSNEW_KEY).unwrap_or_default();
    let entries = entries_since(&seen, false);
    let open = RwSignal::new(
        (net::storage_get(SETUP_DONE_KEY).is_some() || net::storage_get(ONBOARDING_KEY).is_some())
            && seen.as_str() < APP_VERSION
            && !entries.is_empty(),
    );
    let close = move || {
        net::storage_set(WHATSNEW_KEY, APP_VERSION);
        open.set(false);
    };
    let dialog_ref = NodeRef::<leptos::html::Dialog>::new();
    Effect::new(move |_| {
        let Some(d) = dialog_ref.get() else { return };
        if open.get() {
            if !d.open() {
                let _ = d.show_modal();
            }
        } else if d.open() {
            d.close();
        }
    });
    view! {
        <dialog node_ref=dialog_ref class="sa-dialog" on:close=move |_| close() on:click=move |e| {
            let t: web_sys::Element = event_target(&e);
            if dialog_ref.get().is_some_and(|d| t == **d) { close(); }
        } style="background: var(--surface); border: 1px solid var(--hairline-strong); border-radius: 14px; padding: 0; max-width: 520px; max-height: 80vh; overflow-y: auto; color: inherit; margin: auto; box-shadow: 0 20px 60px rgba(0,0,0,.6)">
            <div style="padding: 20px 24px">
                    <div style="display: flex; align-items: baseline; gap: 10px; margin-bottom: 12px">
                        <h2 style="margin: 0">{i18n::t("whatsnew.title")}</h2>
                        <span class="mono muted" style="font-size: 11px">{APP_VERSION}</span>
                        <button type="button" class="pill" style="margin-left: auto" on:click=move |_| close()>{i18n::t("whatsnew.got_it")}</button>
                    </div>
                    {entries
                        .iter()
                        .map(|c| view! {
                            <div style="margin-bottom: 14px">
                                <div class="kick" style="font-size: 12px; margin-bottom: 6px">{i18n::tk(c.title)}</div>
                                <ul style="margin: 0; padding-left: 18px; line-height: 1.6; font-size: 13.5px">
                                    {c.items.iter().map(|it| view! { <li>{i18n::tk(*it)}</li> }).collect_view()}
                                </ul>
                            </div>
                        })
                        .collect_view()}
            </div>
        </dialog>
    }
}
