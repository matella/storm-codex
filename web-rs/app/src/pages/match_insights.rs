//! Match page sections of the local insights (spec `docs/specs/2026-11-17-local-insights-design.md`):
//! team fights (F3), the time window A → B (F4) and camps (F5). Data: `/api/matches/{id}/insights`.

use crate::loading::{LoadingBlock, Shape};
use std::collections::HashMap;

use leptos::prelude::*;
use leptos_router::{
    hooks::{use_location, use_navigate},
    NavigateOptions,
};
use storm_web_core::{
    i18n,
    insights::{camp_table, clock, parse_clock, short_num, MatchInsights},
    route::query_value,
};

use crate::ui::{fetch_opt_reference_json, JsonResource, Portrait, SecHead};

/// A player of the match, as the sections need it.
#[derive(Clone)]
pub struct Who {
    pub name: String,
    pub hero: String,
    pub team: u8,
}

fn team_name(my_team: Option<i64>, t: u8) -> String {
    match my_team {
        Some(m) if m == t as i64 => i18n::t("card.own_team"),
        Some(_) => i18n::t("insights.enemy_short"),
        None if t == 0 => i18n::t("side.blue"),
        None => i18n::t("side.red"),
    }
}

fn team_cls(t: u8) -> &'static str {
    if t == 0 {
        // i18n-ignore
        "ds-us"
    } else {
        // i18n-ignore
        "ds-them"
    }
}

