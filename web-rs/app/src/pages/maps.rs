//! Maps: one tile per map (its art), your record, win rate, blue side, average length.
//! Port of `web/src/pages/Maps.tsx`.

use crate::loading::{LoadingBlock, Shape};
use leptos::prelude::*;
use storm_web_core::{
    aggregates::{
        bar_class, has_map_art, map_pct, map_rate, minimap_image, tone, AggFilter, MapStat,
    },
    castctl::CAST_MAPS,
    i18n,
    maps::{death_cluster_radius, deaths_query, heatmap_map_options, MapDeaths},
    matchdetail::{fmt_clock, project_death_point},
    net,
    route::uri_component,
    session::fmt_dur,
};

use crate::ui::{
    fetch_operator_stats_json, map_art, operator_stats_url, pill_class, use_dim, use_maps,
    AggFilterBar, Link, SecHead,
};

/// How often getting there first won the game (spec `docs/specs/2026-11-17-local-insights-design.md`, F2).
#[component]
fn EarlyLeadsBlock(filter: RwSignal<AggFilter>) -> impl IntoView {
    use storm_web_core::insights::{pct, EarlyLeads};
    let map_labels = use_maps();
    let data = fetch_operator_stats_json(
        move || format!("/api/maps/early-leads?{}", net::agg_params(&filter.get())),
        EarlyLeads::from_json,
    );
    move || {
        let d = match data.get()? {
            Ok(d) => d,
            Err(e) => return Some(view! { <section class="ds-sec"><div class="ds-empty">{i18n::t_args("maps.early_leads_error", &[("error", &e)])}</div></section> }.into_any()),
        };
        if d.games == 0 {
            return Some(view! { <section class="ds-sec"><div class="ds-empty">{i18n::t("maps.early_leads_empty")}</div></section> }.into_any());
        }
        let keys: Vec<(String, String)> = d
            .leads
            .iter()
            .map(|l| (l.key.clone(), l.label.clone()))
            .collect();
        let rows = d.leads.iter().map(|l| {
            let p = pct(l.wins, l.games);
            let mine = (l.my_games > 0).then(|| format!("{}% ({}–{})", pct(l.my_wins, l.my_games), l.my_wins, l.my_games - l.my_wins));
            let lead_lower = l.label.to_lowercase();
            view! {
                <tr>
                    <td>{i18n::t_args("maps.early_leads_team_got", &[("lead", &lead_lower)])}</td>
                    <td class="ds-num">{l.games}</td>
                    <td class=format!("ds-num wr {}", tone(p as i64))><b>{format!("{p}%")}</b></td>
                    <td class="ds-num">{mine.unwrap_or_else(|| "—".into())}</td>
                </tr>
            }
        }).collect_view();
        let map_rows = d.maps.iter().map(|m| {
            let cells = keys.iter().map(|(k, _)| {
                match m.leads.iter().find(|l| &l.key == k) {
                    Some(l) => { let p = pct(l.wins, l.games); view! { <td class=format!("ds-num wr {}", tone(p as i64))>{format!("{p}%")}</td> }.into_any() }
                    None => view! { <td class="ds-num">"—"</td> }.into_any(),
                }
            }).collect_view();
            view! { <tr><td>{map_labels.with(|ml| ml.label(&m.map))}</td><td class="ds-num">{m.games}</td>{cells}</tr> }
        }).collect_view();
        let heads = keys
            .iter()
            .map(|(_, l)| view! { <th>{l.clone()}</th> })
            .collect_view();
        let games_count = d.games.to_string();
        Some(view! {
            <section class="ds-sec">
                <SecHead num=1 title=i18n::t("maps.early_leads_title") sub=i18n::t_args("maps.early_leads_sub", &[("count", &games_count)]) />
                <div class="ds-panel flush scroll">
                    <table class="ds-table">
                        <thead><tr><th>{i18n::t("maps.col_lead")}</th><th>{i18n::t("common.games")}</th><th>{i18n::t("maps.col_won")}</th><th>{i18n::t("maps.col_your_team")}</th></tr></thead>
                        <tbody>{rows}</tbody>
                    </table>
                </div>
                <div class="ds-panel flush scroll" style="margin-top: 12px">
                    <table class="ds-table">
                        <thead><tr><th>{i18n::t("maps.col_map")}</th><th>{i18n::t("common.games")}</th>{heads}</tr></thead>
                        <tbody>{map_rows}</tbody>
                    </table>
                </div>
            </section>
        }.into_any())
    }
}

