//! Hero: cover with the large portrait (universe colour), draft meta strip, maps,
//! interactive per-tier talent builder, hero matchups, winning builds, patch history.
//! Port of `web/src/pages/Hero.tsx`.

use std::collections::{BTreeMap, HashMap};

use leptos::prelude::*;
use leptos_router::{
    hooks::{use_location, use_navigate, use_params_map},
    NavigateOptions,
};
use storm_web_core::{
    aggregates::{agg_to_search, bar_class, has_map_art, search_to_agg, tone, AggFilter},
    herodetail::{
        best_map, maps_by_games, selection_from_picks, DimTalent, DraftMeta, DraftMetaHero,
        HeroDetail, HeroMatchups, MatchupEntry,
    },
    heroes::role_label,
    i18n, net,
    patchnotes::HeroPatchSection,
    players::{kda_ratio, num_or_dash, pct, wr_tone},
    route::{app_path, uri_component},
};

use crate::{
    patchui::PatchEntries,
    talents_ui::{fmt_f1, fmt_pct1, render_build_row, TalentTreePanel},
    ui::{
        fetch_operator_stats_json, fetch_reference_json, map_art, use_dim, use_maps, use_talents,
        AggFilterBar, Link, Portrait, SecHead, Tone,
    },
};

/// Talent build (`TierNChoice` → tree id) as a left-to-right icon + `#num` row with inline Copy.
#[component]
fn BuildSteps(
    hero: String,
    talents: BTreeMap<String, String>,
    dim: RwSignal<HashMap<String, DimTalent>>,
) -> impl IntoView {
    let hero_dim = use_dim();
    let rev_sig = crate::reference::use_reference().revision;
    move || {
        let rev = rev_sig.get();
        dim.with(|td| {
            let sel = selection_from_picks(&talents, td);
            let picks: Vec<(i64, String)> = sel.into_iter().collect();
            hero_dim.with(|hd| render_build_row(picks, &hero, td, hd, rev.as_deref(), true, false))
        })
    }
}

fn fmt_signed_1(v: f64) -> String {
    if v > 0.0 {
        // i18n-ignore
        format!("+{v:.1}")
    } else {
        format!("{v:.1}")
    }
}

fn influence_tone(v: f64) -> &'static str {
    if v > 0.0 {
        // i18n-ignore
        "hot"
    } else if v < 0.0 {
        // i18n-ignore
        "cold"
    } else {
        ""
    }
}

fn dm_stat(label: String, val: String, pct_suf: bool, cls: &'static str) -> impl IntoView {
    view! {
        <div class="ds-stat">
            <span class="ds-label">{label}</span>
            <strong class=cls>{val}{pct_suf.then(|| view! { <span>"%"</span> })}</strong>
        </div>
    }
}

/// Compact Draft Meta strip inside the hero cover when draft games include this hero.
#[component]
fn DraftMetaStrip(entry: DraftMetaHero) -> impl IntoView {
    let early = if entry.early_picks > 0 {
        format!("{}%", pct(entry.early_wins, entry.early_picks))
    } else {
        "—".to_string()
    };
    let late = if entry.late_picks > 0 {
        format!("{}%", pct(entry.late_wins, entry.late_picks))
    } else {
        "—".to_string()
    };
    view! {
        <div class="ds-statline hero-dmeta">
            {dm_stat(i18n::t("hero.draft_meta_ban"), fmt_f1(entry.ban_rate), true, "")}
            {dm_stat(i18n::t("hero.draft_meta_pick"), fmt_f1(entry.pick_rate), true, "")}
            {dm_stat(i18n::t("hero.draft_meta_pop"), fmt_f1(entry.popularity), true, "")}
            {dm_stat(i18n::t("hero.draft_meta_early_wr"), early, false, "")}
            {dm_stat(i18n::t("hero.draft_meta_late_wr"), late, false, "")}
            {dm_stat(i18n::t("hero.draft_meta_influence"), fmt_signed_1(entry.influence), false, influence_tone(entry.influence))}
        </div>
    }
}

/// Left-to-right 7-column talent tree wrapper matching `/hero/:name` section layout.
#[component]
fn TalentBuilderSection(
    hero: Signal<String>,
    filter: RwSignal<AggFilter>,
    num: u32,
) -> impl IntoView {
    view! {
        <section class="ds-sec">
            <SecHead num=num title=i18n::t("hero.talents_title") sub=i18n::t("hero.talents_sub") />
            <TalentTreePanel hero=hero filter=filter show_saved=false />
        </section>
    }
}

