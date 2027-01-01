//! Trends: one HotS build is one patch: how the operator did on it, how much was played, blue-side win rate,
//! game length, Storm League rank progression chart, and party/stack size win rates.
//! Port of `web/src/pages/Trends.tsx`.

use crate::loading::{LoadingBlock, Shape};
use leptos::prelude::*;
use storm_web_core::{
    aggregates::{bar_class, tone},
    i18n, net,
    players::{party_size_label, pct},
    session::{fmt_dur, to_fixed1},
    trends::{
        bar_height, best_patch, chrono, mine, rank_chart_geometry, PartyStats, RankHistory, Trend,
    },
};

use crate::ui::{fetch_operator_stats_json, pill_class, use_dim, use_maps, SecHead};

#[component]
fn RankHistorySection() -> impl IntoView {
    let dim = use_dim();
    let map_labels = use_maps();
    let data =
        fetch_operator_stats_json(|| "/api/rank/history".to_string(), RankHistory::from_json);
    view! {
        <section class="ds-sec">
            <SecHead num=3 title=i18n::t("trends.rank_title") sub=i18n::t("trends.rank_sub") />
            {move || match data.get() {
                None => view! { <LoadingBlock label=i18n::t("loading.statistics") shape=Shape::Chart /> }.into_any(),
                Some(Err(_)) => view! { <div class="ds-empty">{i18n::t("error.db")}</div> }.into_any(),
                Some(Ok(hist)) => {
                    let Some(chart) = rank_chart_geometry(&hist.entries, 720.0, 220.0, 58.0, 20.0, 22.0) else {
                        return view! { <div class="ds-empty">{i18n::t("trends.rank_empty")}</div> }.into_any();
                    };
                    let latest = chart.points.last().map(|p| p.entry.clone()).unwrap_or_default();
                    let latest_rank = latest.rank_name.clone().unwrap_or_else(|| "—".into());
                    let latest_pts = latest.total_points.map(|p| {
                        let p_s = p.to_string();
                        i18n::t_args("trends.rank_points_unit", &[("pts", &p_s)])
                    }).unwrap_or_else(|| "—".into());
                    let last_delta = latest.points_delta.map(|d| {
                        if d > 0 {
                            // i18n-ignore
                            format!("+{d}")
                        } else {
                            d.to_string()
                        }
                    }).unwrap_or_else(|| "—".into());
                    let delta_cls = match latest.points_delta {
                        // i18n-ignore
                        Some(d) if d > 0 => "wr hot",
                        // i18n-ignore
                        Some(d) if d < 0 => "wr cold",
                        _ => "",
                    };
                    let readings_n = chart.points.len();
                    let y_top = 22.0_f64;
                    let y_mid = 110.0_f64;
                    let y_bot = 198.0_f64;
                    // i18n-ignore
                    let anchor_end = "end";
                    // i18n-ignore
                    let cap_round = "round";
                    // i18n-ignore
                    let accent = "var(--accent)";
                    view! {
                        <div class="ds-panel" style="margin-bottom: 12px">
                            <div class="ds-statline">
                                <div class="ds-stat"><span class="ds-label">{i18n::t("trends.rank_current")}</span><strong>{latest_rank}</strong></div>
                                <div class="ds-stat"><span class="ds-label">{i18n::t("trends.rank_points")}</span><strong>{latest_pts}</strong></div>
                                <div class="ds-stat"><span class="ds-label">{i18n::t("trends.rank_last_delta")}</span><strong class=delta_cls>{last_delta}</strong></div>
                                <div class="ds-stat"><span class="ds-label">{i18n::t("trends.rank_readings")}</span><strong>{readings_n}</strong></div>
                            </div>
                        </div>
                        <div class="ds-panel">
                            <svg class="ds-rank-svg" viewBox="0 0 720 220" width="100%" height="220" role="img" aria-label=i18n::t("trends.rank_aria")>
                                <line x1="58" y1=y_top x2="700" y2=y_top stroke="currentColor" stroke-opacity="0.12" stroke-dasharray="4 4"></line>
                                <line x1="58" y1=y_mid x2="700" y2=y_mid stroke="currentColor" stroke-opacity="0.18" stroke-dasharray="4 4"></line>
                                <line x1="58" y1=y_bot x2="700" y2=y_bot stroke="currentColor" stroke-opacity="0.12" stroke-dasharray="4 4"></line>
                                <text x="50" y=y_top + 4.0 text-anchor=anchor_end font-size="11" fill="currentColor" fill-opacity="0.6">{chart.max_pts}</text>
                                <text x="50" y=y_mid + 4.0 text-anchor=anchor_end font-size="11" fill="currentColor" fill-opacity="0.6">{chart.mid_pts}</text>
                                <text x="50" y=y_bot + 4.0 text-anchor=anchor_end font-size="11" fill="currentColor" fill-opacity="0.6">{chart.min_pts}</text>
                                <polyline points=chart.polyline fill="none" stroke=accent stroke-width="2.5" stroke-linejoin=cap_round stroke-linecap=cap_round></polyline>
                                {chart.points.into_iter().map(|pt| {
                                    let e = pt.entry;
                                    let fill = match e.win {
                                        // i18n-ignore
                                        Some(true) => "var(--win)",
                                        // i18n-ignore
                                        Some(false) => "var(--loss-soft)",
                                        None => accent,
                                    };
                                    let when = net::fmt_date_short(e.played_at.as_deref().or(Some(e.read_at.as_str())));
                                    let rank = e.rank_name.unwrap_or_default();
                                    let pts = e.total_points.map(|v| {
                                        let s = v.to_string();
                                        i18n::t_args("trends.rank_points_unit", &[("pts", &s)])
                                    }).unwrap_or_default();
                                    let delta = e.points_delta.map(|d| {
                                        if d > 0 {
                                            // i18n-ignore
                                            format!(" (+{d})")
                                        } else {
                                            format!(" ({d})")
                                        }
                                    }).unwrap_or_default();
                                    let map = e.map.as_deref().map(|m| map_labels.with(|ml| ml.label(m))).unwrap_or_default();
                                    let hero = e.hero.as_deref().map(|h| dim.with(|dm| dm.label(h))).unwrap_or_default();
                                    let mut parts = vec![when];
                                    if !rank.is_empty() { parts.push(rank); }
                                    if !pts.is_empty() { parts.push(format!("{pts}{delta}")); }
                                    if !map.is_empty() { parts.push(map); }
                                    if !hero.is_empty() { parts.push(hero); }
                                    let tip = parts.join(" · ");
                                    view! {
                                        <circle cx=pt.x cy=pt.y r="4.5" fill=fill stroke="var(--bg)" stroke-width="1.5">
                                            <title>{tip}</title>
                                        </circle>
                                    }
                                }).collect_view()}
                            </svg>
                        </div>
                    }.into_any()
                }
            }}
        </section>
    }
}

