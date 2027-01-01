//! Synergies: from the operator's perspective, recurring teammates, enemy heroes faced,
//! ally heroes played alongside, and recurring opponents (foes).
//! Port of `web/src/pages/Synergies.tsx`.

use crate::loading::{LoadingBlock, Shape};
use leptos::prelude::*;
use serde_json::Value as J;
use storm_web_core::{
    i18n,
    players::{name_initials, pct, sort_synergies, wr_tone, Synergies as SynergyData, SynergySort},
    route::uri_component,
};

use crate::ui::{
    fetch_operator_stats_json, pill_class as pill, use_dim, Link, Portrait, SecHead, Tone,
};

#[derive(Clone, Debug)]
struct AllyHeroRow {
    hero: String,
    games: i64,
    wins: i64,
}

#[derive(Clone, Debug)]
struct FoeRow {
    toon: String,
    name: String,
    games: i64,
    wins: i64,
    top_hero: Option<String>,
}

#[derive(Clone)]
struct SynergyView {
    base: SynergyData,
    ally_heroes: Vec<AllyHeroRow>,
    foes: Vec<FoeRow>,
}

impl SynergyView {
    fn from_json(v: &J) -> SynergyView {
        let base = SynergyData::from_json(v);
        let ally_heroes = v
            // i18n-ignore
            .get("ally_heroes")
            .and_then(J::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        // i18n-ignore
                        let hero = item.get("hero")?.as_str()?.to_owned();
                        Some(AllyHeroRow {
                            hero,
                            // i18n-ignore
                            games: item.get("games").and_then(J::as_i64).unwrap_or(0),
                            // i18n-ignore
                            wins: item.get("wins").and_then(J::as_i64).unwrap_or(0),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let foes = v
            // i18n-ignore
            .get("foes")
            .and_then(J::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        // i18n-ignore
                        let toon = item.get("toon")?.as_str()?.to_owned();
                        let name = item
                            // i18n-ignore
                            .get("name")
                            .and_then(J::as_str)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&toon)
                            .to_owned();
                        Some(FoeRow {
                            toon,
                            name,
                            // i18n-ignore
                            games: item.get("games").and_then(J::as_i64).unwrap_or(0),
                            // i18n-ignore
                            wins: item.get("wins").and_then(J::as_i64).unwrap_or(0),
                            top_hero: item
                                // i18n-ignore
                                .get("top_hero")
                                .and_then(J::as_str)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        SynergyView {
            base,
            ally_heroes,
            foes,
        }
    }
}

#[component]
pub fn Synergies() -> impl IntoView {
    let dim = use_dim();
    let data = fetch_operator_stats_json(|| "/api/synergies".to_string(), SynergyView::from_json);
    let sort = RwSignal::new(SynergySort::WinRate);
    view! {
        <div class="ds-page">
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("nav.synergies")}</div>
                <h1 class="ds-title" style="cursor: default">{i18n::t("synergies.title")}</h1>
                <div class="ds-subtitle" style="cursor: default">{i18n::t("synergies.subtitle")}</div>
                <div class="ds-filterbar">
                    <span class="ds-label" style="margin: 0">{i18n::t("common.sort")}</span>
                    <span class=move || pill(sort.get() == SynergySort::WinRate) on:click=move |_| sort.set(SynergySort::WinRate)>{i18n::t("common.win_rate")}</span>
                    <span class=move || pill(sort.get() == SynergySort::Games) on:click=move |_| sort.set(SynergySort::Games)>{i18n::t("common.games")}</span>
                </div>
            </header>
            {move || match data.get() {
                None => view! { <LoadingBlock label=i18n::t("loading.statistics") shape=Shape::List /> }.into_any(),
                Some(Err(_)) => view! { <div class="ds-empty" style="margin-top: 20px">{i18n::t("error.db")}</div> }.into_any(),
                Some(Ok(d)) => {
                    let max_t = d.base.teammates.iter().map(|t| t.games).max().unwrap_or(1).max(1);
                    let max_e = d.base.enemies.iter().map(|e| e.games).max().unwrap_or(1).max(1);
                    let max_a = d.ally_heroes.iter().map(|a| a.games).max().unwrap_or(1).max(1);
                    let max_f = d.foes.iter().map(|f| f.games).max().unwrap_or(1).max(1);
                    let by = sort.get();
                    let teammates = sort_synergies(&d.base.teammates, by, |t| (t.games, t.wins));
                    let enemies = sort_synergies(&d.base.enemies, by, |e| (e.games, e.wins));
                    let ally_heroes = sort_synergies(&d.ally_heroes, by, |a| (a.games, a.wins));
                    let foes = sort_synergies(&d.foes, by, |f| (f.games, f.wins));
                    let recurring = d.base.teammates.len().to_string();
                    let no_teammates = d.base.teammates.is_empty();
                    let no_enemies = d.base.enemies.is_empty();
                    let no_allies = d.ally_heroes.is_empty();
                    let no_foes = d.foes.is_empty();
                    view! {
                        <div class="ds-grid2" style="margin-top: 10px">
                            <section class="ds-sec" style="margin-top: 30px">
                                <SecHead num=1 title=i18n::t("synergies.teammates") sub=i18n::t_args("synergies.recurring", &[("count", &recurring)]) />
                                <div class="ds-panel">
                                    <div class="ds-rows">
                                        {teammates.into_iter().map(|t| {
                                            let p = pct(t.wins, t.games);
                                            view! {
                                                <div class="ds-srow">
                                                    <span class="ds-initial">{name_initials(&t.name)}</span>
                                                    <span class="nm">{t.name.clone()}</span>
                                                    <i class="ds-bar"><b style=format!("width: {}%", ((t.games * 100) as f64 / max_t as f64).round())></b></i>
                                                    <span class=format!("wr {}", wr_tone(p))>{format!("{p}%")}</span>
                                                    <em>{format!("{}–{}", t.wins, t.games - t.wins)}</em>
                                                </div>
                                            }
                                        }).collect_view()}
                                        {no_teammates.then(|| view! { <div class="ds-empty-row">{i18n::t("synergies.no_teammates")}</div> })}
                                    </div>
                                </div>
                            </section>
                            <section class="ds-sec" style="margin-top: 30px">
                                <SecHead num=2 title=i18n::t("synergies.against_heroes") sub=i18n::t("synergies.against_sub") />
                                <div class="ds-panel">
                                    <div class="ds-rows">
                                        {enemies.into_iter().map(|e| {
                                            let p = pct(e.wins, e.games);
                                            view! {
                                                <Link to=format!("/hero/{}", uri_component(&e.hero)) class="ds-srow">
                                                    <Portrait hero=e.hero.clone() size=34 tone=if p < 45 { Tone::Red } else { Tone::Plain } />
                                                    <span class="nm">{dim.with(|d| d.label(&e.hero))}</span>
                                                    <i class="ds-bar"><b style=format!("width: {}%", ((e.games * 100) as f64 / max_e as f64).round())></b></i>
                                                    <span class=format!("wr {}", wr_tone(p))>{format!("{p}%")}</span>
                                                    <em>{format!("{}–{}", e.wins, e.games - e.wins)}</em>
                                                </Link>
                                            }
                                        }).collect_view()}
                                        {no_enemies.then(|| view! { <div class="ds-empty-row">{i18n::t("synergies.not_enough_data")}</div> })}
                                    </div>
                                </div>
                            </section>
                            <section class="ds-sec" style="margin-top: 30px">
                                <SecHead num=3 title=i18n::t("synergies.ally_heroes") sub=i18n::t("synergies.ally_heroes_sub") />
                                <div class="ds-panel">
                                    <div class="ds-rows">
                                        {ally_heroes.into_iter().map(|a| {
                                            let p = pct(a.wins, a.games);
                                            view! {
                                                <Link to=format!("/hero/{}", uri_component(&a.hero)) class="ds-srow">
                                                    <Portrait hero=a.hero.clone() size=34 tone=if p < 45 { Tone::Red } else { Tone::Plain } />
                                                    <span class="nm">{dim.with(|d| d.label(&a.hero))}</span>
                                                    <i class="ds-bar"><b style=format!("width: {}%", ((a.games * 100) as f64 / max_a as f64).round())></b></i>
                                                    <span class=format!("wr {}", wr_tone(p))>{format!("{p}%")}</span>
                                                    <em>{format!("{}–{}", a.wins, a.games - a.wins)}</em>
                                                </Link>
                                            }
                                        }).collect_view()}
                                        {no_allies.then(|| view! { <div class="ds-empty-row">{i18n::t("synergies.not_enough_data")}</div> })}
                                    </div>
                                </div>
                            </section>
                            <section class="ds-sec" style="margin-top: 30px">
                                <SecHead num=4 title=i18n::t("synergies.foes") sub=i18n::t("synergies.foes_sub") />
                                <div class="ds-panel">
                                    <div class="ds-rows">
                                        {foes.into_iter().map(|f| {
                                            let p = pct(f.wins, f.games);
                                            let hero_note = f.top_hero.as_deref().map(|h| dim.with(|d| d.label(h)));
                                            let label = match hero_note {
                                                // i18n-ignore
                                                Some(hn) if !hn.is_empty() => format!("{} · {hn}", f.name),
                                                _ => f.name.clone(),
                                            };
                                            view! {
                                                <Link to=format!("/player/{}", uri_component(&f.toon)) class="ds-srow">
                                                    {match f.top_hero {
                                                        Some(h) => view! { <Portrait hero=h size=34 tone=if p < 45 { Tone::Red } else { Tone::Plain } /> }.into_any(),
                                                        None => view! { <span class="ds-initial">{name_initials(&f.name)}</span> }.into_any(),
                                                    }}
                                                    <span class="nm">{label}</span>
                                                    <i class="ds-bar"><b style=format!("width: {}%", ((f.games * 100) as f64 / max_f as f64).round())></b></i>
                                                    <span class=format!("wr {}", wr_tone(p))>{format!("{p}%")}</span>
                                                    <em>{format!("{}–{}", f.wins, f.games - f.wins)}</em>
                                                </Link>
                                            }
                                        }).collect_view()}
                                        {no_foes.then(|| view! { <div class="ds-empty-row">{i18n::t("synergies.no_foes")}</div> })}
                                    </div>
                                </div>
                            </section>
                        </div>
                    }.into_any()
                }
            }}
        </div>
    }
}
