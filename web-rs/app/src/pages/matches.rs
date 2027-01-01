//! Matches: the filterable archive. Filters live in the URL, so they survive the back button.
//! Port of `web/src/pages/Matches.tsx` (logic in `core::dashboard`).

use crate::loading::{LoadingBlock, Shape};
use leptos::{prelude::*, task::spawn_local};
use leptos_router::{
    hooks::{use_location, use_navigate},
    NavigateOptions,
};
use storm_web_core::{
    aggregates::{has_map_art, HeroStat, MapStat, MODES},
    api_error::error_text,
    dashboard::{
        archive_player,
        paging::{ArchivePages, PageIssue},
        set_params, MatchFilter, SEARCH_STATS,
    },
    i18n, net,
    session::{award_label, fmt_dur, MatchSummary},
};

use crate::{
    matchui::{ModeTag, SearchSelect},
    pages::compare::Picker,
    ui::{
        archive_generation, fetch_json, fetch_reference_json, map_art, pill_class as pill,
        use_account_options, use_dim, use_maps, use_slash_focus, Link, Portrait, Tone,
    },
};

const LIMIT: &str = "100";
// i18n-ignore
const ARCHIVE_SEARCH_KEY: &str = "archive_search";

pub(super) fn archive_return_path() -> String {
    let search = net::session_get(ARCHIVE_SEARCH_KEY).unwrap_or_default();
    format!(
        "/matches{}",
        if search.starts_with('?') { &search } else { "" }
    )
}

