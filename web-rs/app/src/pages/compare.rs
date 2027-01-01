//! Head to head: Player vs Player (`?a=<toon>&b=<toon>`) and Hero vs Hero (`?kind=hero&ha=<hero>&hb=<hero>`).
//! Spec `docs/specs/2026-11-17-local-insights-design.md`, F6.

use std::collections::{BTreeSet, HashMap};

use crate::loading::{LoadingBlock, Shape};
use leptos::{prelude::*, task::spawn_local};
use leptos_router::{
    hooks::{use_location, use_navigate},
    NavigateOptions,
};
use serde_json::Value as J;
use storm_web_core::{
    aggregates::{bar_class, tone, HeroStat},
    herodetail::HeroDetail,
    heroes::role_label,
    i18n,
    insights::{pct, Card, Compare},
    net,
    players::{fmt_k_or_num, kda_ratio, num_or_dash, pct as pct_i64, PlayerSearch},
    route::{query_value, uri_component},
    session::to_fixed1,
};

use crate::ui::{
    fetch_operator_stats_json, fetch_opt_reference_json, pill_class, use_dim, use_maps, Link,
    Portrait, SecHead,
};

/// Minimal plain-Value reader for a matchup row in `GET /api/hero/{hero}/matchups`.
#[derive(Clone, Debug, Default)]
struct MatchupEntry {
    hero: String,
    games: i64,
    wins: i64,
    win_rate: f64,
}

