//! Live: the game in progress, read as it goes from the files HotS writes while playing (stats about 10 s behind,
//! ability presses more). Port of `web/src/pages/Live.tsx` and `components/LiveGame.tsx`.
//! Spec: docs/specs/2026-10-24-feed-live-en-partie-design.md.

use crate::loading::{LoadingBlock, Shape};
use leptos::prelude::*;
use storm_web_core::{
    aggregates::has_map_art,
    herodetail::decamelize,
    i18n,
    livegame::{
        ability_label, ability_lag_sec, current_talents, feed_text, game_clock, is_stale, me_json,
        me_key, parse_me, parse_scope, recent_bins, scope_key, seconds_since, sort_abilities,
        split_teams, team_name, Ability, LivePlayer, LiveView, Scope, BINS, SCOPES,
    },
    net,
};

use crate::{
    layout::LiveBus,
    ui::{map_art, use_dim, use_interval, use_maps, use_talents, Avatar},
};

fn player_name(p: &LivePlayer, dim: &storm_web_core::heroes::Dim) -> String {
    p.hero.as_deref().map(|h| dim.label(h)).unwrap_or_else(|| {
        let id = p.player_id.to_string();
        i18n::t_args("live.player_n", &[("id", id.as_str())])
    })
}

#[component]
pub fn Live() -> impl IntoView {
    view! {
        <div class="ds-page">
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("live.kicker")}</div>
                <h1 class="ds-title" style="cursor: default">{i18n::t("nav.live")}</h1>
                <div class="ds-subtitle" style="cursor: default">
                    {i18n::t("live.subtitle")}
                </div>
            </header>
            <section class="ds-sec" style="margin-top: 24px">
                <LiveGame />
            </section>
        </div>
    }
}

#[component]
fn LiveGame() -> impl IntoView {
    let bus = expect_context::<LiveBus>();
    let standalone = crate::standalone::use_standalone();
    let scope = RwSignal::new(parse_scope(net::storage_get(scope_key()).as_deref()));
    let manual_me = RwSignal::new(None::<i64>);
    let tick = RwSignal::new(0u32);
    // a WebSocket cut is caught up by a slow poll
    use_interval(15_000, move || tick.update(|t| *t += 1));
    let now = RwSignal::new(net::now_ms() as f64);
    use_interval(1_000, move || now.set(net::now_ms() as f64));
    let reading = RwSignal::new(false);
    let generation = StoredValue::new(0_u64);
    let data = crate::ui::fetch_erased_json::<(
        (Scope, Option<i64>),
        Result<Option<LiveView>, String>,
    )>(move || {
        bus.live.track();
        tick.track();
        let mut url = format!("/api/live?scope={}", scope.get().id());
        if let Some(me) = manual_me.get() {
            // i18n-ignore
            url.push_str(&format!("&me={me}"));
        }
        let (request_scope, request_player) = (scope.get_untracked(), manual_me.get_untracked());
        let request = generation.get_value().wrapping_add(1);
        generation.set_value(request);
        reading.set(true);
        Box::pin(async move {
            let result = net::get_json_opt::<serde_json::Value>(&url)
                .await
                .map(|opt| opt.map(|v| LiveView::from_json(&v)));
            if generation.try_get_value() == Some(request) {
                let _ = reading.try_set(false);
            }
            Ok(std::rc::Rc::new(((request_scope, request_player), result)) as crate::ui::AnyJson)
        })
    });
    // "I am" belongs to one game: reloaded when the session changes (ignore transient fetch errors).
    let session = RwSignal::new(None::<String>);
    Effect::new(move |_| {
        if let Some(Ok((_, Ok(maybe)))) = data.get() {
            let next = maybe.map(|v| v.session);
            if session.get_untracked() != next {
                session.set(next);
            }
        }
    });
    Effect::new(move |_| {
        let me = session
            .get()
            .and_then(|s| parse_me(net::storage_get(me_key()).as_deref(), &s));
        manual_me.set(me);
    });
    let set_scope = move |s: Scope| {
        scope.set(s);
        net::storage_set(scope_key(), s.id());
    };
    let set_me = move |me: Option<i64>| {
        manual_me.set(me);
        if let Some(s) = session.get_untracked() {
            match me {
                Some(m) => net::storage_set(me_key(), &me_json(&s, m)),
                None => net::storage_remove(me_key()),
            }
        }
    };
    let current = move || {
        let selected = (scope.get(), manual_me.get());
        data.get()
            .and_then(Result::ok)
            .and_then(|(key, result)| (key == selected).then_some(result))
    };
    view! {
        {move || (reading.get() && matches!(current(), Some(Ok(Some(_))))).then(|| view! {
            <div class="ds-loading" role="status"><crate::loading::ActivityText label=i18n::t("loading.refresh") /></div>
        })}
        {move || match current() {
            None => view! { <LoadingBlock label=i18n::t("loading.live") shape=Shape::Replay /> }.into_any(),
            Some(Err(_)) => view! { <div class="ds-empty">{i18n::t("live.unreachable")}</div> }.into_any(),
            Some(Ok(None)) => view! {
                <div class="ds-empty ds-lv-idle">
                    <b>{i18n::t("live.waiting_title")}</b>
                    <span>{move || if standalone.status.with(Option::is_some) {
                        i18n::t("live.waiting_sub_standalone")
                    } else {
                        i18n::t("live.waiting_sub")
                    }}</span>
                </div>
            }.into_any(),
            Some(Ok(Some(v))) => view! {
                <LiveBoard v=v now=now scope=scope set_scope=set_scope set_me=set_me />
            }.into_any(),
        }}
    }
}

