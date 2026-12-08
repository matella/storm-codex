//! Hero changes: the patch notes "by hero": one hero is one row, unfolding it lists their whole history; "Timeline"
//! is the chronological view (every hero mixed). Filters: hero, type, patch. Port of `web/src/pages/HeroChanges.tsx`.

use crate::loading::{LoadingBlock, Shape};
use std::collections::HashSet;

use leptos::{prelude::*, task::spawn_local, wasm_bindgen::JsCast, web_sys};
use storm_web_core::{
    aggregates::{form_encode, PatchList},
    i18n, net,
    patchnotes::{
        class_label, filter_heroes_labeled, ptag_class, HeroChangeSummary, HeroPatchSection,
        CLASSES, PAGE,
    },
    route::uri_component,
};

use crate::{
    matchui::SearchSelect,
    patchui::PatchEntries,
    ui::{fetch_reference, pill_class as pill, use_dim, Link, Portrait},
};

/// Whole history of a hero (mounted when the row is first opened).
#[component]
fn HeroHistory(hero: String) -> impl IntoView {
    let data = fetch_reference::<Vec<HeroPatchSection>>(move || {
        format!("/api/hero/{}/patches", uri_component(&hero))
    });
    move || match data.get() {
        None => {
            view! { <LoadingBlock label=i18n::t("loading.patches") shape=Shape::List /> }.into_any()
        }
        Some(Ok(l)) if !l.is_empty() => view! {
            <PatchEntries list=l />
        }
        .into_any(),
        Some(Err(_)) => view! { <div class="ds-empty-row">{i18n::t("error.db")}</div> }.into_any(),
        Some(_) => view! { <div class="ds-empty-row">{i18n::t("hero_changes.no_changes")}</div> }
            .into_any(),
    }
}

