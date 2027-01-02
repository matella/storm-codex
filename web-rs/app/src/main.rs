//! The Storm Codex app of the Rust front-end (Leptos 0.8 CSR), served under `/v2/`. Port of `web/src/App.tsx`: one
//! router, the top-bar layout, and the pages (ported in the order of docs/specs/2026-11-09-rust-frontend-migration-design.md §8).

mod card;
mod clip;
mod export;
mod layout;
mod loading;
mod matchui;
mod overlay_builder;
mod pages;
mod patchui;
mod reference;
mod replay;
mod replay_draw;
mod safehtml;
mod standalone;
mod talents_ui;
mod ui;

use leptos::{mount::mount_to, prelude::*, wasm_bindgen::JsCast, web_sys};
use leptos_router::{
    components::{ParentRoute, Redirect, Route, Router, Routes},
    path,
};
use storm_web_core::route::LEGACY_REDIRECTS;

use layout::Layout;
use pages::{
    admin::Admin, cast::Cast, chat::Chat, companion::Companion, compare::ComparePage, hero::Hero,
    hero_changes::HeroChanges, heroes::Heroes, leagues::Leagues, live::Live, maps::Maps,
    match_detail::MatchDetail, matches::Matches, patch::Patch, patches::Patches, player::Player,
    players::Players, records::RecordsPage, scouting::Scouting, scouting_report::ScoutingReport,
    session::Session, setup::Setup, synergies::Synergies, talents::Talents, trends::Trends,
    welcome::Welcome,
};

/// Redirect of an old page (`legacyRoutes.ts`), kept for bookmarks.
#[component]
fn Legacy(to: &'static str) -> impl IntoView {
    view! { <Redirect path=to /> }
}

#[component]
fn App() -> impl IntoView {
    view! {
        <Router base=storm_web_core::route::app_base()>
            <Routes fallback=|| view! { <div class="empty">{storm_web_core::i18n::t("app.not_found")}</div> }>
                <ParentRoute path=path!("") view=Layout>
                    <Route path=path!("") view=Session />
                    // i18n-ignore
                    <Route path=path!("companion") view=Companion />
                    // i18n-ignore
                    <Route path=path!("live") view=Live />
                    // i18n-ignore
                    <Route path=path!("matches") view=Matches />
                    // i18n-ignore
                    <Route path=path!("chat") view=Chat />
                    // i18n-ignore
                    <Route path=path!("match/:id") view=MatchDetail />
                    // i18n-ignore
                    <Route path=path!("players") view=Players />
                    // i18n-ignore
                    <Route path=path!("player/:toon") view=Player />
                    // i18n-ignore
                    <Route path=path!("heroes") view=Heroes />
                    // i18n-ignore
                    <Route path=path!("talents") view=Talents />
                    // i18n-ignore
                    <Route path=path!("hero/:name") view=Hero />
                    // i18n-ignore
                    <Route path=path!("synergies") view=Synergies />
                    // i18n-ignore
                    <Route path=path!("patches") view=Patches />
                    // i18n-ignore
                    <Route path=path!("hero-changes") view=HeroChanges />
                    // i18n-ignore
                    <Route path=path!("patch/:id") view=Patch />
                    // i18n-ignore
                    <Route path=path!("maps") view=Maps />
                    // i18n-ignore
                    <Route path=path!("records") view=RecordsPage />
                    // i18n-ignore
                    <Route path=path!("compare") view=ComparePage />
                    // i18n-ignore
                    <Route path=path!("trends") view=Trends />
                    // i18n-ignore
                    <Route path=path!("leagues") view=Leagues />
                    // i18n-ignore
                    <Route path=path!("cast") view=Cast />
                    // i18n-ignore
                    <Route path=path!("scouting") view=Scouting />
                    // i18n-ignore
                    <Route path=path!("scouting/:id") view=ScoutingReport />
                    // i18n-ignore
                    <Route path=path!("overlay-builder") view=overlay_builder::OverlayBuilder />
                    // i18n-ignore
                    <Route path=path!("admin") view=Admin />
                    // i18n-ignore
                    <Route path=path!("welcome") view=Welcome />
                    // i18n-ignore
                    <Route path=path!("setup") view=Setup />
                    // i18n-ignore
                    <Route path=path!("draft") view=|| view! { <Legacy to=LEGACY_REDIRECTS[0].1 /> } />
                    // i18n-ignore
                    <Route path=path!("draft/replay") view=|| view! { <Legacy to=LEGACY_REDIRECTS[1].1 /> } />
                </ParentRoute>
            </Routes>
        </Router>
    }
}

fn main() {
    #[cfg(target_arch = "wasm32")]
    std::panic::set_hook(Box::new(|info| {
        // A panic payload can contain user data. Report only the source location, locally.
        let message = match info.location() {
            Some(location) => {
                let file = location.file().rsplit(['/', '\\']).next().unwrap_or("");
                format!(
                    // i18n-ignore
                    "Storm Codex WASM panic at {file}:{}:{}",
                    location.line(),
                    location.column()
                )
            }
            // i18n-ignore
            None => "Storm Codex WASM panic (location unavailable)".to_string(),
        };
        web_sys::console::error_1(&message.into());
    }));

    // served at `/v2/...` (next to React) or at the root (after the switch): decided by the page that was loaded
    storm_web_core::route::init_base(&storm_web_core::net::pathname());
    let root = leptos::prelude::document()
        .get_element_by_id("root")
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok());
    if let Some(root) = root {
        // Load the chosen catalog before mounting so the page never flashes English; any failure keeps English.
        // Not `leptos::task::spawn_local`: `mount_to` is what installs Leptos's executor, so that spawner
        // would panic here before anything is mounted.
        wasm_bindgen_futures::spawn_local(async move {
            let locale = storm_web_core::i18n::resolve_locale(
                &storm_web_core::net::search(),
                storm_web_core::net::storage_get(storm_web_core::i18n::LANG_KEY).as_deref(),
                storm_web_core::i18n::shipped(),
            );
            // The locale actually in force: English when the catalog failed to load.
            let in_force = storm_web_core::i18n::load_active_catalog(locale).await;
            // Screen readers, translation offers and spellcheck read `<html lang>`. Set once: a language change reloads.
            if let Some(el) = leptos::prelude::document().document_element() {
                let _ = el.set_attribute("lang", in_force.bcp47());
            }
            if let Some(startup) = leptos::prelude::document().get_element_by_id("nc-startup") {
                startup.remove();
            }
            mount_to(root, App).forget();
        });
    }
}