#[component]
fn LiveBoard(
    v: LiveView,
    now: RwSignal<f64>,
    scope: RwSignal<Scope>,
    set_scope: impl Fn(Scope) + Copy + Send + Sync + 'static,
    set_me: impl Fn(Option<i64>) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let dim = use_dim();
    let map_labels = use_maps();
    let talents = use_talents();
    let talent_name = move |id: &str| {
        talents
            .with(|m| m.get(id).map(|t| t.label().to_string()))
            .unwrap_or_else(|| decamelize(id))
    };
    let hero_of = {
        let players = v.players.clone();
        move |id: i64| {
            dim.with(|d| {
                players
                    .iter()
                    .find(|p| p.player_id == id)
                    .map(|p| player_name(p, d))
                    .unwrap_or_else(|| {
                        let id_s = id.to_string();
                        i18n::t_args("live.player_n", &[("id", id_s.as_str())])
                    })
            })
        }
    };
    let (team0, team1) = split_teams(&v.players);
    let last_chunk = net::ts(&v.last_chunk_at);
    let since = move || seconds_since(last_chunk, now.get());
    let status = v.status.clone();
    let stale = {
        let status = status.clone();
        move || is_stale(&status, since())
    };
    let lag = ability_lag_sec(&v);
    let clock = game_clock(v.tracker_loop, v.gates_loop);
    let my_team = v
        .players
        .iter()
        .find(|p| Some(p.player_id) == v.me)
        .map(|p| p.team);
    let with_abilities: Vec<LivePlayer> = v
        .players
        .iter()
        .filter(|p| p.abilities.is_some())
        .cloned()
        .collect();
    let me = v.me;
    let me_source = v.me_source.clone();
    let all_players: Vec<LivePlayer> = team0.iter().chain(team1.iter()).cloned().collect();
    let feed: Vec<_> = v
        .feed
        .iter()
        .enumerate()
        .map(|(i, f)| (i, f.clone()))
        .collect();
    let has_game_bytes = v.bytes.game > 0.0;
    let game_loop = v.game_loop;
    let gates = v.gates_loop;

    let status_tag = {
        let status = status.clone();
        let stale = stale.clone();
        move || {
            match status.as_str() {
            // i18n-ignore
            "ended" => view! { <span class="ds-status ready">{i18n::t("live.status_ended")}</span> }.into_any(),
            // i18n-ignore
            "unreadable" => view! { <span class="ds-status stale">{i18n::t("live.status_unreadable")}</span> }.into_any(),
            _ if stale() => view! { <span class="ds-status stale">{i18n::t("live.status_interrupted")}</span> }.into_any(),
            _ => view! { <span class="ds-status analyzed ds-lv-pulse">{i18n::t("live.status_live")}</span> }.into_any(),
        }
        }
    };
    let lag_line = {
        let clock = clock.clone();
        let status = status.clone();
        move || {
            // i18n-ignore
            if status == "ended" {
                view! { <span>{i18n::t_args("live.final_data", &[("clock", clock.as_str())])}</span> }.into_any()
            } else {
                let ab_status = match lag {
                    None => i18n::t("live.waiting_data"),
                    Some(l) => {
                        let ls = l.to_string();
                        i18n::t_args("live.behind_stats", &[("seconds", ls.as_str())])
                    }
                };
                view! {
                    <span>{i18n::t_args("live.stats_up_to", &[("clock", clock.as_str())])}</span>
                    <span>{i18n::t_args("live.abilities_status", &[("status", ab_status.as_str())])}</span>
                    <span>{move || {
                        let s = since().to_string();
                        i18n::t_args("live.last_data_ago", &[("seconds", s.as_str())])
                    }}</span>
                }.into_any()
            }
        }
    };
    let stale_warn = {
        let stale = stale.clone();
        move || {
            stale().then(|| {
                let s = since().to_string();
                view! { <div class="ds-lv-warn">{i18n::t_args("live.stale_warning", &[("seconds", s.as_str())])}</div> }
            })
        }
    };
    let team_level = |team: i64, level: i64| {
        let mine = my_team == Some(team);
        view! {
            <div class=format!("ds-lv-tl t{team}{}", if mine { " mine" } else { "" })>
                <span class="ds-label">{format!("{}{}", team_name(Some(team)), if mine { i18n::t("live.you_suffix") } else { String::new() })}</span>
                <strong>{if level == 0 { "—".to_string() } else { level.to_string() }}</strong>
            </div>
        }
    };
    let team_board = {
        let hero_of = hero_of.clone();
        move |label: String, players: Vec<LivePlayer>| {
            let red = players.first().is_some_and(|p| p.team == 1);
            let _ = &hero_of;
            view! {
                <div class=format!("ds-dside {}", if red { "red" } else { "blue" })>
                    <div class="ds-dside-hd"><strong>{label}</strong><small class="ds-lv-sub">{i18n::t("live.kd_sub")}</small></div>
                    {players.into_iter().map(|p| {
                        let mine = Some(p.player_id) == me;
                        let ts = p.talents.clone();
                        let talent_view = move || {
                            if ts.is_empty() {
                                return view! { <span class="ds-none">{i18n::t("live.no_talent")}</span> }.into_any();
                            }
                            let cur = talents.with(|m| current_talents(&ts, |id| m.get(id).map(|t| t.tier)));
                            cur.into_iter().enumerate().map(|(i, (t, tier))| {
                                let title = tier.filter(|n| *n != 0).map(|n| {
                                    let ns = n.to_string();
                                    i18n::t_args("live.level_n", &[("level", ns.as_str())])
                                });
                                view! {
                                    <span class="ds-talent" title=title><b>{tier.unwrap_or(i as i64 + 1)}</b>{talent_name(&t.tree_id)}</span>
                                }
                            }).collect_view().into_any()
                        };
                        let p_lbl = p.clone();
                        view! {
                            <div class=format!("ds-lv-prow{}", if mine { " me" } else { "" })>
                                <Avatar hero=p.hero.clone() size=34 />
                                <div class="ds-lv-pmain">
                                    <div class="ds-lv-pname">
                                        {move || dim.with(|d| player_name(&p_lbl, d))}
                                        {mine.then(|| view! { <span class="ds-tag you">{i18n::t("live.you_badge")}</span> })}
                                    </div>
                                    <div class="ds-talents">{talent_view}</div>
                                </div>
                                <div class="ds-lv-kd"><b>{p.takedowns}</b>"/"<span>{p.deaths}</span></div>
                            </div>
                        }
                    }).collect_view()}
                </div>
            }
        }
    };
    let ability_block = move |p: LivePlayer| {
        let list = sort_abilities(p.abilities.as_deref().unwrap_or(&[]));
        let total: i64 = list.iter().map(|a| a.count).sum();
        let total_s = total.to_string();
        let rows = if list.is_empty() {
            view! { <div class="ds-lv-ab-empty">{if has_game_bytes { i18n::t("live.no_presses_yet") } else { i18n::t("live.waiting_abilities") }}</div> }.into_any()
        } else {
            list.iter().map(|a: &Ability| {
                let bins = recent_bins(&a.recent, game_loop, BINS);
                let peak = bins.iter().copied().max().unwrap_or(0).max(1) as f64;
                let rec_s = a.recent.len().to_string();
                view! {
                    <div class="ds-lv-ab-row">
                        <code>{ability_label(a)}</code>
                        <span class="ds-lv-spark" aria-label=i18n::t_plural("live.presses_3min", a.recent.len() as i64, &[("count", rec_s.as_str())])>
                            {bins.into_iter().map(|b| view! { <i style=format!("height: {}%", if b > 0 { 20.0 + 80.0 * b as f64 / peak } else { 0.0 })></i> }).collect_view()}
                        </span>
                        <b>{a.count}</b>
                    </div>
                }
            }).collect_view().into_any()
        };
        let p_lbl = p.clone();
        view! {
            <div class="ds-lv-ab">
                <div class="ds-lv-ab-hd">
                    <Avatar hero=p.hero.clone() size=22 />
                    <strong>{move || dim.with(|d| player_name(&p_lbl, d))}</strong>
                    {(Some(p.player_id) == me).then(|| view! { <span class="ds-tag you">{i18n::t("live.you_badge")}</span> })}
                    <small>{i18n::t_plural("live.presses_total", total, &[("count", total_s.as_str())])}</small>
                </div>
                {rows}
            </div>
        }
    };
    let hero_of2 = hero_of.clone();
    let map_style = v.map.as_deref().filter(|map| has_map_art(map)).map(map_art);
    // i18n-ignore
    let is_unreadable = v.status == "unreadable";
    view! {
        <div class="ds-lv">
            <section class="ds-panel ds-lv-head nexus-live-board" style=map_style>
                <div class="ds-lv-clock"><span class="ds-label">{i18n::t("live.game_clock")}</span><strong>{clock.clone()}</strong></div>
                <div class="ds-lv-meta">
                    <div class="ds-lv-line">
                        {status_tag}
                        {v.map.clone().filter(|m| !m.is_empty()).map(|m| view! { <span class="ds-lv-map">{move || map_labels.with(|ml| ml.label(&m))}</span> })}
                    </div>
                    <div class="ds-lv-line ds-lv-lag">{lag_line}</div>
                    {stale_warn}
                    {is_unreadable.then(|| {
                        let reason = v.reason.clone().unwrap_or_default();
                        view! { <div class="ds-lv-warn">{i18n::t_args("live.unreadable_warn", &[("reason", reason.as_str())])}</div> }
                    })}
                    {v.protocol.assumed_latest.then(|| view! { <div class="ds-lv-note">{i18n::t("live.assumed_latest_note")}</div> })}
                </div>
                <div class="ds-lv-levels">
                    {team_level(0, v.team_levels[0])}
                    {team_level(1, v.team_levels[1])}
                </div>
            </section>

            <section class="ds-lv-controls">
                <div class="ds-pills" role="radiogroup" aria-label=i18n::t("live.visibility_aria")>
                    <span class="ds-label">{i18n::t("insights.show_button")}</span>
                    {SCOPES.iter().map(|&(id, label, hint)| {
                        view! {
                            <span role="radio" aria-checked=move || (scope.get() == id).to_string() tabindex="0" title=i18n::tk(hint)
                                class=move || if scope.get() == id { "ds-pill on" } else { "ds-pill" }
                                on:click=move |_| set_scope(id)
                                // i18n-ignore
                                on:keydown=move |e| if e.key() == "Enter" || e.key() == " " { e.prevent_default(); set_scope(id) }>{i18n::tk(label)}</span>
                        }
                    }).collect_view()}
                </div>
                <label class="ds-lv-me">
                    <span class="ds-label">{i18n::t("live.i_am")}</span>
                    <select class="ds-input" on:change=move |e| set_me(event_target_value(&e).parse::<i64>().ok())>
                        <option value="" selected=me.is_none()>{if me.is_none() { i18n::t("live.not_detected") } else { i18n::t("live.auto") }}</option>
                        {all_players.iter().map(|p| {
                            let p_lbl = p.clone();
                            view! {
                                <option value=p.player_id.to_string() selected=Some(p.player_id) == me>{move || format!("{} · {}", team_name(Some(p_lbl.team)), dim.with(|d| player_name(&p_lbl, d)))}</option>
                            }
                        }).collect_view()}
                    </select>
                    {me_source.map(|s| view! { <small>{match s.as_str() {
                        // i18n-ignore
                        "explicit" => i18n::t("live.source_picked"),
                        // i18n-ignore
                        "lobby" => i18n::t("live.source_lobby"),
                        _ => i18n::t("live.source_only_human"),
                    }}</small> })}
                </label>
            </section>
            {move || (scope.get() == Scope::All).then(|| view! {
                <div class="ds-lv-warn">{i18n::t("live.all_scope_warn")}</div>
            })}

            <section class="ds-grid2 ds-lv-teams">
                {team_board(team_name(Some(0)), team0.clone())}
                {team_board(team_name(Some(1)), team1.clone())}
            </section>

            <section class="ds-grid2 ds-lv-lower">
                <div class="ds-panel flush">
                    <div class="ds-panel-hd">
                        <strong>{i18n::t("live.abilities_title")}</strong>
                        <small class="ds-lv-sub">{i18n::t("live.abilities_sub")}</small>
                    </div>
                    {move || if with_abilities.is_empty() {
                        let msg = if me.is_none() && scope.get() != Scope::All { i18n::t("live.pick_yourself") } else { i18n::t("live.hidden_scope") };
                        view! { <div class="ds-empty-row">{msg}</div> }.into_any()
                    } else {
                        with_abilities.iter().cloned().map(ability_block).collect_view().into_any()
                    }}
                </div>
                <div class="ds-panel flush">
                    <div class="ds-panel-hd"><strong>{i18n::t("live.game_feed")}</strong><small class="ds-lv-sub">{i18n::t("session.newest_first")}</small></div>
                    {if feed.is_empty() {
                        view! { <div class="ds-empty-row">{i18n::t("live.nothing_yet")}</div> }.into_any()
                    } else {
                        view! {
                            <ol class="ds-lv-feed">
                                {feed.iter().map(|(_, f)| {
                                    // i18n-ignore
                                    let team_cls = match f.team { Some(0) => " t0", Some(1) => " t1", _ => "" };
                                    // i18n-ignore
                                    let class = format!("k-{}{}", f.kind, team_cls);
                                    let text = {
                                        let h = hero_of2.clone();
                                        let f = f.clone();
                                        move || feed_text(&f, &h, |id| talent_name(id))
                                    };
                                    view! { <li class=class><time>{game_clock(f.at_loop, gates)}</time><span>{text}</span></li> }
                                }).collect_view()}
                            </ol>
                        }.into_any()
                    }}
                </div>
            </section>
        </div>
    }
}