#[component]
fn DeathHeatmapBlock(
    filter: RwSignal<AggFilter>,
    played_maps: Memo<Option<Vec<String>>>,
    n: u32,
) -> impl IntoView {
    let dim = use_dim();
    let map_labels = use_maps();
    let selected_map = RwSignal::new(String::new());
    let hero = RwSignal::new(String::new());
    let mine = RwSignal::new(false);

    let map_options = Memo::new(move |_| match played_maps.get() {
        None => Vec::new(),
        Some(pm) => heatmap_map_options(&pm, &CAST_MAPS),
    });
    let active_map = Memo::new(move |_| {
        let cur = selected_map.get();
        if !cur.is_empty() {
            return Some(cur);
        }
        played_maps.get()?;
        map_options.with(|opts| {
            Some(
                opts.iter()
                    .find(|m| has_map_art(m))
                    .or_else(|| opts.first())
                    .cloned()
                    .unwrap_or_else(|| CAST_MAPS[4].to_string()),
            )
        })
    });
    let hero_options = Memo::new(move |_| {
        dim.with(|d| {
            let mut opts: Vec<(String, String)> = d
                .names()
                .into_iter()
                .map(|k| {
                    let lbl = d.label(&k);
                    (k, lbl)
                })
                .collect();
            opts.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
            opts
        })
    });

    // Wait until /api/maps resolves before fetching deaths so initial mount fires strictly 1 request.
    let deaths_url = operator_stats_url(move || {
        let Some(m) = active_map.get() else {
            return String::new();
        };
        let agg = net::agg_params(&filter.get());
        let qs = deaths_query(&agg, &hero.get(), mine.get());
        format!("/api/maps/{}/deaths?{qs}", uri_component(&m))
    });
    let deaths = crate::ui::fetch_opt_json(
        move || {
            let u = deaths_url();
            (!u.is_empty()).then_some(u)
        },
        MapDeaths::from_json,
    );

    view! {
        <section class="ds-sec" id="sec-map-deaths">
            <SecHead num=n title=i18n::t("maps.deaths_title") />
            <div class="ds-panel">
                <div class="ds-filterbar" style="margin-bottom: 12px">
                    <select class="ds-input" aria-label=i18n::t("maps.deaths_map_aria")
                        prop:value=move || active_map.get().unwrap_or_default()
                        on:change=move |e| selected_map.set(event_target_value(&e))>
                        {move || map_options.get().into_iter().map(|m| {
                            let lbl = map_labels.with(|ml| ml.label(&m));
                            let (val, sel) = (m.clone(), m);
                            view! { <option value=val selected=move || active_map.get().as_deref() == Some(sel.as_str())>{lbl}</option> }
                        }).collect_view()}
                    </select>
                    <select class="ds-input" aria-label=i18n::t("maps.deaths_hero_aria")
                        prop:value=move || hero.get()
                        on:change=move |e| hero.set(event_target_value(&e))>
                        <option value="">{i18n::t("maps.deaths_hero_all")}</option>
                        {move || hero_options.get().into_iter().map(|(k, lbl)| {
                            view! { <option value=k>{lbl}</option> }
                        }).collect_view()}
                    </select>
                    <button type="button" class=move || pill_class(mine.get())
                        aria-pressed=move || mine.get().to_string()
                        on:click=move |_| mine.update(|v| *v = !*v)>
                        {i18n::t("maps.deaths_mine")}
                    </button>
                </div>
                {move || match deaths.get() {
                    None => view! { <LoadingBlock label=i18n::t("common.loading") shape=Shape::Cards /> }.into_any(),
                    Some(Err(e)) => view! { <div class="ds-empty">{i18n::t_args("maps.deaths_error", &[("error", &e)])}</div> }.into_any(),
                    Some(Ok(d)) if d.points.is_empty() => view! { <div class="ds-empty">{i18n::t("maps.deaths_empty")}</div> }.into_any(),
                    Some(Ok(d)) => {
                        let m_name = active_map.get().unwrap_or_default();
                        let art = has_map_art(&m_name);
                        let bg = minimap_image(&m_name);
                        let blue_n: u64 = d
                            .points
                            .iter()
                            .filter(|p| p.team == 0)
                            .map(|p| u64::from(p.weight.unwrap_or(1)))
                            .sum();
                        let blue_n = blue_n.to_string();
                        let red_n: u64 = d
                            .points
                            .iter()
                            .filter(|p| p.team == 1)
                            .map(|p| u64::from(p.weight.unwrap_or(1)))
                            .sum();
                        let red_n = red_n.to_string();
                        let total_s = d.total_deaths.to_string();
                        let matches_s = d.matches.to_string();
                        let shown_s = d.points.len().to_string();
                        let sub = if d.total_deaths > d.points.len() as i64 {
                            i18n::t_args(
                                "maps.deaths_sub_capped",
                                &[
                                    ("deaths", total_s.as_str()),
                                    ("matches", matches_s.as_str()),
                                    ("shown", shown_s.as_str()),
                                ],
                            )
                        } else {
                            i18n::t_args(
                                "maps.deaths_sub",
                                &[("deaths", total_s.as_str()), ("matches", matches_s.as_str())],
                            )
                        };
                        let circles = d
                            .points
                            .iter()
                            .map(|p| {
                                let (px, py) =
                                    project_death_point(p.x, p.y, &d.bounds, &m_name, None);
                                let h_lbl = dim.with(|dm| dm.label(&p.hero));
                                let time_s = fmt_clock(p.time_s);
                                let tip = match p.weight {
                                    Some(w) if w > 1 => {
                                        let count_s = w.to_string();
                                        i18n::t_args(
                                            "maps.deaths_cluster_title",
                                            &[
                                                ("hero", h_lbl.as_str()),
                                                ("count", count_s.as_str()),
                                                ("time", time_s.as_str()),
                                            ],
                                        )
                                    }
                                    _ => format!("{h_lbl} · {time_s}"),
                                };
                                let r = format!("{:.2}", death_cluster_radius(p.weight));
                                // i18n-ignore
                                let fill = if p.team == 0 { "var(--tm-blue)" } else { "var(--tm-red)" };
                                view! {
                                    <circle cx=format!("{:.2}", px * 100.0) cy=format!("{:.2}", py * 100.0)
                                        r=r fill=fill fill-opacity="0.58">
                                        <title>{tip}</title>
                                    </circle>
                                }
                            })
                            .collect_view();
                        view! {
                            <div class="ds-heatmap-legend">
                                <span class="muted">{sub}</span>
                                <span class="ds-us">{i18n::t_args("maps.deaths_team_count", &[("side", &i18n::t("match.chat_side_blue_lower")), ("count", blue_n.as_str())])}</span>
                                <span class="ds-them">{i18n::t_args("maps.deaths_team_count", &[("side", &i18n::t("match.chat_side_red_lower")), ("count", red_n.as_str())])}</span>
                            </div>
                            <div class="ds-heatmap-wrap">
                                <svg class="ds-heatmap-svg" viewBox="0 0 100 100" role="img"
                                    aria-label=i18n::t("maps.deaths_aria")>
                                    {art.then(|| view! {
                                        <image href=bg x="0" y="0" width="100" height="100" preserveAspectRatio="xMidYMid slice"></image>
                                        <rect x="0" y="0" width="100" height="100" fill="rgba(10,12,20,0.40)"></rect>
                                    })}
                                    {circles}
                                </svg>
                            </div>
                        }.into_any()
                    }
                }}
            </div>
        </section>
    }
}