#[component]
fn PartyStatsSection() -> impl IntoView {
    let mine_only = RwSignal::new(false);
    let data = fetch_operator_stats_json(
        move || {
            if mine_only.get() {
                "/api/party-stats?mine=true".to_string()
            } else {
                "/api/party-stats".to_string()
            }
        },
        PartyStats::from_json,
    );
    view! {
        <section class="ds-sec">
            <SecHead num=4 title=i18n::t("trends.party_title")>
                <span style="display: inline-flex; gap: 6px; align-items: center">
                    <button type="button" class=move || pill_class(!mine_only.get()) on:click=move |_| mine_only.set(false)>{i18n::t("trends.party_all")}</button>
                    <button type="button" class=move || pill_class(mine_only.get()) on:click=move |_| mine_only.set(true)>{i18n::t("filter.mine_only")}</button>
                </span>
            </SecHead>
            <div class="ds-panel flush scroll">
                {move || match data.get() {
                    None => view! { <LoadingBlock label=i18n::t("loading.statistics") shape=Shape::Cards /> }.into_any(),
                    Some(Err(_)) => view! { <div class="ds-empty">{i18n::t("error.db")}</div> }.into_any(),
                    Some(Ok(ps)) if ps.party_sizes.is_empty() => {
                        view! { <div class="ds-empty">{i18n::t("trends.party_empty")}</div> }.into_any()
                    }
                    Some(Ok(ps)) => view! {
                        <table class="ds-table">
                            <thead>
                                <tr>
                                    <th>{i18n::t("player.col_stack")}</th>
                                    <th>{i18n::t("common.games")}</th>
                                    <th>{i18n::t("player.col_record")}</th>
                                    <th>{i18n::t("common.win_rate")}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {ps.party_sizes.into_iter().map(|row| {
                                    let p = row.win_rate.round() as i64;
                                    view! {
                                        <tr>
                                            <td>{party_size_label(row.party_size)}</td>
                                            <td class="ds-num">{row.games}</td>
                                            <td class="ds-num">{format!("{}–{}", row.wins, row.games.saturating_sub(row.wins))}</td>
                                            <td>
                                                <div class="ds-cell">
                                                    <span class=format!("wr {}", tone(p))>{format!("{}%", to_fixed1(row.win_rate))}</span>
                                                    <i class=bar_class(tone(p))><b style=format!("width: {p}%")></b></i>
                                                </div>
                                            </td>
                                        </tr>
                                    }
                                }).collect_view()}
                            </tbody>
                        </table>
                    }.into_any(),
                }}
            </div>
        </section>
    }
}

