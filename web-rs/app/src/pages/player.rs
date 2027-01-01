//! Player: cover with the portrait of the most played hero, deep analytics filter bar, KPIs,
//! hero pool, roles, battlegrounds, friends & foes, awards, party sizes, per-tier talents,
//! recent games, chat habits, insights and identity tabs.
//! Port of `web/src/pages/Player.tsx` and `PlayerChat.tsx`.

use crate::loading::{LoadingBlock, Shape};
use leptos::prelude::*;
use leptos_router::{
    hooks::{use_location, use_navigate, use_params_map},
    NavigateOptions,
};
use storm_web_core::{
    aggregates::{bar_class, has_map_art, tone, MODES},
    heroes::role_label,
    i18n, net,
    players::{
        fmt_k_or_num, kda_ratio, likely_alias, num_or_blank, num_or_dash, party_size_label, pct,
        pct_share, ChatHabits, Identity, PlayerDeep, PlayerDeepFilter, PlayerDeepPeer, PlayerHero,
        PlayerSummary, PlayerTalents,
    },
    route::{query_value, uri_component},
    session::{award_label, fmt_dur, to_fixed1},
};

use crate::{
    matchui::ModeTag,
    pages::player_identity::PlayerIdentity,
    ui::{
        fetch_json, fetch_reference_json, map_art, pill_class, use_dim, use_maps, Link, Portrait,
        SecHead, Tone,
    },
};

/// Chat habits of an account: measures only, never the text. Nothing when the account is not in the corpus.
#[component]
fn PlayerChat(toon: Signal<String>) -> impl IntoView {
    let data = fetch_json(
        move || format!("/api/players/{}/chat", uri_component(&toon.get())),
        ChatHabits::from_json,
    );
    move || {
        let d = data.get()?.ok()?;
        if !d.enough {
            let count = d.games.to_string();
            return Some(view! { <div class="ds-empty">{i18n::t_args("player.chat_not_enough", &[("count", &count)])}</div> }.into_any());
        }
        let t = d.timing.clone();
        let per_game = to_fixed1(d.per_game);
        let all_share = pct_share(d.all_share);
        Some(view! {
            <div class="ds-panel">
                <div class="ds-statline">
                    <div class="ds-stat"><span class="ds-label">{i18n::t("player.chat_messages")}</span><strong>{d.messages}</strong><small>{i18n::t_args("player.chat_per_game", &[("count", &per_game)])}</small></div>
                    <div class="ds-stat"><span class="ds-label">{i18n::t("player.chat_team")}</span><strong>{pct_share(d.team_share)}</strong><small>{i18n::t_args("player.chat_all", &[("share", &all_share)])}</small></div>
                    <div class="ds-stat"><span class="ds-label">{i18n::t("player.chat_when")}</span><strong>{pct_share(t.early)}<span>"/"</span>{pct_share(t.mid)}<span>"/"</span>{pct_share(t.late)}</strong><small>{i18n::t("player.chat_timing")}</small></div>
                </div>
                {(!d.top_words.is_empty()).then(|| view! {
                    <div class="ds-chips" style="margin-top: 12px">
                        {d.top_words.iter().map(|w| view! { <span class="ds-chip text">{w.word.clone()}" "<em>{format!("×{}", w.count)}</em></span> }).collect_view()}
                    </div>
                })}
            </div>
        }.into_any())
    }
}

/// Insights tab: nemesis, thrown leads, comebacks, deaths outside fights, best and worst maps and heroes
/// (spec `docs/specs/2026-11-17-local-insights-design.md`, F7).
/// Up to three best and three worst, never the same entry in both (a short list is split in two).
fn best_worst(
    list: &[storm_web_core::insights::Ranked],
) -> (
    Vec<storm_web_core::insights::Ranked>,
    Vec<storm_web_core::insights::Ranked>,
) {
    let n = list.len().min(6);
    let best = n.div_ceil(2);
    (
        list.iter().take(best).cloned().collect(),
        list.iter().rev().take(n - best).cloned().collect(),
    )
}

