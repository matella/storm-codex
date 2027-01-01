//! Patch Notes: the dated list of the official HotS patch notes (HotsPatchNotes proxy), filtered by type on the
//! client. Port of `web/src/pages/Patches.tsx` and `DateBlock` of `components/ds/patch.tsx`.

use crate::loading::{LoadingBlock, Shape};
use leptos::prelude::*;
use storm_web_core::{
    aggregates::{patch_counts, patch_types, PatchList},
    i18n, net,
    route::uri_component,
};

use crate::{
    layout::LiveBus,
    ui::{fetch_reference_json, pill_class as pill, Link},
};

/// Date block `20 / Apr 2026` of a patch row.
#[component]
pub fn DateBlock(iso: Option<String>) -> impl IntoView {
    match iso.filter(|i| !i.is_empty()) {
        None => view! { <span class="ds-pdate"><b>"?"</b></span> }.into_any(),
        Some(i) => {
            let (day, month_year) = net::date_block(&i);
            view! { <span class="ds-pdate"><b>{day}</b><span>{month_year}</span></span> }.into_any()
        }
    }
}

#[component]
pub fn Patches() -> impl IntoView {
    let kind = RwSignal::new(String::new());
    let reference = crate::reference::use_reference();
    let bus = expect_context::<LiveBus>();
    let data = fetch_reference_json(
        move || {
            bus.patches.track(); // a new patch re-reads the list
            "/api/patches".to_string()
        },
        PatchList::from_json,
    );
    let items = move || match data.get() {
        Some(Ok(l)) => l.items,
        _ => Vec::new(),
    };
    let first_download = move || {
        reference.status.with(|s| {
            s.as_ref().filter(|s| s.version.is_none()).map(|s| {
                if s.enabled {
                    i18n::t("patches.not_cached_online")
                } else {
                    i18n::t("patches.not_cached_offline")
                }
            })
        })
    };
    view! {
        <div class="ds-page">
            <crate::ui::AtlasNav />
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("patches.title")}</div>
                <h1 class="ds-title" style="cursor: default">{i18n::t("patches.title")}</h1>
                <div class="ds-subtitle" style="cursor: default">
                    {move || {
                        let count_s = items().len().to_string();
                        i18n::t_args("patches.subtitle", &[("count", count_s.as_str())])
                    }}
                </div>
                <div class="ds-filterbar">
                    <button type="button" class=move || pill(kind.with(String::is_empty)) on:click=move |_| kind.set(String::new())>{i18n::t("mode.all")}</button>
                    {move || patch_types(&items()).into_iter().map(|t| {
                        let (t2, t3) = (t.clone(), t.clone());
                        view! { <button type="button" class=move || pill(kind.with(|k| *k == t2)) on:click=move |_| kind.set(t3.clone())>{t}</button> }
                    }).collect_view()}
                    <Link to="/hero-changes" class="ds-btn primary" style="margin-left: auto">{i18n::t("patches.changes_by_hero_link")}</Link>
                </div>
            </header>

            <section class="ds-sec" style="margin-top: 26px">
                {move || match data.get() {
                    None => view! { <LoadingBlock label=i18n::t("loading.patches") shape=Shape::List /> }.into_any(),
                    Some(Err(_)) => view! { <div class="ds-empty">{i18n::t("error.db")}</div> }.into_any(),
                    Some(Ok(l)) => {
                        let k = kind.get();
                        let all_empty = l.items.is_empty();
                        let rows: Vec<_> = l.items.into_iter().filter(|p| k.is_empty() || p.patch_type == k).collect();
                        view! {
                            {rows.is_empty().then(|| match first_download().filter(|_| all_empty) {
                                Some(text) => view! { <div class="ds-empty">{text} " " <Link to="/admin">{i18n::t("patches.open_this_pc")}</Link></div> }.into_any(),
                                None => view! { <div class="ds-empty">{i18n::t("patches.empty")}</div> }.into_any(),
                            })}
                            <div class="ds-plist">
                                {rows.into_iter().map(|p| {
                                    let href = format!("/patch/{}", uri_component(&p.internal_id));
                                    view! {
                                        <Link to=href class="ds-prow">
                                            <DateBlock iso=p.live_date.clone() />
                                            <span class="t">{p.patch_name.clone()}</span>
                                            <span class="ds-tag award">{p.patch_type.clone()}</span>
                                            {p.community_only.then(|| view! { <span class="ds-tag">{i18n::t("patches.community_notes")}</span> })}
                                            <span class="c">{patch_counts(&p)}</span>
                                        </Link>
                                    }
                                }).collect_view()}
                            </div>
                        }.into_any()
                    }
                }}
            </section>
        </div>
    }
}
