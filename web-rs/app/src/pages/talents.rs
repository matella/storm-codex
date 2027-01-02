//! Dedicated `/talents` Talent Builder page across all 91 heroes: left-to-right 7-column
//! talent trees with icons, slot numbers (`#1`–`#5`), build codes, import/export, and saved builds.

use leptos::{prelude::*, web_sys};
use leptos_router::{
    hooks::{use_location, use_navigate},
    NavigateOptions,
};
use storm_web_core::{
    aggregates::search_to_agg,
    heroes::role_label,
    i18n,
    route::{query_value, uri_component},
};

use crate::{
    talents_ui::{attr, closest_el, kid, txt, TalentTreePanel},
    ui::{use_dim, use_slash_focus, AggFilterBar, Link, Portrait},
};

#[component]
pub fn Talents() -> impl IntoView {
    let dim = use_dim();
    let loc = use_location();
    let nav = StoredValue::new_local(use_navigate());
    let search_ref = NodeRef::<leptos::html::Input>::new();
    let rail_ref = NodeRef::<leptos::html::Div>::new();
    use_slash_focus(search_ref);

    let init_search = loc.search.get_untracked();
    // i18n-ignore
    let init_hero = query_value(&init_search, "hero").unwrap_or_default();
    // i18n-ignore
    let init_code = query_value(&init_search, "code").filter(|s| !s.is_empty());

    let selected_hero = RwSignal::new(init_hero);
    let hero_q = RwSignal::new(String::new());
    let filter = RwSignal::new(search_to_agg(&init_search));

    Effect::new(move |_| {
        if !selected_hero.with_untracked(String::is_empty) {
            return;
        }
        if let Some(h) = dim.with(|d| d.names().into_iter().next()) {
            selected_hero.set(h);
        }
    });

    let pick_hero = move |h: String| {
        if h.is_empty() {
            return;
        }
        selected_hero.set(h.clone());
        // i18n-ignore
        let to = format!("/talents?hero={}", uri_component(&h));
        nav.with_value(|n| {
            n(
                &to,
                NavigateOptions {
                    replace: true,
                    ..Default::default()
                },
            );
        });
    };

    let active_hero = Signal::derive(move || {
        let cur = selected_hero.get();
        if !cur.is_empty() {
            return cur;
        }
        dim.with(|d| d.names().into_iter().next().unwrap_or_default())
    });

    // Lightweight DOM rail avoids 91 Portrait components / reactive closures.
    Effect::new(move |_| {
        let Some(host) = rail_ref.get() else {
            return;
        };
        let q = hero_q.get().trim().to_lowercase();
        let cur = active_hero.get();
        host.set_text_content(None);
        dim.with(|d| {
            for h in d.names() {
                let lbl = d.label(&h);
                if !q.is_empty()
                    && !h.to_lowercase().contains(&q)
                    && !lbl.to_lowercase().contains(&q)
                {
                    continue;
                }
                let b = txt(
                    // i18n-ignore
                    "button",
                    // i18n-ignore
                    if cur == h { "tb-hchip on" } else { "tb-hchip" },
                    &lbl,
                );
                // i18n-ignore
                attr(&b, "type", "button");
                // i18n-ignore
                attr(&b, "data-hero", &h);
                kid(&host, &b);
            }
        });
    });

    let on_rail_click = move |ev: web_sys::MouseEvent| {
        // i18n-ignore
        if let Some(h) = closest_el(&ev, "[data-hero]").and_then(|e| e.get_attribute("data-hero")) {
            pick_hero(h);
        }
    };

    view! {
        <div class="ds-page tb-page">
            <header class="ds-head">
                <div>
                    <div class="ds-kicker">{i18n::t("nav.heroes")}</div>
                    <h1 class="ds-title">{i18n::t("talents.title")}</h1>
                    <div class="ds-subtitle">{i18n::t("talents.subtitle")}</div>
                </div>
            </header>

            <div class="ds-panel tb-picker">
                <div class="tb-picker-top">
                    <input type="search" node_ref=search_ref class="ds-input tb-search"
                        aria-label=i18n::t("talents.search_hero")
                        placeholder=i18n::t("talents.search_hero")
                        prop:value=move || hero_q.get()
                        on:input=move |ev| hero_q.set(event_target_value(&ev)) />
                </div>
                <div class="tb-hero-rail" node_ref=rail_ref on:click=on_rail_click></div>
            </div>

            {move || {
                let h = active_hero.get();
                if h.is_empty() {
                    return view! { <div class="ds-empty-row">{i18n::t("common.loading")}</div> }.into_any();
                }
                let role = dim.with(|d| d.role(&h).map(role_label));
                let lbl = dim.with(|d| d.label(&h));
                // i18n-ignore
                let hero_href = format!("/hero/{}", uri_component(&h));
                view! {
                    <div class="tb-hero-bar">
                        <Portrait hero=h.clone() size=48 captioned=true />
                        <div class="tb-hero-id">
                            <h2>{lbl}</h2>
                            {role.map(|r| view! { <span class="muted">{r}</span> })}
                        </div>
                        <div class="tb-hero-links">
                            <Link to=hero_href class="ds-btn small">{i18n::t("nav.hero")}</Link>
                        </div>
                    </div>
                }.into_any()
            }}
            <AggFilterBar value=filter mine_label=i18n::t("common.my_games") />
            <TalentTreePanel hero=active_hero filter=filter show_saved=true initial_code=init_code.unwrap_or_default() />
        </div>
    }
}