#[component]
pub fn Trends() -> impl IntoView {
    let data = fetch_operator_stats_json(|| "/api/trends".to_string(), Trend::list_from_json);
    view! {
        <div class="ds-page">
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("nav.trends")}</div>
                <h1 class="ds-title" style="cursor: default">{i18n::t("trends.title")}</h1>
                <div class="ds-subtitle" style="cursor: default">{i18n::t("trends.subtitle")}</div>
                {move || data.get().and_then(Result::ok).map(|d| {
                    let best = best_patch(&d).map(|b| view! {
                        <div class="ds-stat"><span class="ds-label">{i18n::t("trends.best_patch")}</span><strong>{b.build}</strong>
                            <small>{format!("{}/{} · {}%", b.my_wins, b.my_games, pct(b.my_wins, b.my_games))}</small></div>
                    });
                    let mine_count = mine(&d).len().to_string();
                    view! {
                        <div class="ds-statline">
                            <div class="ds-stat"><span class="ds-label">{i18n::t("trends.patches")}</span><strong>{d.len()}</strong><small>{i18n::t_args("trends.with_your_games", &[("count", &mine_count)])}</small></div>
                            {best}
                        </div>
                    }
                })}
            </header>

            {move || match data.get() {
                None => view! { <LoadingBlock label=i18n::t("loading.statistics") shape=Shape::Chart /> }.into_any(),
                Some(Err(_)) => view! { <div class="ds-empty" style="margin-top: 20px">{i18n::t("error.db")}</div> }.into_any(),
                Some(Ok(d)) if d.is_empty() => view! { <div class="ds-empty" style="margin-top: 20px">{i18n::t("common.no_data")}</div> }.into_any(),
                Some(Ok(d)) => {
                    let chart = chrono(&d);
                    let chart_count = chart.len().to_string();
                    let sub = i18n::t_args("trends.chart_sub", &[("count", &chart_count)]);
                    let cols = chart.iter().map(|t| {
                        let p = pct(t.my_wins, t.my_games);
                        let title = format!("{} · {}", t.build, if t.my_games > 0 { format!("{}/{} ({p}%)", t.my_wins, t.my_games) } else { i18n::t("trends.no_game_of_yours") });
                        // i18n-ignore
                        let bar = format!("bar {}", if t.my_games > 0 { tone(p) } else { "none" });
                        view! {
                            <div class="col" title=title>
                                <span class="v">{if t.my_games > 0 { format!("{p}%") } else { String::new() }}</span>
                                <div class=bar style=format!("height: {}", bar_height(t.my_games, p))></div>
                            </div>
                        }
                    }).collect_view();
                    let axis = chart.iter().map(|t| view! { <span title=net::fmt_date_short(t.first_seen.as_deref())>{t.build}</span> }).collect_view();
                    let rows = d.iter().map(|t| {
                        let p = pct(t.my_wins, t.my_games);
                        let (first, last) = (net::fmt_date_short(t.first_seen.as_deref()), net::fmt_date_short(t.last_seen.as_deref()));
                        // i18n-ignore
                        let played = if first == last { last } else { format!("{first} – {last}") };
                        let you = if t.my_games > 0 {
                            view! { <><span style="color: var(--win)">{t.my_wins}</span>"–"<span style="color: var(--loss-soft)">{t.my_games - t.my_wins}</span></> }.into_any()
                        } else {
                            "—".into_any()
                        };
                        let rate = if t.my_games > 0 {
                            view! { <div class="ds-cell"><span>{format!("{p}%")}</span><i class=format!("ds-bar {}", bar_class(tone(p)))><b style=format!("width: {p}%")></b></i></div> }.into_any()
                        } else {
                            view! { <span class="ds-num">"—"</span> }.into_any()
                        };
                        view! {
                            <tr>
                                <td class="ds-num" style="color: var(--text)">{t.build}</td>
                                <td class="ds-num">{played}</td>
                                <td class="ds-num">{you}</td>
                                <td>{rate}</td>
                                <td class="ds-num">{t.games}</td>
                                <td class="ds-num ds-us">{format!("{}%", pct(t.blue_wins, t.games))}</td>
                                <td class="ds-num">{fmt_dur(t.avg_length)}</td>
                            </tr>
                        }
                    }).collect_view();
                    view! {
                        <section class="ds-sec">
                            <SecHead num=1 title=i18n::t("trends.your_win_rate") sub=sub />
                            <div class="ds-panel">
                                <div class="ds-trend">
                                    <div class="mid"></div>
                                    {cols}
                                </div>
                                <div class="ds-trend-x">{axis}</div>
                            </div>
                        </section>
                        <section class="ds-sec">
                            <SecHead num=2 title=i18n::t("trends.detail") />
                            <div class="ds-panel flush scroll">
                                <table class="ds-table">
                                    <thead><tr><th>{i18n::t("trends.col_patch")}</th><th>{i18n::t("trends.col_played")}</th><th>{i18n::t("trends.col_you")}</th><th>{i18n::t("trends.col_your_win")}</th><th>{i18n::t("common.games")}</th><th>{i18n::t("trends.col_blue_win")}</th><th>{i18n::t("trends.col_avg_length")}</th></tr></thead>
                                    <tbody>{rows}</tbody>
                                </table>
                            </div>
                        </section>
                    }.into_any()
                }
            }}

            <RankHistorySection />
            <PartyStatsSection />
        </div>
    }
}