#[component]
pub fn Maps() -> impl IntoView {
    let map_labels = use_maps();
    let filter = RwSignal::new(AggFilter::default());
    let data = fetch_operator_stats_json(
        move || format!("/api/maps?{}", net::agg_params(&filter.get())),
        MapStat::list_from_json,
    );
    let played_maps = Memo::new(move |_| {
        data.get().map(|res| {
            res.map(|list| list.into_iter().map(|m| m.map).collect::<Vec<_>>())
                .unwrap_or_default()
        })
    });
    view! {
        <div class="ds-page">
            <crate::ui::AtlasNav />
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("nav.maps")}</div>
                <h1 class="ds-title" style="cursor: default">{i18n::t("maps.title")}</h1>
                <div class="ds-subtitle" style="cursor: default">
                    {move || match data.get() {
                        Some(Ok(d)) => {
                            let (g, w) = d.iter().fold((0, 0), |(g, w), m| (g + m.my_games, w + m.my_wins));
                            let count = d.len().to_string();
                            view! {
                                {i18n::t_plural("maps.count", i64::try_from(d.len()).unwrap_or(i64::MAX), &[("count", &count)])}
                                {(g > 0).then(|| view! {
                                    {i18n::t("maps.you_prefix")}<b style="color: var(--win)">{w}</b>"–"<b style="color: var(--loss-soft)">{g - w}</b>{format!(" ({}%)", map_pct(w, g))}
                                })}
                            }.into_any()
                        }
                        None => i18n::t("common.loading").into_any(),
                        Some(Err(_)) => ().into_any(),
                    }}
                    {i18n::t("maps.subtitle_note")}
                </div>
                <AggFilterBar value=filter mine_label=i18n::t("common.my_games") />
            </header>

            <section class="ds-sec" style="margin-top: 26px">
                {move || match data.get() {
                    None => view! { <LoadingBlock label=i18n::t("loading.maps") shape=Shape::Cards /> }.into_any(),
                    Some(Err(_)) => view! { <div class="ds-empty">{i18n::t("error.db")}</div> }.into_any(),
                    Some(Ok(d)) => view! {
                        {d.is_empty().then(|| view! { <div class="ds-empty">{i18n::t("maps.empty")}</div> })}
                        <div class="ds-mapts">
                            {d.into_iter().map(|m| {
                                let (mine, p) = map_rate(&m);
                                let t = if mine { tone(p) } else { "" };
                                let art = has_map_art(&m.map);
                                let map_label = map_labels.with(|ml| ml.label(&m.map));
                                let wins = m.my_wins.to_string();
                                let losses = (m.my_games - m.my_wins).to_string();
                                view! {
                                    <Link to=format!("/matches?map={}", uri_component(&m.map))
                                        class=if art { "ds-mapt" } else { "ds-mapt noart" }
                                        style=if art { map_art(&m.map) } else { String::new() }>
                                        <strong>{map_label}</strong>
                                        <div class="ds-mapt-f">
                                            <span class=format!("wr {t}")>{if mine { p.to_string() } else { "—".to_string() }}{mine.then(|| view! { <i>"%"</i> })}</span>
                                            <em>{if mine { i18n::t_args("maps.you_record", &[("wins", &wins), ("losses", &losses)]) } else { i18n::t("maps.not_played") }}</em>
                                        </div>
                                        {mine.then(|| view! { <i class=bar_class(t)><b style=format!("width: {p}%")></b></i> })}
                                        <div class="meta">
                                            <span><b>{m.games}</b>{i18n::t("maps.games_suffix")}</span>
                                            <span>{i18n::t("maps.blue_wins")}<b>{format!("{}%", map_pct(m.blue_wins, m.games))}</b></span>
                                            <span>{i18n::t("maps.avg_prefix")}<b>{fmt_dur(m.avg_length)}</b></span>
                                        </div>
                                    </Link>
                                }
                            }).collect_view()}
                        </div>
                    }.into_any(),
                }}
            </section>
            <EarlyLeadsBlock filter=filter />
            <DeathHeatmapBlock filter=filter played_maps=played_maps n=2 />
        </div>
    }
}
