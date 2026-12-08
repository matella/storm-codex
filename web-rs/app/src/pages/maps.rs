//! Maps: one tile per map (its art), your record, win rate, blue side, average length.
//! Port of `web/src/pages/Maps.tsx`.

use crate::loading::{LoadingBlock, Shape};
use leptos::prelude::*;
use storm_web_core::{
    aggregates::{bar_class, has_map_art, map_pct, map_rate, tone, AggFilter, MapStat},
    i18n, net,
    route::uri_component,
    session::fmt_dur,
};

use crate::ui::{fetch_operator_stats, map_art, use_maps, AggFilterBar, Link, SecHead};

/// How often getting there first won the game (spec `docs/specs/2026-11-17-local-insights-design.md`, F2).
#[component]
fn EarlyLeadsBlock(filter: RwSignal<AggFilter>) -> impl IntoView {
    use storm_web_core::insights::{pct, EarlyLeads};
    let map_labels = use_maps();
    let data = fetch_operator_stats::<EarlyLeads>(move || {
        format!("/api/maps/early-leads?{}", net::agg_params(&filter.get()))
    });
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
pub fn Maps() -> impl IntoView {
    let map_labels = use_maps();
    let filter = RwSignal::new(AggFilter::default());
    let data = fetch_operator_stats::<Vec<MapStat>>(move || {
        format!("/api/maps?{}", net::agg_params(&filter.get()))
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
        </div>
    }
}