#[component]
fn PlayerInsightsTab(toon: Signal<String>) -> impl IntoView {
    use storm_web_core::insights::{pct as ipct, PlayerInsights, Ranked};
    let dim = use_dim();
    let map_labels = use_maps();
    let data = fetch_reference_json(
        move || format!("/api/players/{}/insights", uri_component(&toon.get())),
        PlayerInsights::from_json,
    );
    let ranked = |list: Vec<Ranked>, link: fn(&str) -> String, label: &dyn Fn(&str) -> String| {
        list.into_iter()
            .map(|r| {
                let to = link(&r.name);
                let shown = label(&r.name);
                let pct_s = r.pct.to_string();
                let games_s = r.games.to_string();
                view! {
                    <div class="ds-kv"><span><Link to=to>{shown}</Link></span>
                        <span class=format!("ds-num wr {}", tone(r.pct as i64))>{i18n::t_args("common.pct_games_short", &[("pct", &pct_s), ("games", &games_s)])}</span></div>
                }
            })
            .collect_view()
    };
    move || {
        let d = match data.get() {
            None => return view! { <LoadingBlock label=i18n::t("loading.player") shape=Shape::Cards /> }.into_any(),
            Some(Err(_)) => {
                return view! { <div class="ds-empty">{i18n::t("player.no_insights")}</div> }
                    .into_any()
            }
            Some(Ok(d)) => d,
        };
        let map_link: fn(&str) -> String = |m| format!("/matches?map={}", uri_component(m));
        let hero_link: fn(&str) -> String = |h| format!("/hero/{}", uri_component(h));
        let (best_maps, worst_maps) = best_worst(&d.maps);
        let (best_heroes, worst_heroes) = best_worst(&d.heroes);
        let games_s = d.games.to_string();
        let thrown_c = d.thrown.count.to_string();
        let thrown_l = d.thrown.losses.to_string();
        let cb_c = d.comebacks.count.to_string();
        let cb_w = d.comebacks.wins.to_string();
        let iso = d.deaths.isolated.to_string();
        let tot = d.deaths.total.to_string();
        view! {
            {d.small_sample.then(|| view! { <div class="ds-empty">{i18n::t_plural("common.small_sample_hint", i64::from(d.games), &[("count", &games_s)])}</div> })}
            <section class="ds-sec">
                <SecHead num=1 title=i18n::t("player.at_a_glance") sub=i18n::t_plural("common.games_count", i64::from(d.games), &[("count", &games_s)]) />
                <div class="ds-panel">
                    <div class="ds-statline">
                        <div class="ds-stat"><span class="ds-label">{i18n::t("player.thrown_leads")}</span><strong>{ipct(d.thrown.count, d.thrown.losses)}<span>"%"</span></strong>
                            <small>{i18n::t_args("player.thrown_detail", &[("count", &thrown_c), ("losses", &thrown_l)])}</small></div>
                        <div class="ds-stat"><span class="ds-label">{i18n::t("player.comebacks")}</span><strong>{ipct(d.comebacks.count, d.comebacks.wins)}<span>"%"</span></strong>
                            <small>{i18n::t_args("player.comebacks_detail", &[("count", &cb_c), ("wins", &cb_w)])}</small></div>
                        <div class="ds-stat"><span class="ds-label">{i18n::t("player.isolated_deaths")}</span><strong>{ipct(d.deaths.isolated, d.deaths.total)}<span>"%"</span></strong>
                            <small>{i18n::t_args("player.isolated_detail", &[("isolated", &iso), ("total", &tot)])}</small></div>
                    </div>
                </div>
            </section>
            <section class="ds-sec">
                <SecHead num=2 title=i18n::t("player.nemesis_title") sub=i18n::t("player.nemesis_sub") />
                <div class="ds-panel flush">
                    {d.nemesis.into_iter().map(|n| {
                        let kills = n.kills.to_string();
                        let games = n.games.to_string();
                        view! {
                            <div class="ds-kv"><span><Link to=format!("/player/{}", uri_component(&n.toon))>{n.name.clone().unwrap_or(n.toon.clone())}</Link></span>
                                <span class="ds-num">{i18n::t_args("player.nemesis_kills", &[("kills", &kills), ("games", &games)])}</span></div>
                        }
                    }).collect_view()}
                </div>
            </section>
            <section class="ds-sec">
                <SecHead num=3 title=i18n::t("nav.maps") sub=i18n::t("player.maps_sub") />
                <div class="ds-panel flush">
                    <div class="ds-kv"><span class="ds-label">{i18n::t("common.best")}</span><span></span></div>
                    {ranked(best_maps, map_link, &|m| map_labels.with(|ml| ml.label(m)))}
                    <div class="ds-kv"><span class="ds-label">{i18n::t("common.worst")}</span><span></span></div>
                    {ranked(worst_maps, map_link, &|m| map_labels.with(|ml| ml.label(m)))}
                </div>
            </section>
            <section class="ds-sec">
                <SecHead num=4 title=i18n::t("nav.heroes") sub=i18n::t("player.heroes_sub") />
                <div class="ds-panel flush">
                    <div class="ds-kv"><span class="ds-label">{i18n::t("common.best")}</span><span></span></div>
                    {ranked(best_heroes, hero_link, &|h| dim.with(|d| d.label(h)))}
                    <div class="ds-kv"><span class="ds-label">{i18n::t("common.worst")}</span><span></span></div>
                    {ranked(worst_heroes, hero_link, &|h| dim.with(|d| d.label(h)))}
                </div>
            </section>
        }.into_any()
    }
}

#[component]
fn PeerList(peers: Vec<PlayerDeepPeer>, empty: String) -> impl IntoView {
    if peers.is_empty() {
        return view! { <div class="ds-empty">{empty}</div> }.into_any();
    }
    view! {
        <div class="ds-panel flush scroll">
            <table class="ds-table">
                <thead>
                    <tr>
                        <th>{i18n::t("nav.player")}</th>
                        <th>{i18n::t("common.games")}</th>
                        <th>{i18n::t("player.col_record")}</th>
                        <th>{i18n::t("common.win_rate")}</th>
                    </tr>
                </thead>
                <tbody>
                    {peers.into_iter().map(|peer| {
                        let p = pct(peer.wins, peer.games);
                        let label = peer.name.clone().unwrap_or_else(|| peer.toon.clone());
                        let last = peer.last_seen.as_deref().map(|s| net::fmt_date_short(Some(s))).unwrap_or_default();
                        view! {
                            <tr>
                                <td>
                                    <Link to=format!("/player/{}", uri_component(&peer.toon))>{label}</Link>
                                    {(!last.is_empty()).then(|| view! { <small class="ds-num" style="display: block; opacity: 0.7">{last}</small> })}
                                </td>
                                <td class="ds-num">{peer.games}</td>
                                <td class="ds-num">{format!("{}–{}", peer.wins, peer.games.saturating_sub(peer.wins))}</td>
                                <td>
                                    <div class="ds-cell">
                                        <span class=format!("wr {}", tone(p))>{format!("{p}%")}</span>
                                        <i class=bar_class(tone(p))><b style=format!("width: {p}%")></b></i>
                                    </div>
                                </td>
                            </tr>
                        }
                    }).collect_view()}
                </tbody>
            </table>
        </div>
    }.into_any()
}

