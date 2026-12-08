//! Hero: cover with the large portrait (universe colour), maps, winning builds, patch history.
//! Port of `web/src/pages/Hero.tsx`.

use std::collections::HashMap;

use leptos::prelude::*;
use leptos_router::{
    hooks::{use_location, use_navigate, use_params_map},
    NavigateOptions,
};
use storm_web_core::{
    aggregates::{agg_to_search, bar_class, has_map_art, search_to_agg, tone, AggFilter},
    herodetail::{best_map, build_picks, decamelize, maps_by_games, DimTalent, HeroDetail},
    heroes::role_label,
    i18n, net,
    patchnotes::HeroPatchSection,
    players::{kda_ratio, num_or_dash, pct},
    route::{app_path, uri_component},
};

use crate::{
    patchui::PatchEntries,
    ui::{
        fetch_operator_stats, fetch_reference, map_art, use_dim, use_maps, use_talents,
        AggFilterBar, Link, Portrait, SecHead,
    },
};

/// Talent build (`TierNChoice` → tree id) as steps in level order. Names come from the reference data once loaded.
#[component]
fn BuildSteps(
    talents: std::collections::BTreeMap<String, String>,
    dim: RwSignal<HashMap<String, DimTalent>>,
) -> impl IntoView {
    view! {
        <div class="ds-bsteps">
            {build_picks(&talents).into_iter().map(|tid| {
                let lookup = {
                    let tid = tid.clone();
                    move || dim.with(|m| m.get(&tid).cloned())
                };
                let lookup2 = lookup.clone();
                let fallback = decamelize(&tid);
                view! {
                    <div class="ds-bstep" title=tid>
                        <span>{i18n::t("hero.level_prefix")}{move || lookup().map_or("?".to_string(), |i| i.tier.to_string())}</span>
                        <strong>{move || lookup2().map_or(fallback.clone(), |i| i.label().to_string())}</strong>
                    </div>
                }
            }).collect_view()}
        </div>
    }
}

/// Hero to patch: the adjustments of this hero across the patch notes, newest first.
#[component]
fn HeroPatches(hero: Signal<String>, num: Signal<u32>) -> impl IntoView {
    let data = fetch_reference::<Vec<HeroPatchSection>>(move || {
        format!("/api/hero/{}/patches", uri_component(&hero.get()))
    });
    move || {
        let list = data.get()?.ok().filter(|l| !l.is_empty())?;
        let count = list.len().to_string();
        let sub = i18n::t_plural(
            "hero.changes_sub",
            i64::try_from(list.len()).unwrap_or(i64::MAX),
            &[("count", &count)],
        );
        Some(view! {
            <section class="ds-sec">
                <SecHead num=num.get() title=i18n::t("hero.patch_history") sub=sub />
                <PatchEntries list=list />
            </section>
        })
    }
}

