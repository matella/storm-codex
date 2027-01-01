//! Pieces shared by the OBS sources: the 1920x1080 frame, the hero avatar, the reference data and the
//! match-list hooks. Port of `OverlayFrame.tsx`, `Avatar.tsx` and the `useDimHeroes` / `useSettings` /
//! `useLiveUpdates` plumbing of the session sources.

use std::{cell::Cell, rc::Rc};

use leptos::{prelude::*, task::spawn_local};
use storm_web_core::{
    heroes::{Dim, DimHero},
    i18n::dim_url,
    maps::{DimMap, MapLabels},
    net,
    route::{frame_position, Anchor, Offsets},
    session::MatchSummary,
};

/// Loads the hero reference data once and shares it (`useDimHeroes`); the overlay is outside the app layout
/// that normally does it.
pub fn provide_dim() {
    let dim = RwSignal::new(Dim::default());
    provide_context(dim);
    spawn_local(async move {
        if let Ok(v) = net::get_value(&dim_url("/api/dim/heroes")).await {
            dim.set(Dim::new(DimHero::map_from_json(&v)));
        }
    });
}

/// Loads battleground display names once and shares them as `RwSignal<MapLabels>`.
pub fn provide_maps() {
    let maps = RwSignal::new(MapLabels::default());
    provide_context(maps);
    spawn_local(async move {
        if let Ok(v) = net::get_value(&dim_url("/api/dim/maps")).await {
            maps.set(MapLabels::new(DimMap::map_from_json(&v)));
        }
    });
}

/// Operator names (`app_settings.operator_names`, read once), empty until loaded.
pub fn operator_names() -> RwSignal<Vec<String>> {
    let names = RwSignal::new(Vec::<String>::new());
    spawn_local(async move {
        if let Ok(s) = net::fetch_settings().await {
            names.set(s.operator_names);
        }
    });
    names
}

/// Subscribe to live events while skipping the initial connection's `"open"` event so callers
/// that perform an initial fetch on mount do not immediately refetch a second time. Reconnects
/// still emit `"open"` and trigger recovery.
fn on_reconnect_or_event(on: impl Fn(&str) + Clone + 'static) {
    let saw_open = Rc::new(Cell::new(false));
    net::start_live_events(move |ev| {
        // i18n-ignore
        if ev == "open" && !saw_open.replace(true) {
            return;
        }
        on(ev);
    });
}

/// Operator names and Jarvis brief toggle loaded from a single `GET /api/settings` request.
pub fn operator_settings() -> (
    RwSignal<Vec<String>>,
    RwSignal<storm_web_core::session::BriefVoice>,
) {
    let names = RwSignal::new(Vec::<String>::new());
    let voice = RwSignal::new(storm_web_core::session::BriefVoice::default());
    spawn_local(async move {
        if let Ok(s) = net::fetch_settings().await {
            names.set(s.operator_names);
            voice.set(s.brief_voice);
        }
    });
    (names, voice)
}

/// The `limit` most recent matches, re-read after every `match.parsed` event. A failed read keeps the last list.
pub fn recent_matches(limit: u32) -> RwSignal<Vec<MatchSummary>> {
    let list = RwSignal::new(Vec::<MatchSummary>::new());
    let fetch = move || {
        spawn_local(async move {
            if let Ok(m) = net::fetch_matches(limit).await {
                list.set(m);
            }
        })
    };
    fetch();
    on_reconnect_or_event(move |ev| {
        // i18n-ignore
        if matches!(ev, "match.parsed" | "open" | "poll") {
            fetch()
        }
    });
    list
}

