//! Session and music OBS sources of the Rust front-end, one small bundle (Leptos 0.8 CSR): `/v2/ticker`,
//! `/v2/widget`, `/v2/queue`, `/v2/recap`, `/v2/stream-pool`, `/v2/patch-banner`,
//! `/v2/record-flash`, `/v2/nemesis` and `/v2/goal`. The page is picked from the URL path; the server
//! answers each of those paths with this bundle's `index.html`. Port of the React sources under
//! `web/src/pages` (the last six are new, spec `docs/specs/2026-11-20-streamer-widgets.md`).

mod composition;
mod feeds;
mod frame;
mod goal;
mod nemesis;
mod patch_banner;
mod recap;
mod recordflash;
mod sessions;
mod stream_pool;

use storm_web_core::{
    i18n, net,
    route::{page_of, Page},
};

fn main() {
    // every source is transparent so OBS shows what is under it
    net::set_body_transparent();
    i18n::install_english(include_str!("../../i18n-obs/sources/en.json"));
    wasm_bindgen_futures::spawn_local(async move {
        let locale = i18n::resolve_locale(
            &net::search(),
            net::storage_get(i18n::LANG_KEY).as_deref(),
            i18n::shipped(),
        );
        let in_force = i18n::load_bundle_catalog(locale, "/v2/sources/i18n").await;
        net::set_document_lang(in_force.bcp47());
        match page_of(&net::pathname()) {
            Some(Page::Ticker) => sessions::mount_ticker(),
            Some(Page::Widget) => sessions::mount_widget(),
            Some(Page::Queue) => sessions::mount_queue(),
            Some(Page::Recap) => recap::mount_recap(),
            Some(Page::StreamPool) => stream_pool::mount_stream_pool(),
            Some(Page::PatchBanner) => patch_banner::mount_patch_banner(),
            Some(Page::RecordFlash) => recordflash::mount(),
            Some(Page::Nemesis) => nemesis::mount(),
            Some(Page::Goal) => goal::mount(),
            Some(Page::CustomOverlay) => leptos::mount::mount_to_body(composition::render),
            // not one of this bundle's sources (the cast and draft overlays are in the overlay bundle)
            _ => {}
        }
    });
}