impl MatchupEntry {
    fn from_json(v: &J) -> Self {
        Self {
            hero: v
                // i18n-ignore
                .get("hero")
                .and_then(J::as_str)
                .unwrap_or_default()
                .to_owned(),
            // i18n-ignore
            games: v.get("games").and_then(J::as_i64).unwrap_or(0),
            // i18n-ignore
            wins: v.get("wins").and_then(J::as_i64).unwrap_or(0),
            // i18n-ignore
            win_rate: v.get("win_rate").and_then(J::as_f64).unwrap_or(0.0),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct HeroMatchupLite {
    all_enemies: Vec<MatchupEntry>,
    all_allies: Vec<MatchupEntry>,
}

impl HeroMatchupLite {
    fn from_json(v: &J) -> Self {
        let parse = |key: &str| {
            v.get(key)
                .and_then(J::as_array)
                .map(|arr| arr.iter().map(MatchupEntry::from_json).collect())
                .unwrap_or_default()
        };
        Self {
            // i18n-ignore
            all_enemies: parse("all_enemies"),
            // i18n-ignore
            all_allies: parse("all_allies"),
        }
    }
}

/// Name field + "Find" → a list of accounts to pick from. Never picks the first hit on its own.
#[component]
pub(crate) fn Picker(#[prop(into)] label: String, on_pick: Callback<String>) -> impl IntoView {
    let q = RwSignal::new(String::new());
    let hits = RwSignal::new(None::<Result<PlayerSearch, String>>);
    let searching = RwSignal::new(false);
    let generation = StoredValue::new(0_u64);
    let edit = move |event| {
        generation.update_value(|n| *n = n.wrapping_add(1));
        q.set(event_target_value(&event));
        hits.set(None);
        searching.set(false);
    };
    let find = move || {
        let text = q.get_untracked();
        if text.trim().chars().count() < 2 || searching.get_untracked() {
            return;
        }
        searching.set(true);
        let request = generation.get_value();
        spawn_local(async move {
            let url = format!(
                "/api/players/search?q={}&limit=8",
                uri_component(text.trim())
            );
            let result = net::get_json::<J>(&url)
                .await
                .map(|v| PlayerSearch::from_json(&v));
            if generation.try_get_value() == Some(request) {
                hits.set(Some(result));
                searching.set(false);
            }
        });
    };
    view! {
        <div class="ds-panel">
            <span class="ds-label">{label.clone()}</span>
            <div class="ds-filterbar">
                <input class="ds-input" aria-label=label placeholder=i18n::t("compare.picker_placeholder") prop:value=move || q.get()
                    on:input=edit
                    // i18n-ignore
                    on:keydown=move |e| if e.key() == "Enter" { find() } />
                <button type="button" class="ds-pill" disabled=move || searching.get() on:click=move |_| find()>
                    {move || searching.get().then(|| view! { <crate::loading::ActivityText label=i18n::t("loading.players") /> })}
                    {move || (!searching.get()).then(|| i18n::t("compare.find"))}
                </button>
            </div>
            {move || hits.get().map(|result| match result {
                Err(_) => view! { <div role="status" class="ds-empty">{i18n::t("search.players_failed")}</div> }.into_any(),
                Ok(h) if h.hits.is_empty() => view! { <div class="ds-empty">{i18n::t("compare.no_player")}</div> }.into_any(),
                Ok(h) => h.hits.into_iter().map(|p| {
                    let t = p.toon.clone();
                    let games = p.games.to_string();
                    view! {
                        <button type="button" class="ds-kv nexus-player-hit" on:click=move |_| { hits.set(None); on_pick.run(t.clone()) }>
                            <span>{p.name.clone().unwrap_or(p.matched_name.clone())}</span>
                            <span class="ds-num">{i18n::t_plural("common.games_count", p.games, &[("count", &games)])}</span>
                        </button>
                    }
                }).collect_view().into_any()
            })}
        </div>
    }
}

#[component]
fn PlayerCard(c: Card) -> impl IntoView {
    let dim = use_dim();
    let wr = pct(c.wins, c.games);
    let name = c.name.clone().unwrap_or_else(|| c.toon.clone());
    let wins = c.wins.to_string();
    let losses = c.games.saturating_sub(c.wins).to_string();
    let games = c.games.to_string();
    view! {
        <div class="ds-panel">
            <div class="ds-kicker"><Link to=format!("/player/{}", uri_component(&c.toon))>{name}</Link>
                " · "<Link to=format!("/matches?with={}", uri_component(&c.toon))>{i18n::t("compare.your_games_with")}</Link>
                " · "<Link to=format!("/matches?against={}", uri_component(&c.toon))>{i18n::t("compare.against_link")}</Link></div>
            <div class="ds-statline">
                <div class="ds-stat"><span class="ds-label">{i18n::t("common.win_rate")}</span><strong>{wr}<span>"%"</span></strong><small>{i18n::t_args("common.record_games", &[("wins", &wins), ("losses", &losses), ("games", &games)])}</small></div>
                <div class="ds-stat"><span class="ds-label">{i18n::t("compare.avg_kda")}</span><strong>
                    {c.kills.map_or("—".into(), |v| v.to_string())}<span>"/"</span>
                    {c.deaths.map_or("—".into(), |v| v.to_string())}<span>"/"</span>
                    {c.assists.map_or("—".into(), |v| v.to_string())}
                </strong></div>
            </div>
            <div class="ds-chips" style="margin-top: 12px">
                {c.heroes.into_iter().map(|h| {
                    let hero_key = h.hero.clone();
                    let rate = pct(h.wins, h.games).to_string();
                    let games = h.games.to_string();
                    view! {
                        <span class="ds-chip"><Portrait hero=h.hero size=24 />{move || {
                            let hero = dim.with(|d| d.label(&hero_key));
                            i18n::t_args("compare.hero_chip", &[("hero", &hero), ("games", &games), ("rate", &rate)])
                        }}</span>
                    }
                }).collect_view()}
            </div>
        </div>
    }
}

#[component]
fn HeroCard(d: HeroDetail) -> impl IntoView {
    let dim = use_dim();
    let wr = pct_i64(d.wins, d.games);
    let label = dim.with(|dm| dm.label(&d.hero));
    let role = dim.with(|dm| dm.role(&d.hero).map(role_label));
    let ratio = kda_ratio(d.avg_takedowns, d.avg_deaths);
    let wins = d.wins.to_string();
    let losses = d.games.saturating_sub(d.wins).to_string();
    let games = d.games.to_string();
    let fmt_avg = |v: Option<f64>| v.map_or_else(|| "—".to_string(), fmt_k_or_num);
    view! {
        <div class="ds-panel">
            <div style="display: flex; align-items: center; gap: 12px; margin-bottom: 12px">
                <Portrait hero=d.hero.clone() size=56 />
                <div>
                    <div class="ds-kicker"><Link to=format!("/hero/{}", uri_component(&d.hero))>{label}</Link></div>
                    {role.map(|r| view! { <small style="opacity: 0.75">{r}</small> })}
                </div>
            </div>
            <div class="ds-statline">
                <div class="ds-stat"><span class="ds-label">{i18n::t("common.games")}</span><strong>{d.games}</strong><small>{i18n::t_args("common.record_games", &[("wins", &wins), ("losses", &losses), ("games", &games)])}</small></div>
                <div class="ds-stat"><span class="ds-label">{i18n::t("common.win_rate")}</span><strong class=format!("wr {}", tone(wr))>{wr}<span>"%"</span></strong></div>
                <div class="ds-stat"><span class="ds-label">{i18n::t("common.avg_kdt")}</span><strong>{num_or_dash(d.avg_kills)}<span>"/"</span>{num_or_dash(d.avg_deaths)}<span>"/"</span>{num_or_dash(d.avg_takedowns)}</strong><small>{i18n::t_args("common.kda_ratio_value", &[("ratio", &ratio)])}</small></div>
            </div>
            <div class="ds-statline" style="margin-top: 12px">
                <div class="ds-stat"><span class="ds-label">{i18n::t("stat.hero_damage")}</span><strong>{fmt_avg(d.avg_hero_dmg)}</strong></div>
                <div class="ds-stat"><span class="ds-label">{i18n::t("stat.siege_damage")}</span><strong>{fmt_avg(d.avg_siege_dmg)}</strong></div>
                <div class="ds-stat"><span class="ds-label">{i18n::t("stat.healing")}</span><strong>{fmt_avg(d.avg_healing)}</strong></div>
                <div class="ds-stat"><span class="ds-label">{i18n::t("stat.xp")}</span><strong>{fmt_avg(d.avg_xp)}</strong></div>
            </div>
        </div>
    }
}

#[component]
fn HeroCompareView(
    ha: Signal<Option<String>>,
    hb: Signal<Option<String>>,
    set_hero: impl Fn(&'static str, String) + Copy + 'static,
) -> impl IntoView {
    let dim = use_dim();
    let map_labels = use_maps();
    let heroes = fetch_operator_stats_json(|| "/api/heroes".to_string(), HeroStat::list_from_json);
    let detail_a = fetch_opt_reference_json(
        move || ha.get().map(|h| format!("/api/hero/{}", uri_component(&h))),
        HeroDetail::from_json,
    );
    let detail_b = fetch_opt_reference_json(
        move || hb.get().map(|h| format!("/api/hero/{}", uri_component(&h))),
        HeroDetail::from_json,
    );
    let matchups = fetch_opt_reference_json(
        move || match (ha.get(), hb.get()) {
            (Some(a), Some(b)) if a != b => {
                Some(format!("/api/hero/{}/matchups", uri_component(&a)))
            }
            _ => None,
        },
        HeroMatchupLite::from_json,
    );
    let sorted_options = move || {
        let mut opts: Vec<(String, String)> = heroes
            .get()
            .and_then(Result::ok)
            .unwrap_or_default()
            .into_iter()
            .map(|h| {
                let lbl = dim.with(|dm| dm.label(&h.hero));
                (h.hero, lbl)
            })
            .collect();
        opts.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        opts
    };
    view! {
        <section class="ds-sec ds-cmp ds-two-col">
            <div class="ds-panel">
                <span class="ds-label">{i18n::t("compare.hero_a")}</span>
                <select class="ds-input" style="width: 100%; margin-top: 8px" aria-label=i18n::t("compare.hero_a")
                    prop:value=move || {
                        let _ = heroes.get();
                        ha.get().unwrap_or_default()
                    }
                    // i18n-ignore
                    on:change=move |e| set_hero("ha", event_target_value(&e))>
                    <option value="" prop:selected=move || ha.get().is_none()>{i18n::t("compare.hero_pick_placeholder")}</option>
                    {move || sorted_options().into_iter().map(|(k, l)| {
                        let k_attr = k.clone();
                        let k_prop = k.clone();
                        view! {
                            <option
                                value=k
                                selected=move || ha.get().as_deref() == Some(k_attr.as_str())
                                prop:selected=move || ha.get().as_deref() == Some(k_prop.as_str())
                            >{l}</option>
                        }
                    }).collect_view()}
                </select>
            </div>
            <div class="ds-panel">
                <span class="ds-label">{i18n::t("compare.hero_b")}</span>
                <select class="ds-input" style="width: 100%; margin-top: 8px" aria-label=i18n::t("compare.hero_b")
                    prop:value=move || {
                        let _ = heroes.get();
                        hb.get().unwrap_or_default()
                    }
                    // i18n-ignore
                    on:change=move |e| set_hero("hb", event_target_value(&e))>
                    <option value="" prop:selected=move || hb.get().is_none()>{i18n::t("compare.hero_pick_placeholder")}</option>
                    {move || sorted_options().into_iter().map(|(k, l)| {
                        let k_attr = k.clone();
                        let k_prop = k.clone();
                        view! {
                            <option
                                value=k
                                selected=move || hb.get().as_deref() == Some(k_attr.as_str())
                                prop:selected=move || hb.get().as_deref() == Some(k_prop.as_str())
                            >{l}</option>
                        }
                    }).collect_view()}
                </select>
            </div>
        </section>

        {move || {
            let (Some(hero_a), Some(hero_b)) = (ha.get(), hb.get()) else {
                return view! { <div class="ds-empty">{i18n::t("compare.hero_pick_two")}</div> }.into_any();
            };
            match (detail_a.get(), detail_b.get()) {
                (None, _) | (_, None) => {
                    view! { <LoadingBlock label=i18n::t("loading.statistics") shape=Shape::Cards /> }.into_any()
                }
                (Some(Err(e)), _) | (_, Some(Err(e))) => {
                    view! { <div class="ds-empty">{i18n::t_args("compare.load_error", &[("error", &e)])}</div> }.into_any()
                }
                (Some(Ok(da)), Some(Ok(db))) => {
                    let la = dim.with(|dm| dm.label(&hero_a));
                    let lb = dim.with(|dm| dm.label(&hero_b));
                    let maps_a: HashMap<String, (i64, i64)> = da.by_map.iter().filter_map(|m| m.map.clone().map(|k| (k, (m.games, m.wins)))).collect();
                    let maps_b: HashMap<String, (i64, i64)> = db.by_map.iter().filter_map(|m| m.map.clone().map(|k| (k, (m.games, m.wins)))).collect();
                    let mut all_maps: BTreeSet<String> = BTreeSet::new();
                    all_maps.extend(maps_a.keys().cloned());
                    all_maps.extend(maps_b.keys().cloned());
                    let mut map_rows: Vec<(String, i64, i64, i64, i64)> = all_maps
                        .into_iter()
                        .map(|m| {
                            let (ga, wa) = maps_a.get(&m).copied().unwrap_or((0, 0));
                            let (gb, wb) = maps_b.get(&m).copied().unwrap_or((0, 0));
                            (m, ga, wa, gb, wb)
                        })
                        .collect();
                    map_rows.sort_by_key(|r| std::cmp::Reverse(r.1 + r.3));
                    let same_hero = hero_a == hero_b;
                    let hero_b_mu = hero_b.clone();
                    let matchup_panel = move || {
                        if same_hero {
                            return view! { <div class="ds-empty">{i18n::t("compare.hero_same_note")}</div> }.into_any();
                        }
                        match matchups.get() {
                            None => view! { <LoadingBlock label=i18n::t("loading.statistics") shape=Shape::Cards /> }.into_any(),
                            Some(Err(_)) => view! { <div class="ds-empty">{i18n::t("compare.hero_no_matchup")}</div> }.into_any(),
                            Some(Ok(mu)) => {
                                let vs = mu.all_enemies.iter().find(|r| r.hero == hero_b_mu);
                                let with = mu.all_allies.iter().find(|r| r.hero == hero_b_mu);
                                if vs.is_none() && with.is_none() {
                                    return view! { <div class="ds-empty">{i18n::t("compare.hero_no_matchup")}</div> }.into_any();
                                }
                                let stat_block = |lbl: String, entry: Option<&MatchupEntry>| match entry {
                                    None => view! { <div class="ds-stat"><span class="ds-label">{lbl}</span><strong>"—"</strong></div> }.into_any(),
                                    Some(e) => {
                                        let p = e.win_rate.round() as i64;
                                        let g_s = e.games.to_string();
                                        let w_s = e.wins.to_string();
                                        let l_s = e.games.saturating_sub(e.wins).to_string();
                                        view! {
                                            <div class="ds-stat">
                                                <span class="ds-label">{lbl}</span>
                                                <strong class=format!("wr {}", tone(p))>{to_fixed1(e.win_rate)}<span>"%"</span></strong>
                                                <small>{i18n::t_args("common.record_games", &[("wins", &w_s), ("losses", &l_s), ("games", &g_s)])}</small>
                                            </div>
                                        }.into_any()
                                    }
                                };
                                view! {
                                    <div class="ds-statline">
                                        {stat_block(i18n::t_args("compare.hero_vs_label", &[("a", &la), ("b", &lb)]), vs)}
                                        {stat_block(i18n::t_args("compare.hero_with_label", &[("a", &la), ("b", &lb)]), with)}
                                    </div>
                                }.into_any()
                            }
                        }
                    };
                    view! {
                        <section class="ds-sec ds-two-col">
                            <HeroCard d=da />
                            <HeroCard d=db />
                        </section>
                        <section class="ds-sec">
                            <SecHead num=1 title=i18n::t("compare.hero_matchup_title") />
                            <div class="ds-panel">
                                {matchup_panel}
                            </div>
                        </section>
                        <section class="ds-sec">
                            <SecHead num=2 title=i18n::t("compare.hero_maps_title") sub=i18n::t("compare.hero_maps_sub") />
                            <div class="ds-panel flush scroll">
                                {if map_rows.is_empty() {
                                    view! { <div class="ds-empty">{i18n::t("compare.hero_no_maps")}</div> }.into_any()
                                } else {
                                    let la_hd = dim.with(|dm| dm.label(&hero_a));
                                    let lb_hd = dim.with(|dm| dm.label(&hero_b));
                                    view! {
                                        <table class="ds-table">
                                            <thead>
                                                <tr>
                                                    <th>{i18n::t("maps.col_map")}</th>
                                                    <th>{la_hd}</th>
                                                    <th>{lb_hd}</th>
                                                </tr>
                                            </thead>
                                            <tbody>
                                                {map_rows.into_iter().map(|(m, ga, wa, gb, wb)| {
                                                    let m_label = map_labels.with(|ml| ml.label(&m));
                                                    let cell = |g: i64, w: i64| {
                                                        if g == 0 {
                                                            view! { <span class="ds-num">"—"</span> }.into_any()
                                                        } else {
                                                            let p = pct_i64(w, g);
                                                            let p_s = p.to_string();
                                                            let g_s = g.to_string();
                                                            view! {
                                                                <div class="ds-cell">
                                                                    <span class=format!("wr {}", tone(p))>{i18n::t_args("common.pct_games_short", &[("pct", &p_s), ("games", &g_s)])}</span>
                                                                    <i class=bar_class(tone(p))><b style=format!("width: {p}%")></b></i>
                                                                </div>
                                                            }.into_any()
                                                        }
                                                    };
                                                    view! {
                                                        <tr>
                                                            <td>{m_label}</td>
                                                            <td>{cell(ga, wa)}</td>
                                                            <td>{cell(gb, wb)}</td>
                                                        </tr>
                                                    }
                                                }).collect_view()}
                                            </tbody>
                                        </table>
                                    }.into_any()
                                }}
                            </div>
                        </section>
                    }.into_any()
                }
            }
        }}
    }
}

#[component]
pub fn ComparePage() -> impl IntoView {
    let dim = use_dim();
    let map_labels = use_maps();
    let loc = use_location();
    let nav = StoredValue::new_local(use_navigate());
    let hero_mode = Signal::derive(move || {
        // i18n-ignore
        query_value(&loc.search.get(), "kind").as_deref() == Some("hero")
    });
    let a = Signal::derive(move || query_value(&loc.search.get(), "a").filter(|s| !s.is_empty()));
    let b = Signal::derive(move || query_value(&loc.search.get(), "b").filter(|s| !s.is_empty()));
    let ha = Signal::derive(move || query_value(&loc.search.get(), "ha").filter(|s| !s.is_empty()));
    let hb = Signal::derive(move || query_value(&loc.search.get(), "hb").filter(|s| !s.is_empty()));
    let set_player = move |key: &'static str, toon: String| {
        let (mut na, mut nb) = (a.get_untracked(), b.get_untracked());
        // i18n-ignore
        if key == "a" {
            na = Some(toon)
        } else {
            nb = Some(toon)
        }
        let q = format!(
            "/compare?a={}&b={}",
            uri_component(&na.unwrap_or_default()),
            uri_component(&nb.unwrap_or_default())
        );
        nav.with_value(|n| {
            n(
                &q,
                NavigateOptions {
                    replace: true,
                    ..Default::default()
                },
            )
        });
    };
    let set_hero = move |key: &'static str, hero: String| {
        let (mut nha, mut nhb) = (ha.get_untracked(), hb.get_untracked());
        // i18n-ignore
        if key == "ha" {
            nha = (!hero.is_empty()).then_some(hero);
        } else {
            nhb = (!hero.is_empty()).then_some(hero);
        }
        let q = format!(
            "/compare?kind=hero&ha={}&hb={}",
            uri_component(&nha.unwrap_or_default()),
            uri_component(&nhb.unwrap_or_default())
        );
        nav.with_value(|n| {
            n(
                &q,
                NavigateOptions {
                    replace: true,
                    ..Default::default()
                },
            )
        });
    };
    let set_mode = move |is_hero: bool| {
        let q = if is_hero {
            format!(
                "/compare?kind=hero&ha={}&hb={}",
                uri_component(&ha.get_untracked().unwrap_or_default()),
                uri_component(&hb.get_untracked().unwrap_or_default())
            )
        } else {
            format!(
                "/compare?a={}&b={}",
                uri_component(&a.get_untracked().unwrap_or_default()),
                uri_component(&b.get_untracked().unwrap_or_default())
            )
        };
        nav.with_value(|n| {
            n(
                &q,
                NavigateOptions {
                    replace: true,
                    ..Default::default()
                },
            )
        });
    };
    let data = fetch_opt_reference_json(
        move || match (hero_mode.get(), a.get(), b.get()) {
            (false, Some(a), Some(b)) => Some(format!(
                "/api/compare?a={}&b={}",
                uri_component(&a),
                uri_component(&b)
            )),
            _ => None,
        },
        Compare::from_json,
    );
    view! {
        <div class="ds-page">
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("compare.kicker")}</div>
                <h1 class="ds-title" style="cursor: default">
                    {move || if hero_mode.get() { i18n::t("compare.hero_title") } else { i18n::t("compare.title") }}
                </h1>
                <div class="ds-subtitle" style="cursor: default">
                    {move || if hero_mode.get() { i18n::t("compare.hero_subtitle") } else { i18n::t("compare.subtitle") }}
                </div>
                <div class="ds-filterbar" role="tablist" aria-label=i18n::t("compare.mode_aria") style="margin-top: 12px">
                    <button type="button" role="tab" class=move || pill_class(!hero_mode.get()) aria-selected=move || (!hero_mode.get()).to_string() on:click=move |_| set_mode(false)>{i18n::t("compare.mode_players")}</button>
                    <button type="button" role="tab" class=move || pill_class(hero_mode.get()) aria-selected=move || hero_mode.get().to_string() on:click=move |_| set_mode(true)>{i18n::t("compare.mode_heroes")}</button>
                </div>
            </header>
            {move || if hero_mode.get() {
                view! { <HeroCompareView ha=ha hb=hb set_hero=set_hero /> }.into_any()
            } else {
                view! {
                    <section class="ds-sec ds-cmp ds-two-col">
                        // i18n-ignore
                        <Picker label=i18n::t("compare.player_a") on_pick=Callback::new(move |t| set_player("a", t)) />
                        // i18n-ignore
                        <Picker label=i18n::t("compare.player_b") on_pick=Callback::new(move |t| set_player("b", t)) />
                    </section>
                    {move || {
                        if a.get().is_none() || b.get().is_none() {
                            return view! { <div class="ds-empty">{i18n::t("compare.pick_two")}</div> }.into_any();
                        }
                        match data.get() {
                            None => view! { <LoadingBlock label=i18n::t("loading.statistics") shape=Shape::Cards /> }.into_any(),
                            Some(Err(e)) => view! { <div class="ds-empty">{i18n::t_args("compare.load_error", &[("error", &e)])}</div> }.into_any(),
                            Some(Ok(c)) => {
                                let an = c.a.name.clone().unwrap_or(c.a.toon.clone());
                                let bn = c.b.name.clone().unwrap_or(c.b.toon.clone());
                                let rows = c.shared.into_iter().map(|g| {
                                    let won = g.a_win == Some(true);
                                    view! {
                                        <tr>
                                            <td><Link to=format!("/match/{}", g.match_id)>{net::fmt_time(g.played_at.as_deref())}</Link></td>
                                            <td>{g.map.as_deref().map(|m| map_labels.with(|ml| ml.label(m))).unwrap_or_default()}</td>
                                            <td>{if g.together { i18n::t("compare.together_lower") } else { i18n::t("compare.against_lower") }}</td>
                                            <td>{g.a_hero.as_deref().map(|h| dim.with(|d| d.label(h))).unwrap_or_default()}</td>
                                            <td>{g.b_hero.as_deref().map(|h| dim.with(|d| d.label(h))).unwrap_or_default()}</td>
                                            <td class=if won { "ds-us" } else { "ds-them" }>{if g.together { if won { i18n::t("compare.won_lower") } else { i18n::t("compare.lost_lower") } } else if won { i18n::t("compare.a_won") } else { i18n::t("compare.b_won") }}</td>
                                        </tr>
                                    }
                                }).collect_view();
                                let together_games = c.together.games.to_string();
                                let together_rate = pct(c.together.wins, c.together.games).to_string();
                                view! {
                                    <section class="ds-sec ds-two-col">
                                        <PlayerCard c=c.a />
                                        <PlayerCard c=c.b />
                                    </section>
                                    <section class="ds-sec">
                                        <SecHead num=1 title=i18n::t("compare.shared_games") />
                                        <div class="ds-panel">
                                            <div class="ds-statline">
                                                <div class="ds-stat"><span class="ds-label">{i18n::t("compare.together")}</span><strong>{c.together.wins}<span>"–"</span>{c.together.games.saturating_sub(c.together.wins)}</strong><small>{i18n::t_args("compare.games_rate", &[("games", &together_games), ("rate", &together_rate)])}</small></div>
                                                // i18n-ignore
                                                <div class="ds-stat"><span class="ds-label">{i18n::t("compare.against")}</span><strong>{c.against.a_wins}<span>"–"</span>{c.against.games.saturating_sub(c.against.a_wins)}</strong><small>{format!("{an} – {bn}")}</small></div>
                                            </div>
                                        </div>
                                        <div class="ds-panel flush scroll" style="margin-top: 12px">
                                            <table class="ds-table">
                                                <thead><tr><th>{i18n::t("compare.col_when")}</th><th>{i18n::t("maps.col_map")}</th><th>""</th><th>{i18n::t("compare.col_a")}</th><th>{i18n::t("compare.col_b")}</th><th>{i18n::t("compare.col_result")}</th></tr></thead>
                                                <tbody>{rows}</tbody>
                                            </table>
                                        </div>
                                    </section>
                                }.into_any()
                            }
                        }
                    }}
                }.into_any()
            }}
        </div>
    }
}
