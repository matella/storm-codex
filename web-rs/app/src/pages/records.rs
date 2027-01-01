//! Records: the best single games per stat, from every game in the corpus (spec
//! `docs/specs/2026-11-17-local-insights-design.md`, F1).

use crate::loading::{LoadingBlock, Shape};
use leptos::prelude::*;
use storm_web_core::{
    aggregates::{MapStat, MODES},
    i18n,
    insights::{records_query, short_num, Records},
    maps::resolve_option_key,
    net,
    route::uri_component,
};

use crate::ui::{
    fetch_operator_stats_json, pill_class, use_dim, use_maps, Link, Portrait, SecHead,
};

#[component]
pub fn RecordsPage() -> impl IntoView {
    let dim = use_dim();
    let map_labels = use_maps();
    let mode = RwSignal::new(None::<i64>);
    let mine = RwSignal::new(false);
    let map = RwSignal::new(String::new());
    let hero = RwSignal::new(String::new());
    let hero_txt = RwSignal::new(String::new());
    let maps = fetch_operator_stats_json(|| "/api/maps".to_string(), MapStat::list_from_json);
    let data = fetch_operator_stats_json(
        move || {
            format!(
                "/api/records?{}",
                records_query(mode.get(), Some(&map.get()), Some(&hero.get()), mine.get())
            )
        },
        Records::from_json,
    );
    view! {
        <div class="ds-page">
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("nav.records")}</div>
                <h1 class="ds-title" style="cursor: default">{i18n::t("records.title")}</h1>
                <div class="ds-subtitle" style="cursor: default">{i18n::t("records.subtitle")}</div>
                <div class="ds-filterbar">
                    {MODES.iter().map(|&(label, m)| view! {
                        <button type="button" class=move || pill_class(mode.get() == m) on:click=move |_| mode.set(m)>{i18n::tk(label)}</button>
                    }).collect_view()}
                    <span class="ds-sep"></span>
                    <button type="button" class=move || pill_class(mine.get()) on:click=move |_| mine.update(|v| *v = !*v)>{i18n::t("records.mine_only")}</button>
                    <select class="ds-input" aria-label=i18n::t("records.battleground_aria")
                        prop:value=move || map.get()
                        on:change=move |e| map.set(event_target_value(&e))>
                        <option value="" selected=move || map.get().is_empty()>{i18n::t("records.all_maps")}</option>
                        {move || maps.get().and_then(Result::ok).unwrap_or_default().into_iter().map(|m| {
                            let l = map_labels.with(|ml| ml.label(&m.map));
                            let (v, sel) = (m.map.clone(), m.map);
                            view! { <option value=v selected=move || map.get() == sel>{l}</option> }
                        }).collect_view()}
                    </select>
                    <input class="ds-input" aria-label=i18n::t("nav.hero") placeholder=i18n::t("records.hero_placeholder") prop:value=move || hero_txt.get()
                        on:input=move |e| hero_txt.set(event_target_value(&e))
                        // i18n-ignore
                        on:keydown=move |e| if e.key() == "Enter" {
                            let typed = hero_txt.get_untracked();
                            let trimmed = typed.trim();
                            let resolved = dim.with_untracked(|d| {
                                let opts: Vec<(String, String)> = d.names().into_iter().map(|k| {
                                    let l = d.label(&k);
                                    (k, l)
                                }).collect();
                                resolve_option_key(trimmed, &opts)
                            });
                            hero.set(resolved);
                        } />
                </div>
            </header>
            {move || match data.get() {
                None => view! { <LoadingBlock label=i18n::t("loading.statistics") shape=Shape::List /> }.into_any(),
                Some(Err(e)) => view! { <div class="ds-empty">{i18n::t_args("records.load_error", &[("error", &e)])}</div> }.into_any(),
                Some(Ok(r)) if r.stats.iter().all(|s| s.rows.is_empty()) => view! { <div class="ds-empty">{i18n::t("common.no_game_for_filter")}</div> }.into_any(),
                Some(Ok(r)) => r.stats.into_iter().filter(|s| !s.rows.is_empty()).enumerate().map(|(i, st)| {
                    let rows = st.rows.into_iter().enumerate().map(|(k, row)| {
                        let to = format!("/match/{}", row.match_id);
                        let who = row.name.clone().unwrap_or_else(|| row.toon.clone());
                        view! {
                            <tr class=if row.mine { "ds-me" } else { "" }>
                                <td class="ds-num">{k + 1}</td>
                                <td class="ds-num"><b>{short_num(row.value)}</b></td>
                                <td><Link to=format!("/player/{}", uri_component(&row.toon))>{who}</Link></td>
                                <td><span class="ds-who" style="min-width: 0">
                                    {row.hero.clone().map(|h| view! { <Portrait hero=h size=24 /> })}
                                    <span>{row.hero.as_deref().map(|h| dim.with(|d| d.label(h))).unwrap_or_default()}</span>
                                </span></td>
                                <td><Link to=to>{format!("{} · {}", row.map.as_deref().map(|m| map_labels.with(|ml| ml.label(m))).unwrap_or_default(), net::fmt_time(row.played_at.as_deref()))}</Link></td>
                            </tr>
                        }
                    }).collect_view();
                    view! {
                        <section class="ds-sec">
                            <SecHead num={i as u32 + 1} title=st.label.clone() />
                            <div class="ds-panel flush scroll">
                                <table class="ds-table">
                                    <thead><tr><th>"#"</th><th>{i18n::t("records.col_value")}</th><th>{i18n::t("nav.player")}</th><th>{i18n::t("nav.hero")}</th><th>{i18n::t("records.col_game")}</th></tr></thead>
                                    <tbody>{rows}</tbody>
                                </table>
                            </div>
                        </section>
                    }
                }).collect_view().into_any(),
            }}
        </div>
    }
}