fn matchup_panel(title: String, rows: Vec<MatchupEntry>) -> AnyView {
    let max_g = rows.iter().map(|r| r.games).max().unwrap_or(1).max(1);
    let hero_dim = use_dim();
    view! {
        <div class="ds-panel">
            <div class="ds-panel-hd"><span class="ds-label">{title}</span></div>
            <div class="ds-rows">
                {rows.into_iter().map(|r| {
                    let p = r.win_rate.round() as i64;
                    let cls = wr_tone(p);
                    let w_bar = ((r.games * 100) as f64 / max_g as f64).round();
                    let label = hero_dim.with(|d| d.label(&r.hero));
                    view! {
                        <Link to=format!("/hero/{}", uri_component(&r.hero)) class="ds-srow">
                            <Portrait hero=r.hero.clone() size=34 tone=if p < 45 { Tone::Red } else { Tone::Plain } />
                            <span class="nm">{label}</span>
                            <i class="ds-bar"><b style=format!("width: {w_bar}%")></b></i>
                            <span class=format!("wr {cls}")>{fmt_pct1(r.win_rate)}</span>
                            <em>{format!("{}–{}", r.wins, r.games - r.wins)}</em>
                        </Link>
                    }
                }).collect_view()}
            </div>
        </div>
    }
    .into_any()
}

/// 2×2 Hero Matchups grid (`strong_against`, `weak_against`, `best_with`, `worst_with`).
#[component]
fn HeroMatchupsSection(
    hero: Signal<String>,
    filter: RwSignal<AggFilter>,
    num: u32,
) -> impl IntoView {
    let data = fetch_operator_stats_json(
        move || {
            format!(
                "/api/hero/{}/matchups?{}",
                uri_component(&hero.get()),
                net::agg_params(&filter.get())
            )
        },
        HeroMatchups::from_json,
    );
    move || {
        let mu = data.get()?.ok().filter(HeroMatchups::has_any)?;
        Some(view! {
            <section class="ds-sec">
                <SecHead num=num title=i18n::t("hero.matchups_title") sub=i18n::t("hero.matchups_sub") />
                <div class="ds-grid2">
                    {(!mu.strong_against.is_empty()).then(|| matchup_panel(i18n::t("hero.strong_against"), mu.strong_against))}
                    {(!mu.weak_against.is_empty()).then(|| matchup_panel(i18n::t("hero.weak_against"), mu.weak_against))}
                    {(!mu.best_with.is_empty()).then(|| matchup_panel(i18n::t("hero.best_with"), mu.best_with))}
                    {(!mu.worst_with.is_empty()).then(|| matchup_panel(i18n::t("hero.worst_with"), mu.worst_with))}
                </div>
            </section>
        })
    }
}

/// Hero to patch: the adjustments of this hero across the patch notes, newest first.
#[component]
fn HeroPatches(hero: Signal<String>, num: Signal<u32>) -> impl IntoView {
    let data = fetch_reference_json(
        move || format!("/api/hero/{}/patches", uri_component(&hero.get())),
        HeroPatchSection::list_from_json,
    );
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

    let data = fetch_operator_stats_json(
        move || {
            format!(
                "/api/hero/{}?{}",
                uri_component(&name.get()),
                net::agg_params(&filter.get())
            )
        },
        HeroDetail::from_json,
    );
    let draft_meta = fetch_operator_stats_json(
        move || format!("/api/draft-meta?{}", net::agg_params(&filter.get())),
        DraftMeta::from_json,
    );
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
                4
            } else {
                5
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
                        {move || loaded().filter(|d| d.games > 0).map(|_| view! {
                            <Link class="ds-btn primary" style="align-self: center" to=format!("/matches?hero={}", uri_component(&name.get()))>{i18n::t("hero.see_games")}</Link>
                        })}
                    </div>
                    {move || {
                        let dm = draft_meta.get()?.ok()?;
                        let entry = dm.by_hero(&name.get())?.clone();
                        Some(view! { <DraftMetaStrip entry=entry /> })
                    }}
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
                        <TalentBuilderSection hero=name filter=filter num=1 />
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
                    <TalentBuilderSection hero=name filter=filter num=2 />
                    <HeroMatchupsSection hero=name filter=filter num=3 />
                    {(!builds.is_empty()).then(|| view! {
                        <section class="ds-sec">
                            <SecHead num=4 title=i18n::t("hero.builds_title") sub=i18n::t("hero.builds_sub") />
                            <div class="ds-builds">
                                {builds.into_iter().map(|b| {
                                    let p = pct(b.wins, b.games);
                                    let wins = b.wins.to_string();
                                    let games = b.games.to_string();
                                    view! {
                                        <div class="ds-build">
                                            <div class="ds-build-hd"><strong class=tone(p)>{p}<i>"%"</i></strong><em>{i18n::t_args("common.wins_of_games", &[("wins", &wins), ("games", &games)])}</em></div>
                                            <BuildSteps hero=hero.clone() talents=b.talents.clone() dim=talents />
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