#[component]
pub fn MatchInsightsSections(
    id: i64,
    my_team: Option<i64>,
    who: HashMap<String, Who>,
    first: u32,
    #[prop(optional)] base_insights: Option<JsonResource<MatchInsights>>,
) -> impl IntoView {
    let loc = use_location();
    let nav = StoredValue::new_local(use_navigate());
    let bound =
        move |k: &str| query_value(&loc.search.get(), k).and_then(|v| v.parse::<f64>().ok());
    // i18n-ignore
    let from = Signal::derive(move || bound("from"));
    // i18n-ignore
    let to = Signal::derive(move || bound("to"));
    let set_window = move |a: Option<f64>, b: Option<f64>| {
        let q = match (a, b) {
            // i18n-ignore
            (Some(a), Some(b)) => format!("?from={}&to={}", a.round(), b.round()),
            _ => String::new(),
        };
        let path = format!("/match/{id}{q}");
        nav.with_value(|n| {
            n(
                &path,
                NavigateOptions {
                    replace: true,
                    scroll: false,
                    ..Default::default()
                },
            )
        });
    };
    let windowed = fetch_opt_reference_json(
        move || match (from.get(), to.get()) {
            (Some(a), Some(b)) => Some(format!("/api/matches/{id}/insights?from={a}&to={b}")),
            _ => None,
        },
        MatchInsights::from_json,
    );
    let base = base_insights.unwrap_or_else(|| {
        fetch_opt_reference_json(
            move || match (from.get(), to.get()) {
                (Some(_), Some(_)) => None,
                _ => Some(format!("/api/matches/{id}/insights")),
            },
            MatchInsights::from_json,
        )
    });
    let a_txt = RwSignal::new(String::new());
    let b_txt = RwSignal::new(String::new());
    let clock_err = RwSignal::new(false);
    Effect::new(move |_| {
        a_txt.set(from.get().map(clock).unwrap_or_default());
        b_txt.set(to.get().map(clock).unwrap_or_default());
        clock_err.set(false);
    });
    let who = StoredValue::new(who);
    // order: the operator's team first, else blue first
    let order: [u8; 2] = if my_team == Some(1) { [1, 0] } else { [0, 1] };

    move || {
        let data = match (from.get(), to.get()) {
            (Some(_), Some(_)) => windowed,
            _ => base,
        };
        let d = match data.get() {
            None => return view! { <section class="ds-sec"><LoadingBlock label=i18n::t("loading.fights") shape=Shape::Chart /></section> }.into_any(),
            Some(Err(e)) => return view! {
                <section class="ds-sec"><div class="ds-empty">{i18n::t_args("insights.load_error", &[("error", e.as_str())])}
                    <button type="button" class="ds-pill" on:click=move |_| {
                        if from.get_untracked().is_some() || to.get_untracked().is_some() {
                            set_window(None, None);
                        } else {
                            data.refetch();
                        }
                    }>{if from.get().is_some() || to.get().is_some() { i18n::t("insights.reset_window") } else { i18n::t("first_replay.retry") }}</button></div></section>
            }.into_any(),
            Some(Ok(d)) => d,
        };
        let fights = d.fights.clone();
        let won = |t: u8| fights.iter().filter(|f| f.winner == Some(t)).count();
        let me = order[0];
        let me_name = team_name(my_team, me);
        let won_s = won(me).to_string();
        let total_s = fights.len().to_string();
        let isolated_s = d.isolated_deaths.len().to_string();
        let summary = i18n::t_args(
            "insights.fights_summary",
            &[
                ("team", me_name.as_str()),
                ("won", won_s.as_str()),
                ("total", total_s.as_str()),
                ("isolated", isolated_s.as_str()),
            ],
        );
        let fight_rows = fights.iter().map(|f| {
            let (a, b) = (f.start, f.end);
            let result = match f.winner {
                Some(t) => {
                    let tn = team_name(my_team, t);
                    view! { <span class=team_cls(t)>{i18n::t_args("insights.team_won", &[("team", tn.as_str())])}</span> }.into_any()
                }
                None => view! { <span>{i18n::t("match.level_even")}</span> }.into_any(),
            };
            let mut then = Vec::new();
            for t in order {
                let i = t as usize;
                let n = team_name(my_team, t);
                if f.structures_after[i] > 0 {
                    let c = f.structures_after[i];
                    let cs = c.to_string();
                    then.push(i18n::t_plural("insights.buildings_after", i64::from(c), &[("team", n.as_str()), ("count", cs.as_str())]));
                }
                if f.camps_after[i] > 0 {
                    let c = f.camps_after[i];
                    let cs = c.to_string();
                    then.push(i18n::t_plural("insights.camps_after", i64::from(c), &[("team", n.as_str()), ("count", cs.as_str())]));
                }
                if f.objectives_after[i] > 0 {
                    then.push(i18n::t_args("insights.objective_after", &[("team", n.as_str())]));
                }
            }
            let victims = f.deaths.iter().map(|x| {
                let h = x.victim_hero.clone();
                view! { <Portrait hero=h size=22 /> }
            }).collect_view();
            view! {
                <tr style="cursor: pointer" tabindex="0" role="button" aria-label=i18n::t("insights.show_fight_aria")
                    on:click=move |_| set_window(Some(a - 2.0), Some(b + 2.0))
                    // i18n-ignore
                    on:keydown=move |e| if e.key() == "Enter" || e.key() == " " { e.prevent_default(); set_window(Some(a - 2.0), Some(b + 2.0)) }>
                    <td class="ds-num">{format!("{}–{}", clock(a), clock(b))}</td>
                    <td class="ds-num">{f.lost[order[0] as usize]}</td>
                    <td class="ds-num">{f.lost[order[1] as usize]}</td>
                    <td>{victims}</td>
                    <td>{result}</td>
                    <td>{then.join(" · ")}</td>
                </tr>
            }
        }).collect_view();

        let window = d.window.clone().map(|w| {
            let mut ps: Vec<_> = w.players.clone();
            who.with_value(|m| ps.sort_by_key(|p| m.get(&p.toon).map_or(9, |x| if Some(x.team as i64) == my_team { 0 } else { 1 + x.team })));
            let player_rows = ps.into_iter().map(|p| {
                let x = who.with_value(|m| m.get(&p.toon).cloned());
                let (name, hero, team) = x.map_or((p.toon.clone(), String::new(), 0), |x| (x.name, x.hero, x.team));
                let tf = d.teamfight_totals.iter().find(|t| t.toon == p.toon).cloned();
                let f = |v: Option<f64>| v.map_or("—".into(), short_num);
                view! {
                    <tr>
                        <td><span class="ds-who" style="min-width: 0"><Portrait hero=hero.clone() size=24 /><span class=team_cls(team)>{name}</span></span></td>
                        <td class="ds-num">{p.takedowns}</td>
                        <td class="ds-num">{p.deaths}</td>
                        <td class="ds-num">{f(tf.as_ref().and_then(|t| t.hero_damage))}</td>
                        <td class="ds-num">{f(tf.as_ref().and_then(|t| t.damage_taken))}</td>
                        <td class="ds-num">{f(tf.as_ref().and_then(|t| t.healing))}</td>
                    </tr>
                }
            }).collect_view();
            let team_rows = order.map(|t| {
                let tw = w.teams[t as usize].clone();
                view! {
                    <tr>
                        <td class=team_cls(t)>{team_name(my_team, t)}</td>
                        <td class="ds-num">{format!("{} → {}", tw.level_from, tw.level_to)}</td>
                        <td class="ds-num">{tw.xp.map_or("—".into(), short_num)}</td>
                        <td class="ds-num">{tw.structures}</td>
                        <td class="ds-num">{tw.camps}</td>
                        <td class="ds-num">{tw.objectives}</td>
                    </tr>
                }
            }).collect_view();
            let xp_note = match (w.xp_from, w.xp_to) {
                (Some(a), Some(b)) => {
                    let fa = clock(a);
                    let fb = clock(b);
                    i18n::t_args("insights.xp_sampled", &[("from", fa.as_str()), ("to", fb.as_str())])
                }
                _ => i18n::t("insights.no_xp_samples"),
            };
            view! {
                <div class="ds-panel flush scroll">
                    <table class="ds-table">
                        <thead><tr><th>{i18n::t("insights.col_team")}</th><th>{i18n::t("insights.col_level")}</th><th>{i18n::t("insights.col_xp_gained")}</th><th>{i18n::t("insights.col_buildings")}</th><th>{i18n::t("insights.col_camps")}</th><th>{i18n::t("insights.col_objectives")}</th></tr></thead>
                        <tbody>{team_rows}</tbody>
                    </table>
                </div>
                <div class="ds-panel flush scroll" style="margin-top: 12px">
                    <table class="ds-table">
                        <thead><tr><th>{i18n::t("nav.player")}</th><th>{i18n::t("stat.takedowns")}</th><th>{i18n::t("stat.deaths")}</th>
                            <th title=i18n::t("insights.whole_game_title")>{i18n::t("insights.col_tf_dmg")}</th><th title=i18n::t("insights.whole_game_title")>{i18n::t("insights.col_tf_taken")}</th><th title=i18n::t("insights.whole_game_title")>{i18n::t("insights.col_tf_heal")}</th></tr></thead>
                        <tbody>{player_rows}</tbody>
                    </table>
                </div>
                <div class="ds-subtitle" style="cursor: default; margin-top: 8px">{xp_note}{i18n::t("insights.whole_game_note")}</div>
            }
        });

        let camps = camp_table(&d.camps);
        let camp_rows = camps.into_iter().filter(|(_, c)| c[0] + c[1] > 0).map(|(label, c)| view! {
            <tr><td>{label}</td><td class="ds-num">{c[order[0] as usize]}</td><td class="ds-num">{c[order[1] as usize]}</td></tr>
        }).collect_view();
        let n_camps = d.camps.len();
        let n_camps_s = n_camps.to_string();
        let camp_sub = i18n::t_plural(
            "insights.camps_sub",
            n_camps as i64,
            &[("count", n_camps_s.as_str())],
        );
        let t0_name = team_name(my_team, order[0]);
        let t1_name = team_name(my_team, order[1]);

        view! {
            <section class="ds-sec" id="sec-fights">
                <SecHead num=first title=i18n::t("insights.fights_title") sub=summary />
                {if fights.is_empty() {
                    view! { <div class="ds-empty">{i18n::t("insights.no_fights")}</div> }.into_any()
                } else {
                    view! {
                        <div class="ds-panel flush scroll">
                            <table class="ds-table">
                                <thead><tr><th>{i18n::t("compare.col_when")}</th><th class=team_cls(order[0])>{i18n::t_args("insights.col_team_lost", &[("team", t0_name.as_str())])}</th><th class=team_cls(order[1])>{i18n::t_args("insights.col_team_lost", &[("team", t1_name.as_str())])}</th><th>{i18n::t("stat.deaths")}</th><th>{i18n::t("compare.col_result")}</th><th>{i18n::t("insights.col_within_30s")}</th></tr></thead>
                                <tbody>{fight_rows}</tbody>
                            </table>
                        </div>
                    }.into_any()
                }}
            </section>
            <section class="ds-sec" id="sec-window">
                <SecHead num=first + 1 title=i18n::t("insights.window_title") sub=i18n::t("insights.window_sub") />
                <div class="ds-filterbar">
                    <label>{i18n::t("filter.from")}<input class="ds-input" style="width: 70px" placeholder=i18n::t("insights.clock_placeholder") prop:value=move || a_txt.get() on:input=move |e| { a_txt.set(event_target_value(&e)); clock_err.set(false); } /></label>
                    <label>{i18n::t("filter.to")}<input class="ds-input" style="width: 70px" placeholder=i18n::t("insights.clock_placeholder") prop:value=move || b_txt.get() on:input=move |e| { b_txt.set(event_target_value(&e)); clock_err.set(false); } /></label>
                    <button type="button" class="ds-pill" on:click=move |_| {
                        if let (Some(a), Some(b)) = (parse_clock(&a_txt.get_untracked()), parse_clock(&b_txt.get_untracked())) {
                            clock_err.set(false);
                            set_window(Some(a), Some(b));
                        } else {
                            clock_err.set(true);
                        }
                    }>{i18n::t("insights.show_button")}</button>
                    <Show when=move || from.get().is_some()>
                        <button type="button" class="ds-pill" on:click=move |_| set_window(None, None)>{i18n::t("insights.clear_button")}</button>
                    </Show>
                    <Show when=move || clock_err.get()>
                        <span class="sa-err" role="alert">{i18n::t("insights.clock_placeholder")}</span>
                    </Show>
                </div>
                {match window {
                    Some(w) => w.into_any(),
                    None => view! { <div class="ds-empty">{i18n::t("insights.no_window")}</div> }.into_any(),
                }}
            </section>
            <section class="ds-sec" id="sec-camps">
                <SecHead num=first + 2 title=i18n::t("insights.col_camps") sub=camp_sub />
                {if n_camps == 0 {
                    view! { <div class="ds-empty">{i18n::t("insights.no_camps")}</div> }.into_any()
                } else {
                    view! {
                        <div class="ds-panel flush scroll">
                            <table class="ds-table">
                                <thead><tr><th>{i18n::t("insights.col_why")}</th><th class=team_cls(order[0])>{t0_name}</th><th class=team_cls(order[1])>{t1_name}</th></tr></thead>
                                <tbody>{camp_rows}</tbody>
                            </table>
                        </div>
                    }.into_any()
                }}
            </section>
        }.into_any()
    }
}