#[component]
pub fn Matches() -> impl IntoView {
    let accounts = use_account_options();
    let dim = use_dim();
    let map_labels = use_maps();
    let nav = StoredValue::new_local(use_navigate());
    let loc = use_location();

    let search = move || loc.search.get();
    Effect::new(move |_| {
        // A final router update can reach this effect before the old page is unmounted.
        if storm_web_core::route::app_path(&loc.pathname.get()).trim_end_matches('/') != "/matches"
        {
            return;
        }
        let query = search();
        if query.is_empty() || query.starts_with('?') {
            net::session_set(ARCHIVE_SEARCH_KEY, &query);
        } else {
            net::session_set(ARCHIVE_SEARCH_KEY, &format!("?{query}"));
        }
    });
    let filter = Memo::new(move |_| MatchFilter::from_search(&search()));
    // sets URL parameters (empty value = removed), replacing the history entry
    let set_params_url = StoredValue::new_local(move |kv: Vec<(String, String)>| {
        let kv: Vec<(&str, &str)> = kv.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let q = set_params(&loc.search.get_untracked(), &kv);
        let path = loc.pathname.get_untracked();
        let path = storm_web_core::route::app_path(&path).to_string();
        nav.with_value(|nav| {
            nav(
                &if q.is_empty() {
                    path
                } else {
                    // i18n-ignore
                    format!("{path}?{q}")
                },
                NavigateOptions {
                    replace: true,
                    ..Default::default()
                },
            )
        });
    });
    let set_param_url = StoredValue::new_local(move |k: &str, v: String| {
        set_params_url.with_value(|f| f(vec![(k.to_string(), v)]))
    });
    let all_modes = NodeRef::<leptos::html::Button>::new();
    let map_search = NodeRef::<leptos::html::Input>::new();
    use_slash_focus(map_search);
    let reset = move || {
        // Reset disappears when the URL filters clear. Move focus while it is still mounted.
        if let Some(button) = all_modes.get_untracked() {
            let _ = button.focus();
        }
        let path = loc.pathname.get_untracked();
        nav.with_value(|nav| {
            nav(
                storm_web_core::route::app_path(&path),
                NavigateOptions {
                    replace: true,
                    ..Default::default()
                },
            )
        });
    };
    let bounds = move |f: &MatchFilter| {
        (
            (!f.from.is_empty())
                .then(|| net::local_midnight_iso(&f.from, 0))
                .flatten(),
            (!f.to.is_empty())
                .then(|| net::local_midnight_iso(&f.to, 1))
                .flatten(),
        )
    };
    let retry_generation = RwSignal::new(0u64);
    let generation = archive_generation(move || {
        retry_generation.track();
        let f = filter.get();
        let (a, b) = bounds(&f);
        format!(
            "/api/matches?{}",
            // i18n-ignore
            f.api_query(a.as_deref(), b.as_deref(), &[("limit", LIMIT)])
        )
    });
    let paging = RwSignal::new(ArchivePages::default());
    let result_url = StoredValue::new(String::new());
    let retained = RwSignal::new(None::<(String, Vec<MatchSummary>, u64)>);
    let request_page = move |(epoch, url): (u64, String)| {
        let request = paging
            .try_update(|p| (p.generation == epoch).then(|| p.start()).flatten())
            .flatten();
        if let Some(request) = request {
            // i18n-ignore
            let url = format!("{url}&offset={}", request.offset);
            spawn_local(async move {
                let result = net::get_json_counted::<serde_json::Value>(&url)
                    .await
                    .and_then(|(v, total)| {
                        total
                            .map(|total| (MatchSummary::list_from_json(&v), total))
                            .ok_or_else(|| i18n::t("matches.missing_count"))
                    });
                // Compare the live generation, not just the last completed page or scheduled reset.
                if generation.try_with_untracked(|(current, _)| *current == epoch) == Some(true) {
                    let complete = result.is_ok() && request.offset == 0;
                    paging.update(|p| p.finish(epoch, request, result));
                    if complete {
                        retained.set(None);
                    }
                }
            });
        }
    };
    Effect::new(move |_| {
        let key = generation.get();
        if result_url.with_value(|url| url == &key.1) {
            if let Some(snapshot) = paging
                .with_untracked(|p| p.total.map(|total| (key.1.clone(), p.rows.clone(), total)))
            {
                retained.set(Some(snapshot));
            }
        } else {
            retained.set(None);
        }
        result_url.set_value(key.1.clone());
        paging.set(ArchivePages::new(key.0));
        request_page(key);
    });
    let current = move || generation.with(|(epoch, _)| paging.with(|p| p.generation == *epoch));
    let total = move || current().then(|| paging.with(|p| p.total)).flatten();
    let issue = move || {
        current()
            .then(|| paging.with(|p| p.issue.clone()))
            .flatten()
    };
    let refreshing = move || {
        generation.with(|(_, url)| {
            retained.with(|old| old.as_ref().is_some_and(|(key, _, _)| key == url))
                || (result_url.with_value(|key| key == url)
                    && !current()
                    && paging.with(|p| p.total.is_some()))
        })
    };
    let loading = move || total().is_none() && issue().is_none() && !refreshing();
    let list = move || {
        if total().is_some() {
            paging.with(|p| p.rows.clone())
        } else if refreshing() {
            retained.with(|old| {
                old.as_ref().map_or_else(
                    || paging.with(|p| p.rows.clone()),
                    |(_, rows, _)| rows.clone(),
                )
            })
        } else if result_url.with_value(|url| generation.with(|(_, next)| url == next)) {
            paging.with(|p| p.rows.clone())
        } else {
            Vec::new()
        }
    };
    let load_more = move || request_page(generation.get_untracked());
    let has_more = move || current() && paging.with(ArchivePages::has_more);
    let more_busy = move || current() && paging.with(ArchivePages::busy);
    let reload = move || retry_generation.update(|n| *n += 1);
    let maps = fetch_json(|| "/api/maps".to_string(), MapStat::list_from_json);
    let heroes = fetch_reference_json(|| "/api/heroes".to_string(), HeroStat::list_from_json);
    let map_options = Signal::derive(move || {
        let mut v: Vec<(String, String)> = map_labels.with(|ml| {
            maps.get()
                .and_then(Result::ok)
                .unwrap_or_default()
                .into_iter()
                .map(|m| {
                    let label = ml.label(&m.map);
                    (m.map, label)
                })
                .collect()
        });
        v.sort_by_key(|(_, l)| l.to_lowercase());
        v
    });
    let hero_options = Signal::derive(move || {
        let mut v: Vec<(String, String)> = dim.with(|d| {
            heroes
                .get()
                .and_then(Result::ok)
                .unwrap_or_default()
                .into_iter()
                .map(|h| {
                    let label = d.label(&h.hero);
                    (h.hero, label)
                })
                .collect()
        });
        v.sort_by_key(|(_, l)| l.to_lowercase());
        v
    });
    let active = move || !search().trim_start_matches('?').is_empty();
    // display name of a toon in the loaded games (the URL only carries the toon)
    let toon_name = move |toon: &str| {
        list()
            .iter()
            .flat_map(|m| m.players.iter().flatten())
            .find(|p| p.toon.as_deref() == Some(toon))
            .and_then(|p| p.name.clone())
            .unwrap_or_else(|| toon.to_string())
    };
    let chips = move || filter.with(|f| f.chips(toon_name, |h| dim.with(|d| d.label(h))));
    // the stat row edits one stat at a time; it follows the URL, and keeps a stat picked without bounds yet
    let stat = RwSignal::new(filter.with_untracked(|f| f.bound_stat()));
    Effect::new(move |_| {
        filter.with(|f| {
            if !f.bounds.is_empty() {
                stat.set(f.bound_stat());
            }
        })
    });
    let export_q = move |limit: &'static str| {
        let f = filter.get();
        let (a, b) = bounds(&f);
        // i18n-ignore
        f.api_query(a.as_deref(), b.as_deref(), &[("limit", limit)])
    };
    view! {
        <div class="ds-page nexus-archive">
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("matches.kicker")}</div>
                <h1 class="ds-title" style="cursor: default">{i18n::t("nav.matches")}</h1>
                <div class="ds-subtitle" style="cursor: default">
                    {move || {
                        if loading() {
                            return i18n::t("loading.archive").into_any();
                        }
                        let l = list();
                        let known: Vec<bool> = l.iter().filter_map(|m| archive_player(m).and_then(|p| p.win)).collect();
                        let w = known.iter().filter(|x| **x).count();
                        let n = total().or_else(|| refreshing().then(|| {
                            retained.with(|old| old.as_ref().map(|(_, _, total)| *total))
                        }).flatten()).map_or(l.len(), |t| t as usize);
                        let n_s = n.to_string();
                        let games_lbl = i18n::t_plural(
                            "common.games_count",
                            n as i64,
                            &[("count", n_s.as_str())],
                        );
                        let shown_lbl = if l.len() < n {
                            let shown = l.len().to_string();
                            i18n::t_args("matches.showing_suffix", &[("count", shown.as_str())])
                        } else {
                            String::new()
                        };
                        view! {
                            {games_lbl}{shown_lbl}
                            {(!known.is_empty()).then(|| view! {
                                " · "<b style="color: var(--win)">{w}</b>"–"<b style="color: var(--loss-soft)">{known.len() - w}</b>{i18n::t("matches.for_you_suffix")}
                            })}
                        }.into_any()
                    }}
                    {move || active().then(|| i18n::t("matches.filtered_suffix"))}
                </div>
                <div class="ds-filters">
                    <div class="ds-pills">
                        {MODES.iter().map(|&(label, m)| {
                            let set = move |k: &'static str, v: String| set_param_url.with_value(|f| f(k, v));
                            view! {
                                <button type="button" class=move || pill(filter.with(|f| f.mode == m))
                                    node_ref=if m.is_none() { all_modes } else { NodeRef::new() }
                                    aria-pressed=move || filter.with(|f| f.mode == m).to_string()
                                    // i18n-ignore
                                    on:click=move |_| set("mode", m.map(|x| x.to_string()).unwrap_or_default())>{i18n::tk(label)}</button>
                            }
                        }).collect_view()}
                        <span class="ds-sep"></span>
                        {[
                            ("", i18n::t("matches.result_all")),
                            (
                                // i18n-ignore
                                "win",
                                i18n::t("matches.result_wins"),
                            ),
                            (
                                // i18n-ignore
                                "loss",
                                i18n::t("matches.result_losses"),
                            ),
                        ].into_iter().map(|(r, label)| {
                            let set = move |k: &'static str, v: String| set_param_url.with_value(|f| f(k, v));
                            view! { <button type="button" class=move || pill(filter.with(|f| f.result == r))
                                aria-pressed=move || filter.with(|f| f.result == r).to_string()
                                // i18n-ignore
                                on:click=move |_| set("result", r.to_string())>{label}</button> }
                        }).collect_view()}
                        {
                            let set = move |k: &'static str, v: String| set_param_url.with_value(|f| f(k, v));
                            view! { <button type="button" class=move || pill(filter.with(|f| f.mvp))
                                aria-pressed=move || filter.with(|f| f.mvp).to_string()
                                // i18n-ignore
                                on:click=move |_| set("mvp", if filter.with_untracked(|f| f.mvp) { String::new() } else { "true".into() })>{i18n::t("award.mvp_badge")}</button> }
                        }
                    </div>
                    <div class="ds-pills">
                        {
                            let set = move |k: &'static str, v: String| set_param_url.with_value(|f| f(k, v));
                            // i18n-ignore
                            view! { <SearchSelect id="dl-map" input_ref=map_search clear_label=i18n::t("matches.clear_map") style="width: 170px" placeholder=i18n::t("matches.search_map") options=map_options
                                // i18n-ignore
                                value=Signal::derive(move || filter.with(|f| f.map.clone())) on_change=move |v| set("map", v) /> }
                        }
                        {
                            let set = move |k: &'static str, v: String| set_param_url.with_value(|f| f(k, v));
                            // i18n-ignore
                            view! { <SearchSelect id="dl-hero" clear_label=i18n::t("matches.clear_my_hero") style="width: 170px" placeholder=i18n::t("matches.my_hero_placeholder") options=hero_options
                                // i18n-ignore
                                value=Signal::derive(move || filter.with(|f| f.my_hero.clone())) on_change=move |v| set("my_hero", v) /> }
                        }
                        {
                            let set = move |k: &'static str, v: String| set_param_url.with_value(|f| f(k, v));
                            move || {
                                let list = accounts.get();
                                (list.len() > 1).then(|| view! {
                                    // i18n-ignore
                                    <select class="ds-input" prop:value=move || filter.with(|f| f.account.clone()) on:change=move |e| set("account", event_target_value(&e))>
                                        <option value="" selected=move || filter.with(|f| f.account.is_empty())>{i18n::t("filter.all_accounts")}</option>
                                        {list.into_iter().map(|(a1, a)| {
                                            let a2 = a1.clone();
                                            view! { <option value=a1 selected=move || filter.with(|f| f.account == a2)>{a}</option> }
                                        }).collect_view()}
                                    </select>
                                })
                            }
                        }
                        {
                            let set = move |k: &'static str, v: String| set_param_url.with_value(|f| f(k, v));
                            // i18n-ignore
                            view! { <label>{i18n::t("filter.from")}<input type="date" class="ds-input" prop:value=move || filter.with(|f| f.from.clone()) on:input=move |e| set("from", event_target_value(&e)) /></label> }
                        }
                        {
                            let set = move |k: &'static str, v: String| set_param_url.with_value(|f| f(k, v));
                            // i18n-ignore
                            view! { <label>{i18n::t("filter.to")}<input type="date" class="ds-input" prop:value=move || filter.with(|f| f.to.clone()) on:input=move |e| set("to", event_target_value(&e)) /></label> }
                        }
                        <Show when=active>
                            <button type="button" class="ds-pill" on:click=move |_| reset()>{i18n::t("filter.reset")}</button>
                        </Show>
                        <span style="margin-left: auto; display: flex; gap: 6px">
                            <a href=move || format!("/api/matches.csv?{}", export_q("5000")) class="ds-btn" download>{i18n::t("matches.csv_export")}</a>
                            <a href=move || format!("/api/matches?{}", export_q("5000")) class="ds-btn" target="_blank" rel="noreferrer">{i18n::t("matches.json_export")}</a>
                        </span>
                    </div>
                    <details class="ds-more" open=move || !chips().is_empty()>
                        <summary class="ds-pill">{i18n::t("matches.more_filters")}</summary>
                        <div class="ds-pills">
                            {
                                let set = move |k: &'static str, v: String| set_param_url.with_value(|f| f(k, v));
                                // i18n-ignore
                                view! { <SearchSelect id="dl-anyhero" clear_label=i18n::t("matches.clear_any_hero") style="width: 190px" placeholder=i18n::t("matches.any_hero_placeholder") options=hero_options
                                    // i18n-ignore
                                    value=Signal::derive(move || filter.with(|f| f.hero.clone())) on_change=move |v| set("hero", v) /> }
                            }
                            <select class="ds-input" aria-label=i18n::t("matches.stat_aria") prop:value=move || stat.get().to_string() on:change=move |e| {
                                let next = event_target_value(&e);
                                let Some(&(next, _)) = SEARCH_STATS.iter().find(|(k, _)| *k == next) else { return };
                                let prev = stat.get_untracked();
                                stat.set(next);
                                // i18n-ignore
                                let (lo, hi) = filter.with_untracked(|f| (f.bound(&format!("min_{prev}")), f.bound(&format!("max_{prev}"))));
                                if !lo.is_empty() || !hi.is_empty() {
                                    set_params_url.with_value(|f| f(vec![
                                        // i18n-ignore
                                        (format!("min_{prev}"), String::new()),
                                        // i18n-ignore
                                        (format!("max_{prev}"), String::new()),
                                        // i18n-ignore
                                        (format!("min_{next}"), lo),
                                        // i18n-ignore
                                        (format!("max_{next}"), hi),
                                    ]));
                                }
                            }>
                                {SEARCH_STATS.iter().map(|&(k, label)| view! { <option value=k selected=move || stat.get() == k>{i18n::tk(label)}</option> }).collect_view()}
                            </select>
                            {[
                                // i18n-ignore
                                ("min", "≥ "),
                                // i18n-ignore
                                ("max", "≤ "),
                            ].into_iter().map(|(side, sym)| view! {
                                <label>{sym}
                                    <input type="number" min="0" class="ds-input" style="width: 90px"
                                        // i18n-ignore
                                        prop:value=move || filter.with(|f| f.bound(&format!("{side}_{}", stat.get())))
                                        // i18n-ignore
                                        on:change=move |e| set_param_url.with_value(|f| f(&format!("{side}_{}", stat.get_untracked()), event_target_value(&e))) />
                                </label>
                            }).collect_view()}
                            <span class="ds-sep"></span>
                            {[
                                // i18n-ignore
                                ("min_len", true),
                                // i18n-ignore
                                ("max_len", false),
                            ].into_iter().map(|(k, is_min)| view! {
                                <label>{if is_min { i18n::t("matches.length_min_prefix") } else { "≤ ".to_string() }}
                                    <input type="number" min="0" class="ds-input" style="width: 70px"
                                        prop:value=move || filter.with(|f| if is_min { f.min_len.clone() } else { f.max_len.clone() })
                                        on:change=move |e| set_param_url.with_value(|f| f(k, event_target_value(&e))) />
                                </label>
                            }).collect_view()}
                            {i18n::t("matches.min_suffix")}
                        </div>
                        <div class="ds-more-players">
                            // i18n-ignore
                            <Picker label=i18n::t("matches.played_with") on_pick=Callback::new(move |t: String| set_param_url.with_value(|f| f("with", t))) />
                            // i18n-ignore
                            <Picker label=i18n::t("matches.played_against") on_pick=Callback::new(move |t: String| set_param_url.with_value(|f| f("against", t))) />
                        </div>
                    </details>
                    {move || {
                        let c = chips();
                        (!c.is_empty()).then(|| view! {
                            <div class="ds-chips">
                                {c.into_iter().map(|(k, label)| view! {
                                    <span class="ds-chip text">{label.clone()}" "
                                        <button type="button" aria-label=i18n::t_args("matches.remove_chip", &[("label", label.as_str())])
                                            on:click=move |_| set_param_url.with_value(|f| f(&k, String::new()))>"✕"</button>
                                    </span>
                                }).collect_view()}
                            </div>
                        })
                    }}
                </div>
            </header>

            <section class="ds-sec" style="margin-top: 26px">
                {move || (refreshing() && issue().is_none()).then(|| view! {
                    <div class="ds-loading" role="status"><crate::loading::ActivityText label=i18n::t("loading.refresh") /></div>
                })}
                {move || loading().then(|| view! { <LoadingBlock label=i18n::t("loading.archive") shape=Shape::List /> })}
                {move || (total() == Some(0) && issue().is_none()).then(|| view! { <div class="ds-empty">{i18n::t("matches.empty")}</div> })}
                <div class="ds-mlist">
                    <For each=list key=|m| m.id children=move |m| {
                        let own = archive_player(&m);
                        let (hero, win, award) = (
                            own.and_then(|p| p.hero.clone()),
                            own.and_then(|p| p.win),
                            own.and_then(|p| p.award.clone()),
                        );
                        let aw = award_label(award.as_deref());
                        let cls = match win {
                            // i18n-ignore
                            Some(true) => "ds-mrow w",
                            // i18n-ignore
                            Some(false) => "ds-mrow l",
                            // i18n-ignore
                            None => "ds-mrow ",
                        };
                        let map = m.map.clone().unwrap_or_default();
                        let style = if has_map_art(&map) { map_art(&map) } else { String::new() };
                        let id = m.id;
                        let tone = match win { Some(true) => Tone::Pick, Some(false) => Tone::Loss, None => Tone::Plain };
                        let hero_lbl = hero.clone();
                        let winner = m.winner;
                        view! {
                            <Link to=format!("/match/{id}") class=cls.to_string() style=style>
                                <span class="when">{net::fmt_time(m.played_at.as_deref())}</span>
                                <span><ModeTag mode=m.mode short=true /></span>
                                {match hero { Some(h) => view! { <Portrait hero=h size=40 tone=tone /> }.into_any(), None => view! { <span></span> }.into_any() }}
                                <span class="what">
                                    <span class="map">{move || if map.is_empty() { "—".to_string() } else { map_labels.with(|ml| ml.label(&map)) }}</span>
                                    <span class="hero">{move || hero_lbl.as_deref().map(|h| dim.with(|d| d.label(h))).unwrap_or_else(|| {
                                        let side = match winner {
                                            Some(0) => i18n::t("side.blue"),
                                            Some(1) => i18n::t("side.red"),
                                            _ => "?".to_string(),
                                        };
                                        i18n::t_args("matches.team_wins", &[("side", side.as_str())])
                                    })}</span>
                                </span>
                                <span style="display: flex; gap: 6px">
                                    {win.map(|w| view! { <span class=format!("ds-tag {}", if w { "win" } else { "loss" })>{if w { i18n::t("result.win") } else { i18n::t("result.loss") }}</span> })}
                                    {aw.filter(|a| a.mvp).map(|_| view! { <span class="ds-tag mvp">{i18n::t("award.mvp_badge")}</span> })}
                                </span>
                                <span class="len">{format!("{} ›", fmt_dur(m.length))}</span>
                            </Link>
                        }
                    } />
                </div>
                {move || (more_busy() && total().is_some()).then(|| view! {
                    <LoadingBlock label=i18n::t("loading.more") shape=Shape::List rows=2 indicator=false />
                })}
                {move || issue().map(|issue| {
                    let (message, action, restart) = match issue {
                        PageIssue::Failed(e) => (match e.as_str() {
                            // i18n-ignore
                            "perspective_required" | "bad_filter" => error_text(&e, &[]),
                            code => {
                                let e = error_text(code, &[]);
                                i18n::t_args("matches.load_error", &[("error", e.as_str())])
                            }
                        }, i18n::t("common.retry"), false),
                        PageIssue::NoProgress { .. } => (i18n::t("matches.no_progress"), i18n::t("matches.reload_results"), true),
                    };
                    view! {
                        <div class="ds-empty" role="status">{message} " "
                            <button type="button" class="ds-btn" on:click=move |_| if restart { reload() } else { load_more() }>{action}</button>
                        </div>
                    }
                })}
                <Show when=move || has_more() && !matches!(issue(), Some(PageIssue::Failed(_)))>
                    <div style="display: flex; justify-content: center; margin-top: 14px">
                        <button type="button" class="ds-btn" disabled=more_busy on:click=move |_| load_more()>
                            {move || more_busy().then(|| view! { <crate::loading::ActivityText label=i18n::t("loading.more") /> })}
                            {move || (!more_busy()).then(|| i18n::t("matches.load_more"))}
                        </button>
                    </div>
                </Show>
            </section>
        </div>
    }
}