/// The operator's latest session review (`GET /api/sessions?limit=1` then `GET /api/sessions/{id}`, same
/// endpoints as the app's Session page). Both sources refresh on `match.parsed`; the recap also refreshes
/// on connection and on the safety-net poll. Failed reads keep the last value.
pub fn latest_review(automatic: bool) -> RwSignal<Option<storm_web_core::review::Review>> {
    let review = RwSignal::new(None);
    let generation = RwSignal::new(0u64);
    let fetch = move || {
        let Some(current) = generation.try_update(|latest| {
            *latest += 1;
            *latest
        }) else {
            return;
        };
        spawn_local(async move {
            let result = fetch_review(automatic).await;
            if generation.try_get_untracked() != Some(current) {
                return;
            }
            if let Some(r) = result {
                review.set(r);
            }
        })
    };
    fetch();
    on_reconnect_or_event(move |ev| {
        // i18n-ignore
        if matches!(ev, "match.parsed" | "poll" | "open") {
            fetch()
        }
    });
    review
}

pub async fn fetch_review(automatic: bool) -> Option<Option<storm_web_core::review::Review>> {
    use storm_web_core::review::SessionList;
    let query = if automatic {
        "automatic_only=true" // i18n-ignore
    } else {
        "prefer_open=true" // i18n-ignore
    };
    let list = net::get_value(&format!("/api/sessions?limit=1&{query}"))
        .await
        .ok()
        .map(|v| SessionList::from_json(&v))?;
    match list.sessions.first() {
        Some(s) => net::get_value_or_not_found(&format!("/api/sessions/{}?{query}", s.id))
            .await
            .ok()
            .map(|opt| opt.map(|v| storm_web_core::review::Review::from_json(&v))),
        None => Some(None),
    }
}

/// OBS canvas 1920x1080, transparent: every source shares the same frame, so alignment and uniform scaling are
/// predictable. The content sits in a corner with a constant `pad`; explicit offsets win over the corner.
#[component]
pub fn OverlayFrame(
    anchor: Anchor,
    #[prop(default = 28.0)] pad: f64,
    #[prop(optional)] top: Option<f64>,
    children: Children,
) -> impl IntoView {
    let pos = frame_position(
        anchor,
        pad,
        Offsets {
            top,
            ..Offsets::default()
        },
    );
    let pos = match top {
        Some(t) => pos.replace(
            &format!("top:{t}px"),
            &format!("top:clamp(12px,calc(100vh - 72px),{t}px)"),
        ),
        None => pos,
    };
    view! {
        <div style="position:fixed;inset:0;overflow:hidden">
            <div style=format!("position:absolute;{pos}")>{children()}</div>
        </div>
    }
}

/// Hero portrait ringed in the universe colour; initials when the portrait is unknown or fails to load.
#[component]
pub fn Avatar(hero: Option<String>, #[prop(default = 24.0)] size: f64) -> impl IntoView {
    let dim = expect_context::<RwSignal<Dim>>();
    let broken = RwSignal::new(false);
    let h = hero.clone();
    move || {
        let ring = dim.with(|d| d.ring_var(h.as_deref()));
        let border = format!("{}px solid {ring}", (size / 16.0).max(1.5)); // i18n-ignore
        let icon = h
            .as_deref()
            .and_then(|h| dim.with(|d| d.icon(h).map(str::to_string)));
        let label = h.as_deref().map(|h| dim.with(|d| d.label(h)));
        match icon.filter(|_| !broken.get()) {
            Some(src) => view! {
                <img src=src alt=label.clone().unwrap_or_default() title=label loading="lazy"
                    on:error=move |_| broken.set(true)
                    style=format!("width:{size}px;height:{size}px;border-radius:50%;object-fit:cover;border:{border};background:#181a22;flex-shrink:0") />
            }
            .into_any(),
            None => view! {
                <span class="av" title=label.clone()
                    style=format!("width:{size}px;height:{size}px;border:{border};color:{ring};background:#181a22;font-size:{}px", size * 0.34)>
                    {initials(label.as_deref())}
                </span>
            }
            .into_any(),
        }
    }
}

/// `initials`: two upper-case letters of the name, `··` when unknown.
fn initials(name: Option<&str>) -> String {
    match name {
        Some(n) if !n.is_empty() => n.chars().take(2).collect::<String>().to_uppercase(),
        _ => "··".into(),
    }
}