/// Query string the way `URLSearchParams` writes it: only the filters that are set.
fn query(pairs: &[(&str, String)]) -> String {
    pairs
        .iter()
        .filter(|(_, v)| !v.is_empty())
        // i18n-ignore
        .map(|(k, v)| format!("{k}={}", form_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

#[component]
pub fn HeroChanges() -> impl IntoView {
    let dim = use_dim();
    let timeline = RwSignal::new(false);
    let hero = RwSignal::new(String::new());
    let klass = RwSignal::new(String::new());
    let patch = RwSignal::new(String::new());
    let opened = RwSignal::new(HashSet::<String>::new());
    let patches = fetch_reference::<PatchList>(|| "/api/patches".to_string());
    let hero_options = Signal::derive(move || {
        dim.with(|d| {
            let mut v: Vec<(String, String)> = d
                .names()
                .into_iter()
                .map(|k| {
                    let l = d.label(&k);
                    (k, l)
                })
                .collect();
            v.sort_by_key(|(_, l)| l.to_lowercase());
            v
        })
    });

    let refresh = crate::reference::use_reference().refresh;
    // one request per view: the other one waits until it is shown
    let heroes = LocalResource::new(move || {
        let on = !timeline.get();
        if on {
            refresh.track();
        }
        let url = format!(
            "/api/hero-changes/heroes?{}",
            // i18n-ignore
            query(&[("class", klass.get()), ("patch", patch.get())])
        );
        async move {
            if on {
                Some(net::get_json::<Vec<HeroChangeSummary>>(&url).await)
            } else {
                None
            }
        }
    });

    // Offset-based timeline pagination so "Load more" keeps working past the server's 300-row cap.
    let feed_items = RwSignal::new(Vec::<HeroPatchSection>::new());
    let feed_loading = RwSignal::new(false);
    let feed_error = RwSignal::new(false);
    let feed_more = RwSignal::new(false);
    let feed_gen = RwSignal::new(0u64);
    let load_feed_page = move |offset: usize, replace: bool| {
        let gen = feed_gen.get_untracked().wrapping_add(1);
        feed_gen.set(gen);
        feed_loading.set(true);
        feed_error.set(false);
        let url = format!(
            "/api/hero-changes?{}",
            query(&[
                // i18n-ignore
                ("hero", hero.get_untracked()),
                // i18n-ignore
                ("class", klass.get_untracked()),
                // i18n-ignore
                ("patch", patch.get_untracked()),
                // i18n-ignore
                ("limit", PAGE.to_string()),
                // i18n-ignore
                ("offset", offset.to_string()),
            ])
        );
        spawn_local(async move {
            let res = net::get_json::<Vec<HeroPatchSection>>(&url).await;
            if feed_gen.try_get_untracked() != Some(gen) {
                return;
            }
            match res {
                Ok(page) => {
                    let has_more = page.len() >= PAGE;
                    let _ = feed_more.try_set(has_more);
                    if replace {
                        let _ = feed_items.try_set(page);
                    } else {
                        let _ = feed_items.try_update(|all| all.extend(page));
                    }
                }
                Err(_) => {
                    let _ = feed_error.try_set(true);
                }
            }
            let _ = feed_loading.try_set(false);
        });
    };
    Effect::new(move |_| {
        if !timeline.get() {
            return;
        }
        refresh.track();
        hero.track();
        klass.track();
        patch.track();
        feed_items.set(Vec::new());
        feed_more.set(false);
        load_feed_page(0, true);
    });

    // Memoized filtered hero list so typing in the search box updates `<For>` without unmounting open rows.
    let shown_heroes = Memo::new(move |_| {
        let h_query = hero.get();
        match heroes.get().flatten() {
            Some(Ok(rows)) => dim.with(|d| {
                filter_heroes_labeled(&rows, &h_query, |k| d.label(k))
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>()
            }),
            _ => Vec::new(),
        }
    });

    view! {
        <div class="ds-page">
            <crate::ui::AtlasNav />
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("hero_changes.kicker")}</div>
                <h1 class="ds-title" style="cursor: default">{i18n::t("hero_changes.title")}</h1>
                <div class="ds-subtitle" style="cursor: default">{i18n::t("hero_changes.subtitle")}</div>
                <div class="ds-filterbar">
                    <button type="button" class=move || pill(!timeline.get()) on:click=move |_| timeline.set(false)>{i18n::t("hero_changes.by_hero")}</button>
                    <button type="button" class=move || pill(timeline.get()) on:click=move |_| timeline.set(true)>{i18n::t("match.timeline_title")}</button>
                    <span class="ds-sep"></span>
                    <SearchSelect options=hero_options value=hero.into() on_change=move |v| { hero.set(v); } placeholder=i18n::t("hero_changes.hero_placeholder") style="width: 160px" id="hc-heroes" clear_label=i18n::t("hero_changes.clear_hero") />
                    <span class="ds-sep"></span>
                    <button type="button" class=move || pill(klass.with(String::is_empty)) on:click=move |_| { klass.set(String::new()); }>{i18n::t("mode.all")}</button>
                    {CLASSES.iter().map(|c| view! {
                        <button type="button" class=move || pill(klass.with(|k| k == c)) on:click=move |_| { klass.set(c.to_string()); }>{class_label(c)}</button>
                    }).collect_view()}
                    <select class="ds-input" aria-label=i18n::t("nav.patch")
                        prop:value=move || patch.get()
                        on:change=move |e| { patch.set(event_target_value(&e)); }>
                        <option value="" selected=move || patch.with(String::is_empty)>{i18n::t("patch.all_patches")}</option>
                        {move || patches.get().and_then(Result::ok).map(|l| l.items).unwrap_or_default().into_iter()
                            // i18n-ignore
                            .filter(|p| p.channel.as_deref() != Some("ptr"))
                            .map(|p| {
                                let id = p.internal_id.clone();
                                view! { <option value=p.internal_id.clone() selected=move || patch.with(|v| *v == id)>{p.patch_name}</option> }
                            }).collect_view()}
                    </select>
                    <Link to="/patches" class="ds-btn" style="margin-left: auto">{i18n::t("hero_changes.back_list")}</Link>
                </div>
            </header>

            <section class="ds-sec" style="margin-top: 26px">
                <Show when=move || !timeline.get() fallback=move || view! {
                    {move || (feed_loading.get() && feed_items.with(Vec::is_empty)).then(|| view! {
                        <LoadingBlock label=i18n::t("loading.patches") shape=Shape::List />
                    })}
                    {move || (feed_error.get() && feed_items.with(Vec::is_empty)).then(|| view! {
                        <div class="ds-empty">{i18n::t("error.db")}</div>
                    })}
                    {move || (!feed_loading.get() && !feed_error.get() && feed_items.with(Vec::is_empty)).then(|| view! {
                        <div class="ds-empty">{i18n::t("hero_changes.empty_timeline")}</div>
                    })}
                    {move || {
                        let list = feed_items.get();
                        (!list.is_empty()).then(|| view! { <PatchEntries list=list with_hero=true /> })
                    }}
                    {move || feed_more.get().then(|| view! {
                        <div style="text-align: center; margin-top: 14px">
                            <button type="button" class="ds-pill" disabled=move || feed_loading.get()
                                on:click=move |_| load_feed_page(feed_items.with_untracked(Vec::len), false)>
                                {i18n::t("matches.load_more")}
                            </button>
                        </div>
                    })}
                }>
                    {move || match heroes.get().flatten() {
                        None => view! { <LoadingBlock label=i18n::t("loading.patches") shape=Shape::List /> }.into_any(),
                        Some(Err(_)) => view! { <div class="ds-empty">{i18n::t("error.db")}</div> }.into_any(),
                        Some(Ok(_)) => {
                            let empty = shown_heroes.with(Vec::is_empty);
                            empty.then(|| view! { <div class="ds-empty">{i18n::t("heroes.empty")}</div> }).into_any()
                        }
                    }}
                    <div class="ds-hclist">
                        <For each=move || shown_heroes.get() key=|h| h.hero_name.clone() children=move |h| {
                            let name = h.hero_name.clone();
                            let on_toggle = {
                                let name = name.clone();
                                move |e: web_sys::Event| {
                                    let is_open = e.current_target()
                                        .and_then(|t| t.dyn_into::<web_sys::HtmlDetailsElement>().ok())
                                        .is_some_and(|d| d.open());
                                    if is_open {
                                        opened.update(|s| { s.insert(name.clone()); });
                                    }
                                }
                            };
                            let history = {
                                let name = name.clone();
                                move || opened.with(|s| s.contains(&name)).then(|| view! { <HeroHistory hero=name.clone() /> })
                            };
                            let latest = h.latest_class.clone().filter(|c| !c.is_empty());
                            let label = {
                                let name = name.clone();
                                move || dim.with(|d| d.label(&name))
                            };
                            let count_s = h.count.to_string();
                            let last_s = net::fmt_time(h.latest_date.as_deref());
                            view! {
                                <details class="ds-hc" on:toggle=on_toggle>
                                    <summary>
                                        <Portrait hero=name.clone() size=34 />
                                        <strong>{label}</strong>
                                        <span class="ds-tag award">{i18n::t_plural("hero_changes.changes_count", h.count, &[("count", count_s.as_str())])}</span>
                                        {latest.map(|c| view! { <span class=format!("ds-ptag {}", ptag_class(Some(&c))) style="padding: 3px 8px">{class_label(&c)}</span> })}
                                        <Link to=format!("/hero/{}", uri_component(&name)) class="ds-pill" style="padding: 3px 10px">{i18n::t("hero_changes.hero_page_link")}</Link>
                                        <span class="last">{i18n::t_args("hero_changes.last_date", &[("date", last_s.as_str())])}</span>
                                    </summary>
                                    {history}
                                </details>
                            }
                        } />
                    </div>
                </Show>
            </section>
        </div>
    }
}