#[component]
pub fn Hero() -> impl IntoView {
    let params = use_params_map();
    // i18n-ignore
    let name = Signal::derive(move || params.read().get("name").unwrap_or_default());
    let loc = use_location();
    let nav = StoredValue::new_local(use_navigate());
    let dim = use_dim();
    let map_labels = use_maps();
    let talents = use_talents();

    // the filter lives in the URL (carried from the lists), both ways
    let filter = RwSignal::new(search_to_agg(&loc.search.get_untracked()));
    Effect::new(move |_| {
        let f = search_to_agg(&loc.search.get());
        if f != filter.get_untracked() {
            filter.set(f);
        }
    });
    Effect::new(move |_| {
        let f: AggFilter = filter.get();
        if f == search_to_agg(&loc.search.get_untracked()) {
            return;
        }
        let path = app_path(&loc.pathname.get_untracked()).to_string();
        let q = agg_to_search(&f);
        let to = if q.is_empty() {
            path
        } else {
            // i18n-ignore
            format!("{path}?{q}")
        };
        nav.with_value(|nav| {
            nav(
                &to,
                NavigateOptions {
                    replace: true,
                    ..Default::default()
                },
            )
        });
    });

    let data = fetch_operator_stats::<HeroDetail>(move || {
        format!(
            "/api/hero/{}?{}",
            uri_component(&name.get()),
            net::agg_params(&filter.get())
        )
    });
    let loaded = move || data.get().and_then(Result::ok);
    let ring = move || dim.with(|d| d.ring(Some(&name.get())));
    let kicker = move || {
        let n = name.get();
        dim.with(|d| {
            let universe = d
                .get(&n)
                .and_then(|h| h.universe.clone())
                // i18n-ignore
                .unwrap_or_else(|| "Nexus".into());
            match d.role(&n) {
                Some(r) => {
                    let role = role_label(r);
                    i18n::t_args(
                        "hero.kicker_role",
                        &[("universe", &universe), ("role", &role)],
                    )
                }
                None => i18n::t_args("hero.kicker", &[("universe", &universe)]),
            }
        })
    };
    let num = Signal::derive(move || match loaded() {
        Some(d) if d.games > 0 => {
            if d.builds.is_empty() {
                2
            } else {
                3
            }
        }
        _ => 1,
    });

    view! {
        <div class="ds-page">
            <header class="ds-hhead" style=move || format!("--ring: {}", ring())>
                {move || view! { <Portrait hero=name.get() size=180 class="xl" /> }}
                <div class="ds-hhead-txt">
                    <div class="ds-kicker">{kicker}</div>
                    <h1 class="ds-title" style="cursor: default">{move || dim.with(|d| d.label(&name.get()))}</h1>
                    <div class="ds-statline" style="margin-top: 16px">
                        <div class="ds-stat"><span class="ds-label">{i18n::t("common.win_rate")}</span>
                            <strong>{move || match data.get() { None => "…".to_string(), Some(_) => loaded().map_or(0, |d| pct(d.wins, d.games)).to_string() }}<span>"%"</span></strong>
                            <small>{move || loaded().map(|d| {
                                let wins = d.wins.to_string();
                                let losses = (d.games - d.wins).to_string();
                                let games = d.games.to_string();
                                i18n::t_args("common.record_games", &[("wins", &wins), ("losses", &losses), ("games", &games)])
                            }).unwrap_or_default()}</small></div>
                        <div class="ds-stat"><span class="ds-label">{i18n::t("common.avg_kdt")}</span>
                            <strong>{move || num_or_dash(loaded().and_then(|d| d.avg_kills))}<span>"/"</span>{move || num_or_dash(loaded().and_then(|d| d.avg_deaths))}<span>"/"</span>{move || num_or_dash(loaded().and_then(|d| d.avg_takedowns))}</strong>
                            <small>{move || {
                                let ratio = kda_ratio(loaded().and_then(|d| d.avg_takedowns), loaded().and_then(|d| d.avg_deaths));
                                i18n::t_args("common.kda_ratio_value", &[("ratio", &ratio)])
                            }}</small></div>
                        {move || {
                            let d = loaded()?;
                            let maps = maps_by_games(&d.by_map);
                            let b = best_map(&maps)?;
                            let best_label = b
                                .map
                                .as_deref()
                                .map(|m| map_labels.with(|ml| ml.label(m)))
                                .unwrap_or_default();
                            Some(view! {
                                <div class="ds-stat"><span class="ds-label">{i18n::t("hero.best_map")}</span><strong style="font-size: 24px">{best_label}</strong>
                                    <small>{format!("{}/{} · {}%", b.wins, b.games, pct(b.wins, b.games))}</small></div>
                            })
                        }}
                        {move || view! {
                            <Link class="ds-btn primary" style="align-self: center" to=format!("/matches?hero={}", uri_component(&name.get()))>{i18n::t("hero.see_games")}</Link>
                        }}
                    </div>
                    <AggFilterBar value=filter mine_label=i18n::t("common.my_games") />
                </div>
            </header>

            {move || data.get().is_none().then(|| view! {
                <crate::loading::LoadingBlock label=i18n::t("loading.heroes") shape=crate::loading::Shape::Cards />
            })}
            {move || match data.get() {
                Some(Err(_)) => Some(view! {
                    <div class="ds-empty" style="margin-top: 20px">{i18n::t("error.db")}</div>
                }.into_any()),
                Some(Ok(d)) if d.games == 0 => {
                    let hero_label = dim.with(|d| d.label(&name.get()));
                    Some(view! {
                        <div class="ds-empty" style="margin-top: 20px">{i18n::t_args("hero.empty", &[("hero", &hero_label)])}</div>
                    }.into_any())
                }
                _ => None,
            }}

            {move || {
                let d = loaded().filter(|d| d.games > 0)?;
                let hero = name.get();
                let maps = maps_by_games(&d.by_map);
                let builds = d.builds.clone();
                Some(view! {
                    <section class="ds-sec">
                        <SecHead num=1 title=i18n::t("nav.maps") sub=i18n::t("hero.maps_sub") />
                        <div class="ds-mapts">
                            {maps.into_iter().map(|x| {
                                let p = pct(x.wins, x.games);
                                let map = x.map.clone().unwrap_or_default();
                                let art = has_map_art(&map);
                                let t = tone(p);
                                let map_label = map_labels.with(|ml| ml.label(&map));
                                let to = match x.map.as_deref() {
                                    Some(m) if !m.is_empty() => format!(
                                        "/matches?hero={}&map={}",
                                        uri_component(&hero),
                                        uri_component(m)
                                    ),
                                    _ => format!("/matches?hero={}", uri_component(&hero)),
                                };
                                view! {
                                    <Link to=to
                                        class=if art { "ds-mapt" } else { "ds-mapt noart" }
                                        style=if art { map_art(&map) } else { String::new() }>
                                        <strong>{map_label}</strong>
                                        <div class="ds-mapt-f"><span class=format!("wr {t}")>{p}<i>"%"</i></span><em>{format!("{}/{}", x.wins, x.games)}</em></div>
                                        <i class=format!("ds-bar {}", bar_class(t))><b style=format!("width: {p}%")></b></i>
                                    </Link>
                                }
                            }).collect_view()}
                        </div>
                    </section>
                    {(!builds.is_empty()).then(|| view! {
                        <section class="ds-sec">
                            <SecHead num=2 title=i18n::t("hero.builds_title") sub=i18n::t("hero.builds_sub") />
                            <div class="ds-builds">
                                {builds.into_iter().map(|b| {
                                    let p = pct(b.wins, b.games);
                                    let wins = b.wins.to_string();
                                    let games = b.games.to_string();
                                    view! {
                                        <div class="ds-build">
                                            <div class="ds-build-hd"><strong class=tone(p)>{p}<i>"%"</i></strong><em>{i18n::t_args("common.wins_of_games", &[("wins", &wins), ("games", &games)])}</em></div>
                                            <BuildSteps talents=b.talents.clone() dim=talents />
                                        </div>
                                    }
                                }).collect_view()}
                            </div>
                        </section>
                    })}
                })
            }}

            <HeroPatches hero=name num=num />
        </div>
    }
}