#[component]
fn PlayerTalentsSection(
    toon: Signal<String>,
    filter: RwSignal<PlayerDeepFilter>,
    hero_choice: RwSignal<String>,
    heroes: Vec<PlayerHero>,
) -> impl IntoView {
    let dim = use_dim();
    let talents_data = fetch_reference_json(
        move || {
            let mut f = filter.get();
            let chosen = hero_choice.get();
            if !chosen.is_empty() {
                f.hero = chosen;
            }
            let qs = f.query_string();
            let base = format!("/api/players/{}/talents", uri_component(&toon.get()));
            if qs.is_empty() {
                base
            } else {
                // i18n-ignore
                format!("{base}?{qs}")
            }
        },
        PlayerTalents::from_json,
    );
    let hero_options = StoredValue::new(heroes);
    view! {
        <section class="ds-sec" id="player-talents">
            <SecHead num=8 title=i18n::t("player.talents_title") sub=i18n::t("player.talents_sub") />
            <div class="ds-filterbar" style="margin-bottom: 12px">
                <select class="ds-input" aria-label=i18n::t("player.talents_hero_aria")
                    prop:value=move || {
                        let c = hero_choice.get();
                        if !c.is_empty() { c } else { filter.with(|f| f.hero.clone()) }
                    }
                    on:change=move |e| hero_choice.set(event_target_value(&e))>
                    <option value="">{i18n::t("player.all_heroes")}</option>
                    {hero_options.with_value(|list| list.iter().map(|h| {
                        let key = h.hero.clone();
                        let key2 = key.clone();
                        let label = format!("{} ({})", dim.with(|dm| dm.label(&key)), h.games);
                        view! { <option value=key2>{label}</option> }
                    }).collect_view())}
                </select>
            </div>
            {move || match talents_data.get() {
                None => view! { <LoadingBlock label=i18n::t("loading.player") shape=Shape::Cards /> }.into_any(),
                Some(Err(_)) => view! { <div class="ds-empty">{i18n::t("player.talents_empty")}</div> }.into_any(),
                Some(Ok(pt)) if pt.tiers.is_empty() || pt.games == 0 => {
                    view! { <div class="ds-empty">{i18n::t("player.talents_empty")}</div> }.into_any()
                }
                Some(Ok(pt)) => {
                    view! {
                        <div class="ds-talent-tiers">
                            {pt.tiers.into_iter().filter(|t| !t.talents.is_empty()).map(|tier| {
                                let tier_s = tier.tier.to_string();
                                let total = tier.total_picks;
                                view! {
                                    <div class="ds-panel" style="margin-bottom: 10px">
                                        <div class="ds-kicker" style="margin-bottom: 8px">{i18n::t_args("match.tier_label", &[("tier", &tier_s)])}</div>
                                        <div class="ds-talent-list">
                                            {tier.talents.into_iter().map(|row| {
                                                let pick_pct = row.pick_rate.round() as i64;
                                                let wr_pct = row.win_rate.round() as i64;
                                                let pick_s = to_fixed1(row.pick_rate);
                                                let wr_s = to_fixed1(row.win_rate);
                                                let picks_s = row.picks.to_string();
                                                let total_s = total.to_string();
                                                view! {
                                                    <div class="ds-kv">
                                                        <span>
                                                            <strong>{row.name}</strong>
                                                            <small class="ds-num" style="margin-left: 8px; opacity: 0.7">{i18n::t_args("player.talent_picks_count", &[("picks", &picks_s), ("total", &total_s)])}</small>
                                                        </span>
                                                        <span class="ds-cell">
                                                            <i class="ds-bar" style="width: 72px"><b style=format!("width: {pick_pct}%")></b></i>
                                                            <span class=format!("ds-num wr {}", tone(wr_pct))>{i18n::t_args("player.talent_pick_wr", &[("pick", &pick_s), ("wr", &wr_s)])}</span>
                                                        </span>
                                                    </div>
                                                }
                                            }).collect_view()}
                                        </div>
                                    </div>
                                }
                            }).collect_view()}
                        </div>
                    }.into_any()
                }
            }}
        </section>
    }
}

