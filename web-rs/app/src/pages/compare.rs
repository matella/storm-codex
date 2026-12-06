//! Head to head: two players side by side and the games they shared (spec
//! `docs/specs/2026-11-17-local-insights-design.md`, F6). `?a=<toon>&b=<toon>` in the URL.

use crate::loading::{LoadingBlock, Shape};
use leptos::{prelude::*, task::spawn_local};
use leptos_router::{
    hooks::{use_location, use_navigate},
    NavigateOptions,
};
use storm_web_core::{
    insights::{pct, Card, Compare},
    net,
    players::PlayerSearch,
    route::{query_value, uri_component},
};

use crate::ui::{fetch_reference, use_dim, use_maps, Link, Portrait, SecHead};

/// Name field + "Find" → a list of accounts to pick from. Never picks the first hit on its own.
#[component]
pub(crate) fn Picker(label: &'static str, on_pick: Callback<String>) -> impl IntoView {
    let q = RwSignal::new(String::new());
    let hits = RwSignal::new(None::<Result<PlayerSearch, String>>);
    let searching = RwSignal::new(false);
    let generation = StoredValue::new(0_u64);
    let edit = move |event| {
        generation.update_value(|n| *n = n.wrapping_add(1));
        q.set(event_target_value(&event));
        hits.set(None);
        searching.set(false);
    };
    let find = move || {
        let text = q.get_untracked();
        if text.trim().chars().count() < 2 || searching.get_untracked() {
            return;
        }
        searching.set(true);
        let request = generation.get_value();
        spawn_local(async move {
            let url = format!(
                "/api/players/search?q={}&limit=8",
                uri_component(text.trim())
            );
            let result = net::get_json::<PlayerSearch>(&url).await;
            if generation.try_get_value() == Some(request) {
                hits.set(Some(result));
                searching.set(false);
            }
        });
    };
    view! {
        <div class="ds-panel">
            <span class="ds-label">{label}</span>
            <div class="ds-filterbar">
                <input class="ds-input" aria-label=label placeholder="player name" prop:value=move || q.get()
                    on:input=edit
                    on:keydown=move |e| if e.key() == "Enter" { find() } />
                <button type="button" class="ds-pill" disabled=move || searching.get() on:click=move |_| find()>
                    {move || searching.get().then(|| view! { <crate::loading::ActivityText label=storm_web_core::i18n::t("loading.players") /> })}
                    {move || (!searching.get()).then_some("Find")}
                </button>
            </div>
            {move || hits.get().map(|result| match result {
                Err(_) => view! { <div role="status" class="ds-empty">{storm_web_core::i18n::t("search.players_failed")}</div> }.into_any(),
                Ok(h) if h.hits.is_empty() => view! { <div class="ds-empty">"No player found."</div> }.into_any(),
                Ok(h) => h.hits.into_iter().map(|p| {
                    let t = p.toon.clone();
                    view! {
                        <button type="button" class="ds-kv nexus-player-hit" on:click=move |_| { hits.set(None); on_pick.run(t.clone()) }>
                            <span>{p.name.clone().unwrap_or(p.matched_name.clone())}</span>
                            <span class="ds-num">{format!("{} games", p.games)}</span>
                        </button>
                    }
                }).collect_view().into_any()
            })}
        </div>
    }
}

#[component]
fn PlayerCard(c: Card) -> impl IntoView {
    let dim = use_dim();
    let wr = pct(c.wins, c.games);
    let name = c.name.clone().unwrap_or_else(|| c.toon.clone());
    view! {
        <div class="ds-panel">
            <div class="ds-kicker"><Link to=format!("/player/{}", uri_component(&c.toon))>{name}</Link>
                " · "<Link to=format!("/matches?with={}", uri_component(&c.toon))>"your games with ›"</Link>
                " · "<Link to=format!("/matches?against={}", uri_component(&c.toon))>"against ›"</Link></div>
            <div class="ds-statline">
                <div class="ds-stat"><span class="ds-label">"Win rate"</span><strong>{wr}<span>"%"</span></strong><small>{format!("{}–{} · {} games", c.wins, c.games.saturating_sub(c.wins), c.games)}</small></div>
                <div class="ds-stat"><span class="ds-label">"Avg K / D / A"</span><strong>
                    {c.kills.map_or("—".into(), |v| v.to_string())}<span>"/"</span>
                    {c.deaths.map_or("—".into(), |v| v.to_string())}<span>"/"</span>
                    {c.assists.map_or("—".into(), |v| v.to_string())}
                </strong></div>
            </div>
            <div class="ds-chips" style="margin-top: 12px">
                {c.heroes.into_iter().map(|h| {
                    let hero_key = h.hero.clone();
                    let rate = pct(h.wins, h.games);
                    let games = h.games;
                    view! {
                        <span class="ds-chip"><Portrait hero=h.hero size=24 />{move || format!(" {} · {}g · {}%", dim.with(|d| d.label(&hero_key)), games, rate)}</span>
                    }
                }).collect_view()}
            </div>
        </div>
    }
}

