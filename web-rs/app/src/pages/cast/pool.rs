//! Map pool of the series: ban / pick / decider / reset per map, game start, winner. Port of `PoolPanel.tsx`.

use leptos::prelude::*;
use storm_web_core::{
    castctl::{can_change_winner, can_remove_game, can_set_winner},
    i18n::{self, t_key, Key},
    logic::{map_card_view, map_image, startable_maps},
    model::{CastSeries, MapStatus, Side},
    net,
};

use super::api::{self, Runner};
use crate::ui::use_maps;

/// `(label, status, by, tone)`
const MARKS: [(Key, &str, Option<Side>, &str); 6] = [
    // i18n-ignore
    (t_key("cast.ban_blue"), "banned", Some(Side::Blue), "blue"),
    // i18n-ignore
    (t_key("cast.ban_red"), "banned", Some(Side::Red), "red"),
    // i18n-ignore
    (t_key("cast.pick_blue"), "picked", Some(Side::Blue), "blue"),
    // i18n-ignore
    (t_key("cast.pick_red"), "picked", Some(Side::Red), "red"),
    // i18n-ignore
    (t_key("cast.decider"), "decider", None, "gold"),
    // i18n-ignore
    (t_key("cast.reset"), "available", None, ""),
];

fn status_id(s: MapStatus) -> &'static str {
    match s {
        // i18n-ignore
        MapStatus::Available => "available",
        // i18n-ignore
        MapStatus::Banned => "banned",
        // i18n-ignore
        MapStatus::Picked => "picked",
        // i18n-ignore
        MapStatus::Decider => "decider",
    }
}