#[component]
pub fn Player() -> impl IntoView {
    let params = use_params_map();
    // i18n-ignore
    let toon = Signal::derive(move || params.read().get("toon").unwrap_or_default());
    let loc = use_location();
    let nav = StoredValue::new_local(use_navigate());
    let dim = use_dim();
    let map_labels = use_maps();
    let data = fetch_reference_json(
        move || format!("/api/players/{}", uri_component(&toon.get())),
        PlayerSummary::from_json,
    );
    // loaded apart from the summary (linked accounts are slower)
    let identity = fetch_json(
        move || format!("/api/players/{}/identity", uri_component(&toon.get())),
        Identity::from_json,
    );
    let deep_filter = RwSignal::new(PlayerDeepFilter::default());
    let talent_hero = RwSignal::new(String::new());
    let seen_maps = RwSignal::new(Vec::<String>::new());
    let deep = fetch_reference_json(
        move || {
            let qs = deep_filter.get().query_string();
            let base = format!("/api/players/{}/deep", uri_component(&toon.get()));
            if qs.is_empty() {
                base
            } else {
                // i18n-ignore
                format!("{base}?{qs}")
            }
        },
        PlayerDeep::from_json,
    );
    // Remember all maps seen on the unfiltered deep load so selecting one map keeps the others selectable.
    Effect::new(move |_| {
        if let Some(Ok(d)) = deep.get() {
            if deep_filter.with_untracked(|f| f.map.is_empty()) && !d.maps.is_empty() {
                let mut list: Vec<String> = d.maps.iter().map(|m| m.map.clone()).collect();
                list.sort();
                list.dedup();
                if seen_maps.with_untracked(|cur| *cur != list) {
                    seen_maps.set(list);
                }
            }
        }
    });
    // Reset filters when navigating to a different player (skip initial mount so /deep isn't fetched twice).
    Effect::new(move |prev: Option<()>| {
        toon.track();
        if prev.is_some() {
            if deep_filter.with_untracked(|f| *f != PlayerDeepFilter::default()) {
                deep_filter.set(PlayerDeepFilter::default());
            }
            if talent_hero.with_untracked(|s| !s.is_empty()) {
                talent_hero.set(String::new());
            }
            if seen_maps.with_untracked(|v| !v.is_empty()) {
                seen_maps.set(Vec::new());
            }
        }
    });
    let all_heroes = RwSignal::new(false);
    // i18n-ignore
    let identity_tab = move || query_value(&loc.search.get(), "tab").as_deref() == Some("identity");
    // i18n-ignore
    let insights_tab = move || query_value(&loc.search.get(), "tab").as_deref() == Some("insights");
    let go = move |to: String, replace: bool| {
        nav.with_value(|nav| {
            nav(
                &to,
                NavigateOptions {
                    replace,
                    ..Default::default()
                },
            )
        })
    };
    view! {
        <div class="ds-page">
            {move || match data.get() {
                None => view! { <LoadingBlock label=i18n::t("loading.player") shape=Shape::Cards /> }.into_any(),
                Some(Err(_)) => view! {
                    <div class="ds-empty" style="margin-top: 24px">{i18n::t("player.not_found")}<Link to="/matches">{i18n::t("player.back_to_matches")}</Link></div>
                }.into_any(),
                Some(Ok(d)) => {
                    let tk = toon.get();
                    let main = d.heroes.first().map(|h| h.hero.clone());
                    let wr = pct(d.wins, d.matches);
                    let ratio = kda_ratio(d.avg_takedowns, d.avg_deaths);
                    let max_g = d.heroes.first().map_or(1, |h| h.games);
                    let others: Vec<String> = d.names.iter().filter(|n| Some(*n) != d.name.as_ref()).cloned().collect();
                    let ring = dim.with(|dm| dm.ring(main.as_deref()));
                    let ident_link = format!("/player/{}?tab=identity", uri_component(&tk));
                    let ident_link_alias = ident_link.clone();
                    let base_path = format!("/player/{}", uri_component(&tk));
                    let (bp, ip) = (base_path.clone(), ident_link.clone());
                    let ins_link = format!("/player/{}?tab=insights", uri_component(&tk));
                    let cmp_link = format!("/compare?a={}", uri_component(&tk));
                    let wins_s = d.wins.to_string();
                    let losses_s = (d.matches - d.wins).to_string();
                    let matches_s = d.matches.to_string();
                    let apm_games_s = d.apm_games.to_string();
                    let hero_list_for_filter = d.heroes.clone();
                    let hero_list_for_talents = d.heroes.clone();
                    // Default the talent selector to the player's main hero when untouched.
                    if talent_hero.with_untracked(String::is_empty) {
                        if let Some(m) = main.clone() {
                            talent_hero.set(m);
                        }
                    }
                    view! {
                        <header class="ds-hhead" style=format!("--ring: {ring}")>
                            {main.clone().map(|h| view! { <Portrait hero=h size=160 class="xl" /> })}
                            <div class="ds-hhead-txt">
                                <div class="ds-kicker">{i18n::t_args("player.kicker", &[("toon", &d.toon)])}</div>
                                <h1 class="ds-title" style="cursor: default">{d.name.clone().unwrap_or_else(|| d.toon.clone())}</h1>
                                {(!others.is_empty()).then(|| {
                                    let names_list = others.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                                    let extra = (others.len().saturating_sub(3)).to_string();
                                    view! {
                                        <div class="ds-subtitle" style="cursor: default">
                                            {i18n::t_args("player.also_seen_as", &[("names", &names_list)])}
                                            {(others.len() > 3).then(|| view! { " "<Link to=ident_link.clone()>{i18n::t_args("player.more_names", &[("count", &extra)])}</Link> })}
                                        </div>
                                    }
                                })}
                                {move || identity.get().and_then(Result::ok).and_then(|i| likely_alias(&i)).map(|a| {
                                    let alias_name = a.name.clone().unwrap_or(a.toon.clone());
                                    view! {
                                        <div class="ds-subtitle" style="cursor: default"><Link to=ident_link_alias.clone()>{i18n::t_args("player.also_plays_as", &[("name", &alias_name)])}</Link></div>
                                    }
                                })}
                                <div class="ds-statline" style="margin-top: 16px">
                                    <div class="ds-stat"><span class="ds-label">{i18n::t("common.win_rate")}</span><strong>{wr}<span>"%"</span></strong><small>{i18n::t_args("common.record_games", &[("wins", &wins_s), ("losses", &losses_s), ("games", &matches_s)])}</small></div>
                                    <div class="ds-stat"><span class="ds-label">{i18n::t("common.avg_kdt")}</span><strong>{num_or_dash(d.avg_kills)}<span>"/"</span>{num_or_dash(d.avg_deaths)}<span>"/"</span>{num_or_dash(d.avg_takedowns)}</strong><small>{i18n::t_args("common.kda_ratio_value", &[("ratio", &ratio)])}</small></div>
                                    <div class="ds-stat"><span class="ds-label">{i18n::t("player.avg_apm")}</span><strong>{num_or_dash(d.avg_apm)}</strong><small>{if d.apm_games > 0 { i18n::t_args("player.apm_measured", &[("count", &apm_games_s)]) } else { i18n::t("player.reprocess_pending") }}</small></div>
                                    <div class="ds-stat"><span class="ds-label">{i18n::t("nav.heroes")}</span><strong>{d.heroes.len()}</strong><small>{main.as_deref().map(|m| { let m = dim.with(|dm| dm.label(m)); i18n::t_args("player.main_hero", &[("hero", &m)]) }).unwrap_or_default()}</small></div>
                                </div>
                            </div>
                        </header>

                        <nav class="ds-nav" aria-label=i18n::t("player.sections_aria")>
                            <a class=move || if identity_tab() || insights_tab() { None } else { Some("map") } href="?" on:click=move |e| { if !e.default_prevented() { e.prevent_default(); go(bp.clone(), false); } }>{i18n::t("nav.stats")}</a>
                            <a class=move || if insights_tab() { Some("map") } else { None } href="?tab=insights" on:click=move |e| { if !e.default_prevented() { e.prevent_default(); go(ins_link.clone(), false); } }>{i18n::t("player.tab_insights")}</a>
                            <a class=move || if identity_tab() { Some("map") } else { None } href="?tab=identity" on:click=move |e| { if !e.default_prevented() { e.prevent_default(); go(ip.clone(), false); } }>{i18n::t("player.tab_identity")}</a>
                            <Link to=cmp_link>{i18n::t("player.compare_link")}</Link>
                            <Link to=format!("/matches?with={}", uri_component(&tk))>{i18n::t("player.games_with_link")}</Link>
                            <Link to=format!("/matches?against={}", uri_component(&tk))>{i18n::t("player.games_against_link")}</Link>
                        </nav>
                        {move || if identity_tab() {
                            view! { <PlayerIdentity toon=toon data=identity /> }.into_any()
                        } else if insights_tab() {
                            view! { <PlayerInsightsTab toon=toon /> }.into_any()
                        } else {
                            let heroes = StoredValue::new(d.heroes.clone());
                            let filter_heroes = StoredValue::new(hero_list_for_filter.clone());
                            let n_heroes = d.heroes.len();
                            let recent = d.recent.clone();
                            let talents_heroes = hero_list_for_talents.clone();
                            view! {
                                <div class="ds-filterbar" style="margin-top: 16px">
                                    {MODES.iter().map(|&(label, m)| view! {
                                        <button type="button"
                                            class=move || pill_class(deep_filter.with(|f| f.mode == m))
                                            aria-pressed=move || deep_filter.with(|f| f.mode == m).to_string()
                                            on:click=move |_| deep_filter.update(|f| f.mode = m)>
                                            {i18n::tk(label)}
                                        </button>
                                    }).collect_view()}
                                    <span class="ds-sep"></span>
                                    <select class="ds-input" aria-label=i18n::t("player.filter_map_aria")
                                        prop:value=move || deep_filter.with(|f| f.map.clone())
                                        on:change=move |e| deep_filter.update(|f| f.map = event_target_value(&e))>
                                        <option value="">{i18n::t("player.all_maps")}</option>
                                        {move || seen_maps.get().into_iter().map(|m| {
                                            let label = map_labels.with(|ml| ml.label(&m));
                                            view! { <option value=m>{label}</option> }
                                        }).collect_view()}
                                    </select>
                                    <select class="ds-input" aria-label=i18n::t("player.filter_hero_aria")
                                        prop:value=move || deep_filter.with(|f| f.hero.clone())
                                        on:change=move |e| {
                                            let v = event_target_value(&e);
                                            if !v.is_empty() {
                                                talent_hero.set(v.clone());
                                            }
                                            deep_filter.update(|f| f.hero = v);
                                        }>
                                        <option value="">{i18n::t("player.all_heroes")}</option>
                                        {filter_heroes.with_value(|list| list.iter().map(|h| {
                                            let k = h.hero.clone();
                                            let label = dim.with(|dm| dm.label(&k));
                                            view! { <option value=k>{label}</option> }
                                        }).collect_view())}
                                    </select>
                                    <label>{i18n::t("filter.from")}<input type="date" class="ds-input"
                                        prop:value=move || deep_filter.with(|f| f.from.clone())
                                        on:input=move |e| deep_filter.update(|f| f.from = event_target_value(&e)) /></label>
                                    <label>{i18n::t("filter.to")}<input type="date" class="ds-input"
                                        prop:value=move || deep_filter.with(|f| f.to.clone())
                                        on:input=move |e| deep_filter.update(|f| f.to = event_target_value(&e)) /></label>
                                    <Show when=move || deep_filter.with(PlayerDeepFilter::is_active)>
                                        <button type="button" class="ds-pill" on:click=move |_| deep_filter.set(PlayerDeepFilter::default())>{i18n::t("filter.reset")}</button>
                                    </Show>
                                </div>

                                {move || match deep.get() {
                                    None => view! { <LoadingBlock label=i18n::t("loading.player") shape=Shape::Cards /> }.into_any(),
                                    Some(Err(_)) => view! { <div class="ds-empty" style="margin-top: 12px">{i18n::t("error.db")}</div> }.into_any(),
                                    Some(Ok(dp)) => {
                                        let s = &dp.summary;
                                        let swr = pct(s.wins, s.games);
                                        let skda = to_fixed1((s.kills + s.assists) / s.deaths.max(1.0));
                                        let wins_s = s.wins.to_string();
                                        let losses_s = s.games.saturating_sub(s.wins).to_string();
                                        let games_s = s.games.to_string();
                                        let mvp_s = s.mvp_count.to_string();
                                        let mvp_rate = to_fixed1(s.mvp_rate);
                                        view! {
                                            <section class="ds-sec">
                                                <SecHead num=1 title=i18n::t("player.summary_title") sub=i18n::t("player.summary_sub") />
                                                <div class="ds-panel">
                                                    <div class="ds-statline">
                                                        <div class="ds-stat"><span class="ds-label">{i18n::t("common.games")}</span><strong>{s.games}</strong><small>{i18n::t_args("common.record_games", &[("wins", &wins_s), ("losses", &losses_s), ("games", &games_s)])}</small></div>
                                                        <div class="ds-stat"><span class="ds-label">{i18n::t("common.win_rate")}</span><strong class=format!("wr {}", tone(swr))>{swr}<span>"%"</span></strong></div>
                                                        <div class="ds-stat"><span class="ds-label">{i18n::t("player.col_kda")}</span><strong>{format!("{}/{}/{}", to_fixed1(s.kills), to_fixed1(s.deaths), to_fixed1(s.assists))}</strong><small>{i18n::t_args("player.avg_kda_ratio", &[("ratio", &skda)])}</small></div>
                                                        <div class="ds-stat"><span class="ds-label">{i18n::t("stat.hero_damage")}</span><strong>{fmt_k_or_num(s.avg_hero_dmg)}</strong></div>
                                                        <div class="ds-stat"><span class="ds-label">{i18n::t("stat.siege_damage")}</span><strong>{fmt_k_or_num(s.avg_siege_dmg)}</strong></div>
                                                        <div class="ds-stat"><span class="ds-label">{i18n::t("stat.healing")}</span><strong>{fmt_k_or_num(s.avg_healing)}</strong></div>
                                                        <div class="ds-stat"><span class="ds-label">{i18n::t("stat.xp")}</span><strong>{fmt_k_or_num(s.avg_xp)}</strong></div>
                                                        <div class="ds-stat"><span class="ds-label">{i18n::t("stat.apm")}</span><strong>{num_or_dash(s.avg_apm)}</strong></div>
                                                        <div class="ds-stat"><span class="ds-label">{i18n::t("player.mvp_rate")}</span><strong>{mvp_rate}<span>"%"</span></strong><small>{i18n::t_args("player.mvp_count", &[("count", &mvp_s)])}</small></div>
                                                    </div>
                                                </div>
                                            </section>

                                            <section class="ds-sec">
                                                <SecHead num=2 title=i18n::t("heroes.title")>
                                                    {move || if n_heroes > 18 {
                                                        view! { <span class="ds-pill" on:click=move |_| all_heroes.update(|a| *a = !*a)>
                                                            {move || if all_heroes.get() {
                                                                i18n::t("player.top_18")
                                                            } else {
                                                                let n_s = n_heroes.to_string();
                                                                i18n::t_args("common.show_all", &[("count", n_s.as_str())])
                                                            }}
                                                        </span> }.into_any()
                                                    } else {
                                                        i18n::t("player.pool_sub").into_any()
                                                    }}
                                                </SecHead>
                                                <div class="ds-panel">
                                                    <div class="ds-pool">
                                                        {move || heroes.with_value(|list| {
                                                            let count = if all_heroes.get() { list.len() } else { list.len().min(18) };
                                                            list.iter().take(count).map(|h| {
                                                                let p = pct(h.wins, h.games);
                                                                let p_s = p.to_string();
                                                                let g_s = h.games.to_string();
                                                                let hero = h.hero.clone();
                                                                let hero_for_talents = hero.clone();
                                                                let hero_bar_w = ((h.games * 100) as f64 / max_g as f64).round();
                                                                let kda = format!(
                                                                    "{}/{}/{}",
                                                                    num_or_blank(h.avg_kills),
                                                                    num_or_blank(h.avg_deaths),
                                                                    num_or_blank(h.avg_takedowns),
                                                                );
                                                                view! {
                                                                    <div class="ds-poolrow-wrap">
                                                                        <Link to=format!("/hero/{}", uri_component(&hero)) class="ds-poolrow">
                                                                            <Portrait hero=hero.clone() size=34 />
                                                                            <span>{dim.with(|dm| dm.label(&hero))}</span>
                                                                            <i class="ds-bar"><b style=format!("width: {hero_bar_w}%")></b></i>
                                                                            <span class=format!("wr {}", tone(p))>{i18n::t_args("common.pct_games_short", &[("pct", &p_s), ("games", &g_s)])}</span>
                                                                            <em>{kda}</em>
                                                                        </Link>
                                                                        <a href="#player-talents" class="ds-pill ds-poolrow-btn" on:click=move |_| talent_hero.set(hero_for_talents.clone())>{i18n::t("player.view_talents")}</a>
                                                                    </div>
                                                                }
                                                            }).collect_view()
                                                        })}
                                                    </div>
                                                </div>
                                            </section>

                                            <section class="ds-sec">
                                                <SecHead num=3 title=i18n::t("player.roles_title") sub=i18n::t("player.roles_sub") />
                                                <div class="ds-panel flush scroll">
                                                    {if dp.roles.is_empty() {
                                                        view! { <div class="ds-empty">{i18n::t("common.no_data")}</div> }.into_any()
                                                    } else {
                                                        view! {
                                                            <table class="ds-table">
                                                                <thead>
                                                                    <tr>
                                                                        <th>{i18n::t("player.col_role")}</th>
                                                                        <th>{i18n::t("common.games")}</th>
                                                                        <th>{i18n::t("player.col_record")}</th>
                                                                        <th>{i18n::t("common.win_rate")}</th>
                                                                        <th>{i18n::t("player.col_kda")}</th>
                                                                        <th>{i18n::t("stat.hero_damage")}</th>
                                                                        <th>{i18n::t("stat.healing")}</th>
                                                                        <th>{i18n::t("stat.xp")}</th>
                                                                    </tr>
                                                                </thead>
                                                                <tbody>
                                                                    {dp.roles.iter().map(|r| {
                                                                        let p = pct(r.wins, r.games);
                                                                        view! {
                                                                            <tr>
                                                                                <td>{role_label(&r.role)}</td>
                                                                                <td class="ds-num">{r.games}</td>
                                                                                <td class="ds-num">{format!("{}–{}", r.wins, r.games.saturating_sub(r.wins))}</td>
                                                                                <td><div class="ds-cell"><span class=format!("wr {}", tone(p))>{format!("{p}%")}</span><i class=bar_class(tone(p))><b style=format!("width: {p}%")></b></i></div></td>
                                                                                <td class="ds-num">{format!("{}/{}/{}", to_fixed1(r.kills), to_fixed1(r.deaths), to_fixed1(r.assists))}</td>
                                                                                <td class="ds-num">{fmt_k_or_num(r.avg_hero_dmg)}</td>
                                                                                <td class="ds-num">{fmt_k_or_num(r.avg_healing)}</td>
                                                                                <td class="ds-num">{fmt_k_or_num(r.avg_xp)}</td>
                                                                            </tr>
                                                                        }
                                                                    }).collect_view()}
                                                                </tbody>
                                                            </table>
                                                        }.into_any()
                                                    }}
                                                </div>
                                            </section>

                                            <section class="ds-sec">
                                                <SecHead num=4 title=i18n::t("player.maps_title") sub=i18n::t("player.maps_all_sub") />
                                                <div class="ds-panel flush scroll">
                                                    {if dp.maps.is_empty() {
                                                        view! { <div class="ds-empty">{i18n::t("common.no_data")}</div> }.into_any()
                                                    } else {
                                                        view! {
                                                            <table class="ds-table">
                                                                <thead>
                                                                    <tr>
                                                                        <th>{i18n::t("maps.col_map")}</th>
                                                                        <th>{i18n::t("common.games")}</th>
                                                                        <th>{i18n::t("player.col_record")}</th>
                                                                        <th>{i18n::t("common.win_rate")}</th>
                                                                        <th>{i18n::t("player.col_kda")}</th>
                                                                        <th>{i18n::t("trends.col_avg_length")}</th>
                                                                    </tr>
                                                                </thead>
                                                                <tbody>
                                                                    {dp.maps.iter().map(|m| {
                                                                        let p = pct(m.wins, m.games);
                                                                        let label = map_labels.with(|ml| ml.label(&m.map));
                                                                        view! {
                                                                            <tr>
                                                                                <td><Link to=format!("/matches?map={}", uri_component(&m.map))>{label}</Link></td>
                                                                                <td class="ds-num">{m.games}</td>
                                                                                <td class="ds-num">{format!("{}–{}", m.wins, m.games.saturating_sub(m.wins))}</td>
                                                                                <td><div class="ds-cell"><span class=format!("wr {}", tone(p))>{format!("{p}%")}</span><i class=bar_class(tone(p))><b style=format!("width: {p}%")></b></i></div></td>
                                                                                <td class="ds-num">{format!("{}/{}/{}", to_fixed1(m.kills), to_fixed1(m.deaths), to_fixed1(m.assists))}</td>
                                                                                <td class="ds-num">{fmt_dur(m.avg_length)}</td>
                                                                            </tr>
                                                                        }
                                                                    }).collect_view()}
                                                                </tbody>
                                                            </table>
                                                        }.into_any()
                                                    }}
                                                </div>
                                            </section>

                                            <section class="ds-sec">
                                                <SecHead num=5 title=i18n::t("player.friends_foes_title") sub=i18n::t("player.friends_foes_sub") />
                                                <div class="ds-two-col">
                                                    <div>
                                                        <div class="ds-label" style="margin-bottom: 8px">{i18n::t("player.friends_title")}</div>
                                                        <PeerList peers=dp.friends.clone() empty=i18n::t("player.no_friends") />
                                                    </div>
                                                    <div>
                                                        <div class="ds-label" style="margin-bottom: 8px">{i18n::t("player.foes_title")}</div>
                                                        <PeerList peers=dp.foes.clone() empty=i18n::t("player.no_foes") />
                                                    </div>
                                                </div>
                                            </section>

                                            <section class="ds-sec">
                                                <SecHead num=6 title=i18n::t("player.awards_title") sub=i18n::t("player.awards_sub") />
                                                <div class="ds-panel">
                                                    {if dp.awards.is_empty() {
                                                        view! { <div class="ds-empty">{i18n::t("player.no_awards")}</div> }.into_any()
                                                    } else {
                                                        view! {
                                                            <div class="ds-chips">
                                                                {dp.awards.iter().map(|a| {
                                                                    let aw = award_label(Some(&a.award));
                                                                    let (icon, label) = aw.map(|x| (x.icon, x.label)).unwrap_or(("🏅", a.award.clone()));
                                                                    let count_s = a.count.to_string();
                                                                    let rate_s = to_fixed1(a.rate);
                                                                    view! {
                                                                        <span class="ds-chip">
                                                                            <span>{icon}</span>
                                                                            <strong>{label}</strong>
                                                                            <em class="ds-num">{i18n::t_args("player.award_rate", &[("count", &count_s), ("rate", &rate_s)])}</em>
                                                                        </span>
                                                                    }
                                                                }).collect_view()}
                                                            </div>
                                                        }.into_any()
                                                    }}
                                                </div>
                                            </section>

                                            <section class="ds-sec">
                                                <SecHead num=7 title=i18n::t("player.party_title") sub=i18n::t("player.party_sub") />
                                                <div class="ds-panel flush scroll">
                                                    {if dp.party_sizes.is_empty() {
                                                        view! { <div class="ds-empty">{i18n::t("player.party_empty")}</div> }.into_any()
                                                    } else {
                                                        view! {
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
                                                                    {dp.party_sizes.iter().map(|ps| {
                                                                        let p = ps.win_rate.round() as i64;
                                                                        view! {
                                                                            <tr>
                                                                                <td>{party_size_label(ps.party_size)}</td>
                                                                                <td class="ds-num">{ps.games}</td>
                                                                                <td class="ds-num">{format!("{}–{}", ps.wins, ps.games.saturating_sub(ps.wins))}</td>
                                                                                <td><div class="ds-cell"><span class=format!("wr {}", tone(p))>{format!("{}%", to_fixed1(ps.win_rate))}</span><i class=bar_class(tone(p))><b style=format!("width: {p}%")></b></i></div></td>
                                                                            </tr>
                                                                        }
                                                                    }).collect_view()}
                                                                </tbody>
                                                            </table>
                                                        }.into_any()
                                                    }}
                                                </div>
                                            </section>
                                        }.into_any()
                                    }
                                }}

                                <PlayerTalentsSection toon=toon filter=deep_filter hero_choice=talent_hero heroes=talents_heroes />

                                <section class="ds-sec">
                                    <SecHead num=9 title=i18n::t("player.recent_games") />
                                    <div class="ds-mlist">
                                        {recent.into_iter().map(|g| {
                                            let aw = award_label(g.award.as_deref());
                                            let a = g.takedowns.unwrap_or(0).saturating_sub(g.kills.unwrap_or(0));
                                            let map = g.map.clone().unwrap_or_default();
                                            let style = if has_map_art(&map) { map_art(&map) } else { String::new() };
                                            let won = g.win == Some(true);
                                            let id = g.match_id;
                                            view! {
                                                <Link to=format!("/match/{id}") class=format!("ds-mrow {}", if won { "w" } else { "l" }) style=style>
                                                    <span class="when">{net::fmt_time(g.played_at.as_deref())}</span>
                                                    <span><ModeTag mode=g.mode short=true /></span>
                                                    {match g.hero.clone() { Some(h) => view! { <Portrait hero=h size=40 tone=if won { Tone::Pick } else { Tone::Loss } /> }.into_any(), None => view! { <span></span> }.into_any() }}
                                                    <span class="what"><span class="map">{if map.is_empty() { "—".to_string() } else { map_labels.with(|ml| ml.label(&map)) }}</span>
                                                        <span class="hero">{g.hero.as_deref().map(|h| dim.with(|dm| dm.label(h)))}" · "<span class="ds-kda">{g.kills}<i>"/"</i>{g.deaths}<i>"/"</i>{a}</span></span></span>
                                                    <span style="display: flex; gap: 6px">
                                                        {g.apm.map(|apm| {
                                                            let apm_s = apm.to_string();
                                                            view! { <span class="ds-tag" title=i18n::t("player.apm_title")>{i18n::t_args("player.apm_badge", &[("apm", &apm_s)])}</span> }
                                                        })}
                                                        <span class=format!("ds-tag {}", if won { "win" } else { "loss" })>{if won { i18n::t("result.win") } else { i18n::t("result.loss") }}</span>
                                                        {aw.filter(|a| a.mvp).map(|_| view! { <span class="ds-tag mvp">{i18n::t("award.mvp_badge")}</span> })}
                                                    </span>
                                                    <span class="len">"›"</span>
                                                </Link>
                                            }
                                        }).collect_view()}
                                    </div>
                                </section>

                                <section class="ds-sec">
                                    <SecHead num=10 title=i18n::t("nav.chat") sub=i18n::t("player.chat_sub") />
                                    <PlayerChat toon=toon />
                                </section>
                            }.into_any()
                        }}
                    }.into_any()
                }
            }}
        </div>
    }
}
