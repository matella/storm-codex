//! Heroes: hero pool with `?map=` filter, merged draft-meta columns (Ban %, Pop %, Influence),
//! wall/table toggle, and 5-role team compositions panel.
//! Port of `web/src/pages/Heroes.tsx`.

use std::collections::HashMap;

use crate::loading::{LoadingBlock, Shape};
use leptos::prelude::*;
use leptos_router::{
    hooks::{use_location, use_navigate},
    NavigateOptions,
};
use storm_web_core::{
    aggregates::{
        agg_to_search, bar_class, form_encode, hero_pct, hero_roles, tone, AggFilter, HeroStat,
        MapStat,
    },
    herodetail::{Composition, DraftMeta, DraftMetaHero},
    heroes::role_label,
    i18n, net,
    route::{app_path, query_value, uri_component},
    session::fmt_dur,
};

use crate::ui::{
    fetch_json, fetch_operator_stats_json, pill_class as pill, use_dim, use_maps, use_slash_focus,
    AggFilterBar, Link, Portrait, SecHead,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum PoolSort {
    Games,
    WinRate,
    BanRate,
    Popularity,
    Influence,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PoolView {
    Table,
    Wall,
}

fn agg_with_map(f: &AggFilter, map: &str) -> String {
    let mut q = net::agg_params(f);
    if !map.is_empty() {
        if !q.is_empty() {
            q.push('&');
        }
        // i18n-ignore
        q.push_str(&format!("map={}", form_encode(map)));
    }
    q
}

fn search_with_map(f: &AggFilter, map: &str) -> String {
    let mut q = agg_to_search(f);
    if !map.is_empty() {
        if !q.is_empty() {
            q.push('&');
        }
        // i18n-ignore
        q.push_str(&format!("map={}", form_encode(map)));
    }
    q
}

fn fmt_opt_pct(v: Option<f64>) -> String {
    v.map_or_else(|| "—".to_string(), |x| format!("{x:.1}%"))
}

fn fmt_opt_signed(v: Option<f64>) -> String {
    v.map_or_else(
        || "—".to_string(),
        |x| {
            if x > 0.0 {
                // i18n-ignore
                format!("+{x:.1}")
            } else {
                format!("{x:.1}")
            }
        },
    )
}

fn inf_tone(v: Option<f64>) -> &'static str {
    match v {
        // i18n-ignore
        Some(x) if x > 0.0 => "hot",
        // i18n-ignore
        Some(x) if x < 0.0 => "cold",
        _ => "",
    }
}

#[component]
pub fn Heroes() -> impl IntoView {
    let loc = use_location();
    let nav = StoredValue::new_local(use_navigate());
    let sort = RwSignal::new(PoolSort::Games);
    let view_mode = RwSignal::new(PoolView::Table);
    let role = RwSignal::new(String::new());
    let query = RwSignal::new(String::new());
    let search_input = NodeRef::<leptos::html::Input>::new();
    use_slash_focus(search_input);
    let filter = RwSignal::new(AggFilter::default());
    let map_filter =
        // i18n-ignore
        RwSignal::new(query_value(&loc.search.get_untracked(), "map").unwrap_or_default());
    let dim = use_dim();
    let map_labels = use_maps();

    // Sync `?map=` with URL changes and push back when user selects a map.
    Effect::new(move |_| {
        // i18n-ignore
        let url_map = query_value(&loc.search.get(), "map").unwrap_or_default();
        if url_map != map_filter.get_untracked() {
            map_filter.set(url_map);
        }
    });
    Effect::new(move |_| {
        let m = map_filter.get();
        // i18n-ignore
        let cur = query_value(&loc.search.get_untracked(), "map").unwrap_or_default();
        if m == cur {
            return;
        }
        let path = app_path(&loc.pathname.get_untracked()).to_string();
        let q = search_with_map(&filter.get_untracked(), &m);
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

    let maps = fetch_json(|| "/api/maps".to_string(), MapStat::list_from_json);
    let map_options = Signal::derive(move || {
        let mut v: Vec<(String, String)> = map_labels.with(|ml| {
            maps.get()
                .and_then(Result::ok)
                .unwrap_or_default()
                .into_iter()
                .map(|m| {
                    let lbl = ml.label(&m.map);
                    (m.map, lbl)
                })
                .collect()
        });
        v.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        v
    });

    let data = fetch_operator_stats_json(
        move || {
            format!(
                "/api/heroes?{}",
                agg_with_map(&filter.get(), &map_filter.get())
            )
        },
        HeroStat::list_from_json,
    );
    let draft_meta = fetch_operator_stats_json(
        move || {
            format!(
                "/api/draft-meta?{}",
                agg_with_map(&filter.get(), &map_filter.get())
            )
        },
        DraftMeta::from_json,
    );
    let compositions = fetch_operator_stats_json(
        move || {
            format!(
                "/api/compositions?{}",
                agg_with_map(&filter.get(), &map_filter.get())
            )
        },
        Composition::list_from_json,
    );

    // roles of the loaded rows, read with the reference data once it has arrived
    let roles = move || match data.get() {
        Some(Ok(d)) => dim.with(|dm| hero_roles(&d, dm)),
        _ => Vec::new(),
    };
    Effect::new(move |_| {
        let available = roles();
        let cur = role.get_untracked();
        if !cur.is_empty() && !available.is_empty() && !available.contains(&cur) {
            role.set(String::new());
        }
    });

    let sort_rows = move |rows: &[HeroStat],
                          meta: &HashMap<String, DraftMetaHero>,
                          role_f: &str,
                          q_f: &str,
                          by: PoolSort|
          -> Vec<HeroStat> {
        let q_lc = q_f.trim().to_lowercase();
        let mut out: Vec<HeroStat> = dim.with(|dm| {
            rows.iter()
                .filter(|h| role_f.is_empty() || dm.role(&h.hero) == Some(role_f))
                .filter(|h| {
                    q_lc.is_empty()
                        || dm.label(&h.hero).to_lowercase().contains(&q_lc)
                        || h.hero.to_lowercase().contains(&q_lc)
                })
                .cloned()
                .collect()
        });
        let wr = |h: &HeroStat| {
            if h.games == 0 {
                0.0
            } else {
                h.wins as f64 / h.games as f64
            }
        };
        let opt_cmp = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(x), Some(y)) => y.total_cmp(&x),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        };
        match by {
            PoolSort::Games => out.sort_by_key(|h| std::cmp::Reverse(h.games)),
            PoolSort::WinRate => out.sort_by(|a, b| wr(b).total_cmp(&wr(a))),
            PoolSort::BanRate => out.sort_by(|a, b| {
                opt_cmp(
                    meta.get(&a.hero).map(|m| m.ban_rate),
                    meta.get(&b.hero).map(|m| m.ban_rate),
                )
                .then_with(|| b.games.cmp(&a.games))
            }),
            PoolSort::Popularity => out.sort_by(|a, b| {
                opt_cmp(
                    meta.get(&a.hero).map(|m| m.popularity),
                    meta.get(&b.hero).map(|m| m.popularity),
                )
                .then_with(|| b.games.cmp(&a.games))
            }),
            PoolSort::Influence => out.sort_by(|a, b| {
                opt_cmp(
                    meta.get(&a.hero).map(|m| m.influence),
                    meta.get(&b.hero).map(|m| m.influence),
                )
                .then_with(|| b.games.cmp(&a.games))
            }),
        }
        out
    };

    view! {
        <div class="ds-page">
            <crate::ui::AtlasNav />
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("nav.heroes")}</div>
                <h1 class="ds-title" style="cursor: default">{i18n::t("heroes.title")}</h1>
                <div class="ds-subtitle" style="cursor: default">
                    {move || match data.get() {
                        Some(Ok(d)) => {
                            let heroes = d.len().to_string();
                            let picks = d.iter().map(|h| h.games).sum::<i64>().to_string();
                            i18n::t_args("heroes.subtitle_counts", &[("heroes", &heroes), ("picks", &picks)])
                        }
                        None => i18n::t("common.loading"),
                        Some(Err(_)) => String::new(),
                    }}
                    {i18n::t("heroes.subtitle_note")}
                </div>
                <AggFilterBar value=filter mine_label=i18n::t("heroes.mine_label") />
                <div class="ds-filterbar" style="margin-top: 10px">
                    <input type="search" class="ds-input" node_ref=search_input
                        style="width: 190px"
                        aria-label=i18n::t("cast.search_hero")
                        placeholder=i18n::t("cast.search_hero")
                        prop:value=move || query.get()
                        on:input=move |e| query.set(event_target_value(&e)) />
                    <select class="ds-input" aria-label=i18n::t("nav.maps")
                        prop:value=move || map_filter.get()
                        on:change=move |e| map_filter.set(event_target_value(&e))>
                        <option value="">{i18n::t("heroes.all_maps")}</option>
                        {move || map_options.get().into_iter().map(|(k, lbl)| {
                            view! { <option value=k>{lbl}</option> }
                        }).collect_view()}
                    </select>
                    <span class="ds-sep"></span>
                    <span class="ds-label" style="margin: 0">{i18n::t("common.sort")}</span>
                    <button type="button" class=move || pill(sort.get() == PoolSort::Games) on:click=move |_| sort.set(PoolSort::Games)>{i18n::t("common.most_played")}</button>
                    <button type="button" class=move || pill(sort.get() == PoolSort::WinRate) on:click=move |_| sort.set(PoolSort::WinRate)>{i18n::t("common.win_rate")}</button>
                    <button type="button" class=move || pill(sort.get() == PoolSort::BanRate) on:click=move |_| sort.set(PoolSort::BanRate)>{i18n::t("heroes.sort_ban")}</button>
                    <button type="button" class=move || pill(sort.get() == PoolSort::Popularity) on:click=move |_| sort.set(PoolSort::Popularity)>{i18n::t("heroes.sort_pop")}</button>
                    <button type="button" class=move || pill(sort.get() == PoolSort::Influence) on:click=move |_| sort.set(PoolSort::Influence)>{i18n::t("heroes.sort_influence")}</button>
                    <span class="ds-sep"></span>
                    <button type="button" class=move || pill(view_mode.get() == PoolView::Table) on:click=move |_| view_mode.set(PoolView::Table)>{i18n::t("heroes.view_table")}</button>
                    <button type="button" class=move || pill(view_mode.get() == PoolView::Wall) on:click=move |_| view_mode.set(PoolView::Wall)>{i18n::t("heroes.view_wall")}</button>
                    {move || (!roles().is_empty()).then(|| view! { <span class="ds-sep"></span> })}
                    {move || (!roles().is_empty()).then(|| view! {
                        <button type="button" class=move || pill(role.with(String::is_empty)) on:click=move |_| role.set(String::new())>{i18n::t("heroes.all_roles")}</button>
                    })}
                    {move || roles().into_iter().map(|r| {
                        let r2 = r.clone();
                        let r3 = r.clone();
                        let shown = role_label(&r);
                        view! { <button type="button" class=move || pill(role.with(|c| *c == r2)) on:click=move |_| role.set(r3.clone())>{shown}</button> }
                    }).collect_view()}
                </div>
            </header>

            <section class="ds-sec" style="margin-top: 26px">
                {move || match data.get() {
                    None => view! { <LoadingBlock label=i18n::t("loading.heroes") shape=Shape::Cards /> }.into_any(),
                    Some(Err(_)) => view! { <div class="ds-empty">{i18n::t("error.db")}</div> }.into_any(),
                    Some(Ok(d)) => {
                        let meta_map = draft_meta
                            .get()
                            .and_then(Result::ok)
                            .map(|m| m.hero_map())
                            .unwrap_or_default();
                        let rows = sort_rows(&d, &meta_map, &role.get(), &query.get(), sort.get());
                        let q = agg_to_search(&filter.get());
                        // i18n-ignore
                        let q_suffix = if q.is_empty() { String::new() } else { format!("?{q}") };
                        if rows.is_empty() {
                            return view! { <div class="ds-empty">{i18n::t("heroes.empty")}</div> }.into_any();
                        }
                        match view_mode.get() {
                            PoolView::Table => view! {
                                <div class="ds-panel hero-table-wrap">
                                    <table class="ds-table">
                                        <thead>
                                            <tr>
                                                <th>{i18n::t("heroes.col_hero")}</th>
                                                <th>{i18n::t("heroes.col_games")}</th>
                                                <th>{i18n::t("heroes.col_record")}</th>
                                                <th>{i18n::t("heroes.col_win_rate")}</th>
                                                <th>{i18n::t("heroes.col_ban_rate")}</th>
                                                <th>{i18n::t("heroes.col_pop")}</th>
                                                <th>{i18n::t("heroes.col_influence")}</th>
                                            </tr>
                                        </thead>
                                        <tbody>
                                            {rows.into_iter().enumerate().map(|(i, h)| {
                                                let p = hero_pct(&h);
                                                let cls = tone(p);
                                                let dm = meta_map.get(&h.hero);
                                                let ban_txt = fmt_opt_pct(dm.map(|m| m.ban_rate));
                                                let pop_txt = fmt_opt_pct(dm.map(|m| m.popularity));
                                                let inf_v = dm.map(|m| m.influence);
                                                let inf_txt = fmt_opt_signed(inf_v);
                                                let inf_cls = inf_tone(inf_v);
                                                let href = format!("/hero/{}{q_suffix}", uri_component(&h.hero));
                                                let label = dim.with(|d| d.label(&h.hero));
                                                let losses = h.games - h.wins;
                                                view! {
                                                    <tr>
                                                        <td>
                                                            <Link to=href class="hero-cell">
                                                                <Portrait hero=h.hero.clone() size=28 eager=i < 12 captioned=true />
                                                                <span>{label}</span>
                                                            </Link>
                                                        </td>
                                                        <td class="mono">{h.games}</td>
                                                        <td class="mono muted">{
                                                            // i18n-ignore
                                                            format!("{}–{losses}", h.wins)
                                                        }</td>
                                                        <td>
                                                            <div class="hero-wr-cell">
                                                                <span class=format!("wr {cls}")>{format!("{p}%")}</span>
                                                                <i class=bar_class(cls)><b style=format!("width: {p}%")></b></i>
                                                            </div>
                                                        </td>
                                                        <td class="mono">{ban_txt}</td>
                                                        <td class="mono">{pop_txt}</td>
                                                        <td class=format!("mono {inf_cls}")>{inf_txt}</td>
                                                    </tr>
                                                }
                                            }).collect_view()}
                                        </tbody>
                                    </table>
                                </div>
                            }.into_any(),
                            PoolView::Wall => view! {
                                <div class="ds-herowall">
                                    {rows.into_iter().enumerate().map(|(i, h)| {
                                        let p = hero_pct(&h);
                                        let cls = tone(p);
                                        let href = format!("/hero/{}{q_suffix}", uri_component(&h.hero));
                                        let label = dim.with(|d| d.label(&h.hero));
                                        let wins = h.wins.to_string();
                                        let games = h.games.to_string();
                                        let meta_line = meta_map.get(&h.hero).map(|m| {
                                            format!("{:.0}% / {:.0}% / {}", m.ban_rate, m.popularity, fmt_opt_signed(Some(m.influence)))
                                        });
                                        view! {
                                            <Link to=href class="ds-htile">
                                                <Portrait hero=h.hero.clone() size=64 eager=i < 8 captioned=true />
                                                <strong>{label}</strong>
                                                <span class=format!("wr {cls}")>{p}<i>"%"</i></span>
                                                <i class=bar_class(cls)><b style=format!("width: {p}%")></b></i>
                                                <em>{i18n::t_args("common.wins_of_games", &[("wins", &wins), ("games", &games)])}</em>
                                                {meta_line.map(|txt| view! { <small class="mono muted">{txt}</small> })}
                                            </Link>
                                        }
                                    }).collect_view()}
                                </div>
                            }.into_any(),
                        }
                    }
                }}
            </section>

            <section class="ds-sec">
                <SecHead num=2 title=i18n::t("heroes.compositions_title") sub=i18n::t("heroes.compositions_sub") />
                <div class="ds-panel hero-table-wrap">
                    {move || match compositions.get() {
                        None => view! { <LoadingBlock label=i18n::t("common.loading") shape=Shape::List /> }.into_any(),
                        Some(Err(_)) => view! { <div class="ds-empty-row">{i18n::t("error.db")}</div> }.into_any(),
                        Some(Ok(list)) if list.is_empty() => view! {
                            <div class="ds-empty-row">{i18n::t("heroes.compositions_empty")}</div>
                        }.into_any(),
                        Some(Ok(list)) => view! {
                            <table class="ds-table">
                                <thead>
                                    <tr>
                                        <th>{i18n::t("heroes.col_composition")}</th>
                                        <th>{i18n::t("heroes.col_games")}</th>
                                        <th>{i18n::t("heroes.col_record")}</th>
                                        <th>{i18n::t("heroes.col_win_rate")}</th>
                                        <th>{i18n::t("heroes.col_avg_length")}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {list.into_iter().map(|c| {
                                        let p = c.win_rate.round() as i64;
                                        let cls = tone(p);
                                        let losses = c.games - c.wins;
                                        let dur = fmt_dur((c.avg_length > 0.0).then_some(c.avg_length));
                                        view! {
                                            <tr>
                                                <td>
                                                    <div class="hero-comp-roles">
                                                        {c.roles.into_iter().map(|r| {
                                                            let shown = role_label(&r);
                                                            view! { <span class="ds-tag">{shown}</span> }
                                                        }).collect_view()}
                                                    </div>
                                                </td>
                                                <td class="mono">{c.games}</td>
                                                <td class="mono muted">{
                                                    // i18n-ignore
                                                    format!("{}–{losses}", c.wins)
                                                }</td>
                                                <td>
                                                    <div class="hero-wr-cell">
                                                        <span class=format!("wr {cls}")>{format!("{:.1}%", c.win_rate)}</span>
                                                        <i class=bar_class(cls)><b style=format!("width: {p}%")></b></i>
                                                    </div>
                                                </td>
                                                <td class="mono muted">{dur}</td>
                                            </tr>
                                        }
                                    }).collect_view()}
                                </tbody>
                            </table>
                        }.into_any(),
                    }}
                </div>
            </section>
        </div>
    }
}