#[component]
pub fn PoolPanel(s: Memo<CastSeries>, run: Runner) -> impl IntoView {
    let map_labels = use_maps();
    let pick = RwSignal::new(String::new());
    let startable = Memo::new(move |_| {
        s.with(|x| {
            startable_maps(x)
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
    });
    let chosen = move || {
        let p = pick.get();
        let st = startable.get();
        if st.contains(&p) {
            p
        } else {
            st.first().cloned().unwrap_or_default()
        }
    };
    let names =
        Memo::new(move |_| s.with(|x| x.pool.iter().map(|m| m.name.clone()).collect::<Vec<_>>()));
    let nums = Memo::new(move |_| s.with(|x| x.games.iter().map(|g| g.number).collect::<Vec<_>>()));
    view! {
        <section class="cr-box cr-pool">
            <div class="cr-k">{i18n::t("nav.maps")}</div>
            {move || names.with(Vec::is_empty).then(|| view! { <div class="cr-note">{i18n::t("cast.empty_pool")}</div> })}
            <div class="cr-mapgrid">
                {move || names.get().into_iter().map(|name| {
                    let pm = {
                        let name = name.clone();
                        move || s.with(|x| x.pool.iter().find(|m| m.name == name).cloned())
                    };
                    let view_of = {
                        let pm = pm.clone();
                        move || {
                            let x = s.get();
                            let next = startable_maps(&x).first().map(|m| m.to_string());
                            let blue = i18n::t("side.blue");
                            let red = i18n::t("side.red");
                            pm().map(|m| map_card_view(&m, &x.games, next.as_deref(), (blue.as_str(), red.as_str())))
                        }
                    };
                    let played = {
                        let name = name.clone();
                        move || s.with(|x| x.games.iter().any(|g| g.map == name))
                    };
                    let (v1, v2) = (view_of.clone(), view_of);
                    let img = map_image(&name);
                    let n2 = name.clone();
                    let name_h = name.clone();
                    view! {
                        <div class=move || { let v = v1(); format!("cr-map {}{}", v.as_ref().map(|v| v.tone.class()).unwrap_or(""), if v.is_some_and(|v| v.struck) { " struck" } else { "" }) }>
                            <div class="cr-map-art" style=format!("background-image: url({img})")></div>
                            <div class="cr-map-h"><b>{move || map_labels.with(|ml| ml.label(&name_h))}</b><em>{move || v2().map(|v| v.label).unwrap_or_default()}</em></div>
                            <div class="cr-map-btns">
                                {MARKS.iter().map(|(label, status, by, tone)| {
                                    let (label, status, by, tone) = (*label, *status, *by, *tone);
                                    let (pm, n3, n_aria, played) = (pm.clone(), n2.clone(), n2.clone(), played.clone());
                                    let active = std::sync::Arc::new(move || pm().is_some_and(|m| status_id(m.status) == status && m.by == by));
                                    let (active_c, active_p) = (active.clone(), active);
                                    let lbl = i18n::tk(label);
                                    let lbl_aria = lbl.clone();
                                    view! {
                                        <button type="button" class=move || format!("ds-btn small {tone}{}", if active_c() { " on" } else { "" })
                                            aria-label=move || format!("{} {}", lbl_aria, map_labels.with(|ml| ml.label(&n_aria)))
                                            // i18n-ignore
                                            aria-pressed=move || (status != "available").then(|| active_p().to_string())
                                            disabled=played
                                            on:click=move |_| { let n = n3.clone(); run.run(async move { api::mark_map(&n, status, by).await }) }>{lbl}</button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>
                    }
                }).collect_view()}
            </div>
            <div class="cr-start">
                <select class="ds-input" aria-label=i18n::t("cast.map_to_start_aria") disabled=move || startable.with(Vec::is_empty)
                    prop:value=chosen
                    on:change=move |e| pick.set(event_target_value(&e))>
                    {move || startable.with(Vec::is_empty).then(|| view! { <option value="">{i18n::t("cast.no_map_left")}</option> })}
                    {move || startable.get().into_iter().map(|n| {
                        let label = map_labels.with(|ml| ml.label(&n));
                        let (v, n2) = (n.clone(), n);
                        view! { <option value=v selected=move || chosen() == n2>{label}</option> }
                    }).collect_view()}
                </select>
                <button type="button" class="ds-btn primary" disabled=move || chosen().is_empty()
                    on:click=move |_| { let m = chosen(); run.run(async move { api::start_game(&m).await }) }>{i18n::t("cast.start_game")}</button>
            </div>
            {move || (!nums.with(Vec::is_empty)).then(|| view! {
                <div class="cr-games">
                    {move || nums.get().into_iter().map(|num| {
                        let game = move || s.with(|x| x.games.iter().find(|g| g.number == num).cloned());
                        view! { {move || game().map(|g| {
                            let w = g.winner;
                            let num_s = num.to_string();
                            let game_lbl = i18n::t_args("cast.game_title", &[("num", num_s.as_str())]);
                            view! {
                                <div class="cr-game">
                                    <span class="cr-gn">{game_lbl}</span>
                                    <span class="cr-gm">{map_labels.with(|ml| ml.label(&g.map))}</span>
                                    {match w {
                                        Some(side) => {
                                            let (cls, text, other) = if side == Side::Blue {
                                                // i18n-ignore
                                                ("blue", i18n::t("cast.blue_won"), Side::Red)
                                            } else {
                                                // i18n-ignore
                                                ("red", i18n::t("cast.red_won"), Side::Blue)
                                            };
                                            let other_name = if other == Side::Blue { i18n::t("side.blue") } else { i18n::t("side.red") };
                                            let change_aria = i18n::t_args("cast.change_winner_aria", &[("num", num_s.as_str()), ("other", other_name.as_str())]);
                                            view! {
                                                <span class=format!("cr-win tone-{cls}")>{text}</span>
                                                {move || s.with(|x| can_change_winner(x, num)).then({
                                                    let change_aria = change_aria.clone();
                                                    move || view! {
                                                        <button type="button" class="ds-btn small" aria-label=change_aria.clone()
                                                            title=i18n::t("cast.change_winner_title")
                                                            on:click=move |_| run.run(api::winner(num, other))>{i18n::t("cast.change_winner")}</button>
                                                    }
                                                })}
                                            }.into_any()
                                        }
                                        None => [Side::Blue, Side::Red].into_iter().map(|side| {
                                            let (cls, text) = if side == Side::Blue {
                                                // i18n-ignore
                                                ("blue", i18n::t("side.blue"))
                                            } else {
                                                // i18n-ignore
                                                ("red", i18n::t("side.red"))
                                            };
                                            let won_aria = i18n::t_args("cast.game_side_won_aria", &[("num", num_s.as_str()), ("side", text.as_str())]);
                                            let won_lbl = i18n::t_args("cast.side_won", &[("side", text.as_str())]);
                                            view! {
                                                <button type="button" class=format!("ds-btn small {cls}") aria-label=won_aria
                                                    disabled=move || !s.with(|x| can_set_winner(x, num))
                                                    on:click=move |_| run.run(api::winner(num, side))>{won_lbl}</button>
                                            }
                                        }).collect_view().into_any(),
                                    }}
                                    {let map = g.map.clone(); move || s.with(|x| can_remove_game(x, num)).then({
                                        let map = map.clone();
                                        let num_s = num.to_string();
                                        let rm_aria = i18n::t_args("cast.remove_game_aria", &[("num", num_s.as_str())]);
                                        move || view! {
                                            <button type="button" class="ds-btn small" aria-label=rm_aria.clone()
                                                title=i18n::t("cast.remove_game_title")
                                                on:click={
                                                    let map = map.clone();
                                                    let num_s = num_s.clone();
                                                    move |_| {
                                                        let map_lbl = map_labels.with_untracked(|ml| ml.label(&map));
                                                        let prompt = i18n::t_args("cast.remove_game_confirm", &[("num", num_s.as_str()), ("map", map_lbl.as_str())]);
                                                        if net::confirm(&prompt) { run.run(api::remove_game(num)) }
                                                    }
                                                }>{i18n::t("cast.remove_game")}</button>
                                        }
                                    })}
                                </div>
                            }
                        })} }
                    }).collect_view()}
                </div>
            })}
        </section>
    }
}
