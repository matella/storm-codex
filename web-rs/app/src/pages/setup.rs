//! First-run choices backed by the same controls as desktop Settings.

use leptos::{prelude::*, web_sys};
use leptos_router::hooks::{use_location, use_navigate};
use storm_web_core::{
    i18n, net,
    route::app_href,
    standalone::{redirects_to_welcome, Phase},
    whatsnew::APP_VERSION,
};

use super::welcome::{use_first_replay, FirstReplay, ReplayLookup};
use crate::{
    layout::{first_run_pending, TourTrigger, SETUP_DONE_KEY, WHATSNEW_KEY},
    loading::ActivityMark,
    reference::ReferenceControls,
    standalone::{use_standalone, use_status_poll, FolderEditor, CSS},
    ui::{map_art, Link},
};

#[derive(Clone, Copy)]
pub(crate) struct SetupDone(pub RwSignal<bool>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Language,
    Accounts,
    Folders,
    Reference,
    Ready,
}

const ALL_STEPS: [Step; 5] = [
    Step::Language,
    Step::Accounts,
    Step::Folders,
    Step::Reference,
    Step::Ready,
];

impl Step {
    fn href(self) -> &'static str {
        match self {
            Self::Language => "/setup?step=language",
            Self::Accounts => "/setup?step=accounts",
            Self::Folders => "/setup?step=folders",
            Self::Reference => "/setup?step=reference",
            Self::Ready => "/setup?step=ready",
        }
    }

    fn label(self) -> String {
        match self {
            Self::Language => i18n::t("setup.language"),
            Self::Accounts => i18n::t("setup.accounts"),
            Self::Folders => i18n::t("setup.folders"),
            Self::Reference => i18n::t("setup.reference"),
            Self::Ready => i18n::t("setup.ready"),
        }
    }
}