#[component]
pub fn ComparePage() -> impl IntoView {
    let dim = use_dim();
    let map_labels = use_maps();
    let loc = use_location();
    let nav = StoredValue::new_local(use_navigate());
    let a = Signal::derive(move || query_value(&loc.search.get(), "a").filter(|s| !s.is_empty()));
    let b = Signal::derive(move || query_value(&loc.search.get(), "b").filter(|s| !s.is_empty()));
    let set = move |key: &'static str, toon: String| {
        let (mut na, mut nb) = (a.get_untracked(), b.get_untracked());
        if key == "a" {
            na = Some(toon)
        } else {
            nb = Some(toon)
        }
        let q = format!(
            "/compare?a={}&b={}",
            uri_component(&na.unwrap_or_default()),
            uri_component(&nb.unwrap_or_default())
        );
        nav.with_value(|n| {
            n(
                &q,
                NavigateOptions {
                    replace: true,
                    ..Default::default()
                },
            )
        });
    };
    let data = fetch_reference::<Compare>(move || match (a.get(), b.get()) {
        (Some(a), Some(b)) => format!(
            "/api/compare?a={}&b={}",
            uri_component(&a),
            uri_component(&b)
        ),
        // nothing picked yet: a cheap 400 from the API (the page shows a prompt, not the error)
        _ => "/api/compare".to_string(),
    });
    view! {
        <div class="ds-page">
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">"Head to head"</div>
                <h1 class="ds-title" style="cursor: default">"Compare two players"</h1>
                <div class="ds-subtitle" style="cursor: default">"Records, top heroes, and every game they shared."</div>
            </header>
            <section class="ds-sec ds-cmp" style="display: grid; grid-template-columns: 1fr 1fr; gap: 16px">
                <Picker label="Player A" on_pick=Callback::new(move |t| set("a", t)) />
                <Picker label="Player B" on_pick=Callback::new(move |t| set("b", t)) />
            </section>
            {move || {
                if a.get().is_none() || b.get().is_none() {
                    return view! { <div class="ds-empty">"Pick two players to compare."</div> }.into_any();
                }
                match data.get() {
                    None => view! { <LoadingBlock label=storm_web_core::i18n::t("loading.statistics") shape=Shape::Cards /> }.into_any(),
                    Some(Err(e)) => view! { <div class="ds-empty">{format!("Could not compare ({e}).")}</div> }.into_any(),
                    Some(Ok(c)) => {
                        let an = c.a.name.clone().unwrap_or(c.a.toon.clone());
                        let bn = c.b.name.clone().unwrap_or(c.b.toon.clone());
                        let rows = c.shared.into_iter().map(|g| {
                            let won = g.a_win == Some(true);
                            view! {
                                <tr>
                                    <td><Link to=format!("/match/{}", g.match_id)>{net::fmt_time(g.played_at.as_deref())}</Link></td>
                                    <td>{g.map.as_deref().map(|m| map_labels.with(|ml| ml.label(m))).unwrap_or_default()}</td>
                                    <td>{if g.together { "together" } else { "against" }}</td>
                                    <td>{g.a_hero.as_deref().map(|h| dim.with(|d| d.label(h))).unwrap_or_default()}</td>
                                    <td>{g.b_hero.as_deref().map(|h| dim.with(|d| d.label(h))).unwrap_or_default()}</td>
                                    <td class=if won { "ds-us" } else { "ds-them" }>{if g.together { if won { "won" } else { "lost" } } else if won { "A won" } else { "B won" }}</td>
                                </tr>
                            }
                        }).collect_view();
                        view! {
                            <section class="ds-sec" style="display: grid; grid-template-columns: 1fr 1fr; gap: 16px">
                                <PlayerCard c=c.a />
                                <PlayerCard c=c.b />
                            </section>
                            <section class="ds-sec">
                                <SecHead num=1 title="Shared games" />
                                <div class="ds-panel">
                                    <div class="ds-statline">
                                        <div class="ds-stat"><span class="ds-label">"Together"</span><strong>{c.together.wins}<span>"–"</span>{c.together.games.saturating_sub(c.together.wins)}</strong><small>{format!("{} games · {}%", c.together.games, pct(c.together.wins, c.together.games))}</small></div>
                                        <div class="ds-stat"><span class="ds-label">"Against"</span><strong>{c.against.a_wins}<span>"–"</span>{c.against.games.saturating_sub(c.against.a_wins)}</strong><small>{format!("{an} – {bn}")}</small></div>
                                    </div>
                                </div>
                                <div class="ds-panel flush scroll" style="margin-top: 12px">
                                    <table class="ds-table">
                                        <thead><tr><th>"When"</th><th>"Map"</th><th>""</th><th>"A"</th><th>"B"</th><th>"Result"</th></tr></thead>
                                        <tbody>{rows}</tbody>
                                    </table>
                                </div>
                            </section>
                        }.into_any()
                    }
                }
            }}
        </div>
    }
}
