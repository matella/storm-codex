//! Trends: one HotS build is one patch: how the operator did on it, how much was played, blue-side win rate and
//! game length. Port of `web/src/pages/Trends.tsx`.

use crate::loading::{LoadingBlock, Shape};
use leptos::prelude::*;
use storm_web_core::{
    aggregates::{bar_class, tone},
    i18n, net,
    players::pct,
    session::fmt_dur,
    trends::{bar_height, best_patch, chrono, mine, Trend},
};

use crate::ui::{fetch_operator_stats, SecHead};

#[component]
pub fn Trends() -> impl IntoView {
    let data = fetch_operator_stats::<Vec<Trend>>(|| "/api/trends".to_string());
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
        </div>
    }
}