#[component]
pub fn Setup() -> impl IntoView {
    let standalone = use_standalone();
    use_status_poll(standalone);
    let lookup = use_first_replay();
    let first_match = lookup.value();
    let desktop = Memo::new(move |_| standalone.status.with(Option::is_some));
    let steps = move || {
        if desktop.get() {
            &ALL_STEPS[..]
        } else {
            &[Step::Language, Step::Ready][..]
        }
    };
    let location = use_location();
    let requested_non_language = Memo::new(move |_| {
        let query = location.search.get();
        let pairs = query.trim_start_matches('?').split('&');
        ALL_STEPS.iter().copied().skip(1).any(|item| {
            let (_, target) = item.href().split_once('?').unwrap_or_default();
            pairs.clone().any(|pair| pair == target)
        })
    });
    let step = Memo::new(move |_| {
        let query = location.search.get();
        let pairs = query.trim_start_matches('?').split('&');
        steps()
            .iter()
            .copied()
            .find(|step| {
                let (_, target) = step.href().split_once('?').unwrap_or_default();
                pairs.clone().any(|pair| pair == target)
            })
            .unwrap_or(Step::Language)
    });
    let position = move || {
        steps()
            .iter()
            .position(|item| *item == step.get())
            .unwrap_or(0)
    };
    let go = use_navigate();
    let SetupDone(done) = expect_context::<SetupDone>();
    let TourTrigger(tour) = expect_context::<TourTrigger>();
    let complete = move || {
        if first_run_pending() {
            net::storage_set(WHATSNEW_KEY, APP_VERSION);
        }
        done.set(true);
        net::storage_set(SETUP_DONE_KEY, "1");
        net::session_set(SETUP_DONE_KEY, "1");
    };
    let go_tour = go.clone();
    let show_tour = Callback::new(move |_| {
        complete();
        tour.set(true);
        go_tour("/", Default::default());
    });
    let finish = move |_| {
        complete();
        let destination = if standalone.status.with(|status| {
            status.as_ref().is_some_and(|s| {
                redirects_to_welcome(s.phase)
                    || (s.phase == Phase::Ready
                        && !first_match
                            .with_untracked(|r| matches!(r, Some(ReplayLookup::Found(..)))))
            })
        }) {
            "/welcome"
        } else {
            "/"
        };
        go(destination, Default::default());
    };

    view! {
        <style>{CSS}</style>
        <section class="nexus-setup">
            <div class="nexus-setup-art" style=map_art("Dragon Shire")>
                <span class="nexus-setup-mark"><ActivityMark working=false /></span>
                <span class="nexus-setup-brand">{i18n::t("setup.brand")}</span>
            </div>
            <div class="nexus-setup-body">
                <h1 class="ds-title">{i18n::t("nexus.first_run")}</h1>
                <Show when=move || standalone.known.get() || !requested_non_language.get() fallback=|| view! {
                    <div class="ds-activity" role="status"><ActivityMark />{i18n::t("setup.detecting")}</div>
                }>
                    <ol class="nexus-setup-steps" aria-label=i18n::t("setup.progress")>
                        {move || {
                            let visible_steps = if standalone.known.get() {
                                steps()
                            } else {
                                &[Step::Language][..]
                            };
                            let current_pos = if standalone.known.get() { position() } else { 0 };
                            visible_steps.iter().enumerate().map(|(index, item)| view! {
                                <li aria-current=(index == current_pos).to_string()
                                    class:done=index < current_pos>{item.label()}</li>
                            }).collect_view()
                        }}
                    </ol>
                    {move || match if standalone.known.get() { step.get() } else { Step::Language } {
                        Step::Accounts => view! { <section class="nexus-setup-panel">
                            <h2>{i18n::t("setup.accounts")}</h2>
                            <crate::pages::welcome::Identity />
                        </section> }.into_any(),
                        Step::Folders => view! { <section class="nexus-setup-panel">
                            <h2>{i18n::t("setup.folders")}</h2>
                            <FolderEditor />
                        </section> }.into_any(),
                        Step::Reference => view! { <section class="nexus-setup-panel">
                            <h2>{i18n::t("setup.reference")}</h2>
                            <p>{i18n::t("setup.reference_hint")}</p>
                            <ReferenceControls />
                        </section> }.into_any(),
                        Step::Ready => view! { <section class="nexus-setup-panel">
                            <h2>{i18n::t("setup.ready")}</h2>
                            <p>{if desktop.get() { i18n::t("setup.ready_desktop") } else { i18n::t("setup.ready_web") }}</p>
                            <p class="muted">{if desktop.get() { i18n::t("setup.change_later_desktop") } else { i18n::t("setup.change_later_web") }}</p>
                            {desktop.get().then(|| view! { <FirstReplay lookup=lookup on_review=Callback::new(move |_| complete()) /> })}
                            <div style="display:flex;flex-wrap:wrap;gap:8px;margin-top:12px">
                                <button type="button" class="ds-btn" on:click=move |_| show_tour.run(())>{i18n::t("setup.show_me_around")}</button>
                                {(!desktop.get()).then(|| view! {
                                    <Link to="/admin" class="ds-btn" on:click=move |_| complete()>{i18n::t("setup.open_settings")}</Link>
                                })}
                            </div>
                        </section> }.into_any(),
                        Step::Language => view! { <section class="nexus-setup-panel">
                            <h2>{i18n::t("setup.language")}</h2>
                            <Languages />
                        </section> }.into_any(),
                    }}
                </Show>
                <footer class="nexus-setup-actions">
                    <button type="button" class="ds-btn" on:click=finish.clone()>{i18n::t("setup.skip")}</button>
                    <Show when=move || !standalone.known.get() && !requested_non_language.get()>
                        <span class="ds-activity" role="status"><ActivityMark />{i18n::t("setup.detecting")}</span>
                    </Show>
                    <Show when=move || standalone.known.get()>
                        {move || position().checked_sub(1).map(|previous| view! {
                            <Link to=steps()[previous].href() class="ds-btn">
                                {i18n::t("setup.back")}
                            </Link>
                        })}
                        {move || steps().get(position() + 1).map(|next| view! {
                            <Link to=next.href() class="ds-btn primary">{i18n::t("setup.continue")}</Link>
                        })}
                    </Show>
                    <Show when=move || standalone.known.get() && step.get() == Step::Ready>
                        <button type="button" class="ds-btn primary" on:click=finish.clone()>{i18n::t("setup.finish")}</button>
                    </Show>
                </footer>
            </div>
        </section>
    }
}

#[component]
fn Languages() -> impl IntoView {
    let blocked = RwSignal::new(false);
    let switch = move |locale| {
        if !i18n::store_locale(locale) {
            blocked.set(true);
            return;
        }
        if let Some(window) = web_sys::window() {
            let _ = window.location().replace(&app_href(Step::Language.href()));
        }
    };
    view! {
        <div class="nexus-setup-languages" role="group" aria-label=i18n::t("setup.language")>
            {i18n::shipped().iter().copied().map(|locale| {
                let label = i18n::locale_name(locale);
                view! {
                    <button type="button" class="ds-btn" lang=locale.bcp47()
                        aria-pressed=(i18n::active() == locale).to_string()
                        on:click=move |_| switch(locale)>{label}</button>
                }
            }).collect_view()}
        </div>
        <Show when=move || blocked.get()>
            <p role="status">{i18n::t("lang.blocked")}</p>
        </Show>
    }
}
