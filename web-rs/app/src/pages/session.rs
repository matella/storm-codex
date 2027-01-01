//! Session: one play session of the operator as the cover (the latest one, or `?s=<id>`), its review against the
//! player's own baseline (`GET /api/sessions/{id}`, spec `docs/specs/2026-11-19-session-review.md`), its games,
//! then the recent form (logic in `core::dashboard` and `core::review`).

use crate::loading::{LoadingBlock, Shape};
use leptos::{prelude::*, task::spawn_local};
use leptos_router::hooks::use_location;
use serde_json::{json, Value};
use storm_web_core::{
    aggregates::has_map_art,
    dashboard::{
        by_hero, by_mode, games_label, kda, mode_fam, mode_name, my_games, pct_of, verdict,
    },
    i18n,
    insights::{featured_fight, MatchInsights},
    matchdetail::fmt_clock,
    net,
    review::{
        better, fmt_delta, fmt_span, mean_deltas, rate, selected, streak_label, Review, ReviewGame,
        Row, SessionList,
    },
    route::{query_value, uri_component},
    session::{fmt_dur, to_fixed1, MatchSummary},
};

use crate::{
    layout::LiveBus,
    matchui::{AwardTag, GameCard, Pips},
    ui::{
        fetch_operator_stats_json, fetch_reference_json, map_art, operator_stats_url, use_dim,
        use_maps, use_operator, use_owner_toons, Link, Portrait, SecHead, Tone,
    },
};

#[component]
pub fn Session() -> impl IntoView {
    let loc = use_location();
    let chosen = Memo::new(move |_| selected(&loc.search.get()));
    let account =
        Memo::new(move |_| query_value(&loc.search.get(), "account").filter(|s| !s.is_empty()));
    let revision = RwSignal::new(0u32);
    let latest = fetch_operator_stats_json(
        move || {
            revision.track();
            account_api(
                "/api/sessions?limit=1&prefer_open=true".into(),
                account.get().as_deref(),
            )
        },
        SessionList::from_json,
    );
    let windows = crate::ui::fetch_opt_json(
        move || {
            revision.track();
            account
                .get()
                .is_none()
                .then(|| "/api/sessions/manual".to_string())
        },
        SessionList::from_json,
    );
    let editor = Editor {
        revision,
        windows,
        busy: RwSignal::new(false),
        error: RwSignal::new(None),
    };
    provide_context(editor);
    // A refetch finding the same session need not remount its review.
    let latest_id = Memo::new(move |_| {
        latest
            .get()
            .map(|r| r.map(|l| l.sessions.first().map(|s| s.id)))
    });
    view! {
        <div class="ds-page">
            {move || account.get().is_none().then(|| view! { <SessionControls /> })}
            <div role="alert">{move || editor.error.get()}</div>
            {move || {
                let account = account.get();
                match (chosen.get(), latest_id.get()) {
                    (Some(id), _) | (None, Some(Ok(Some(id)))) => view! { <SessionView id=id account=account /> }.into_any(),
                    (None, None) => view! { <LoadingBlock label=i18n::t("loading.session") shape=Shape::Cards /> }.into_any(),
                    (None, Some(Ok(None))) if account.is_some() => view! { <div class="ds-empty">{i18n::t("session.none_for_account")}</div> }.into_any(),
                    (None, Some(Ok(None))) => view! { <NoSession /> }.into_any(),
                    (None, Some(Err(_))) => view! { <SessionLoadError /> }.into_any(),
                }
            }}
            {move || account.get().is_none().then(|| view! { <YourForm /> })}
        </div>
    }
}

fn account_api(mut url: String, account: Option<&str>) -> String {
    if let Some(account) = account {
        url.push(if url.contains('?') { '&' } else { '?' });
        // i18n-ignore
        url.push_str(&format!("account={}", uri_component(account)));
    }
    url
}

#[derive(Clone, Copy)]
struct Editor {
    revision: RwSignal<u32>,
    windows: crate::ui::JsonResource<SessionList>,
    busy: RwSignal<bool>,
    error: RwSignal<Option<String>>,
}

impl Editor {
    fn write(self, method: &'static str, url: String, body: Option<Value>) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.error.set(None);
        spawn_local(async move {
            let body = body.map(|b| b.to_string());
            let error = match net::write(method, &url, body, None).await {
                Ok((200 | 201, _)) => {
                    self.revision.try_update(|n| *n = n.wrapping_add(1));
                    None
                }
                Ok((401, _)) => Some(i18n::t("session.err_refused")),
                Ok((409, _)) => {
                    self.revision.try_update(|n| *n = n.wrapping_add(1));
                    Some(i18n::t("session.err_already_open"))
                }
                // i18n-ignore
                Ok((400, body)) if body.contains("session_name") => {
                    Some(i18n::t("error.session_name"))
                }
                Ok((404, _)) => Some(i18n::t("session.err_not_found")),
                _ => Some(i18n::t("session.err_save_failed")),
            };
            self.error.try_set(error);
            self.busy.try_set(false);
        });
    }
}

#[component]
fn SessionControls() -> impl IntoView {
    let editor = expect_context::<Editor>();
    let open = Memo::new(move |_| {
        editor
            .windows
            .get()
            .map(|r| r.map(|l| l.sessions.into_iter().find(|s| s.meta.open)))
    });
    view! {
        <div class="ds-cover-foot" style="margin-top: 18px; align-items: center">
            {move || match open.get() {
                Some(Ok(Some(s))) => {
                    let label = i18n::t_args("session.open_badge", &[("label", &s.meta.label())]);
                    view! {
                        <Link class="ds-btn" to=session_link(s.id, None)>{label}</Link>
                        <button type="button" class="ds-btn" disabled=move || editor.busy.get()
                            // i18n-ignore
                            on:click=move |_| editor.write("POST", format!("/api/sessions/{}/end", s.id), None)>{i18n::t("session.end_button")}</button>
                    }.into_any()
                }
                Some(Ok(None)) => view! {
                    <button type="button" class="ds-btn primary" disabled=move || editor.busy.get()
                        // i18n-ignore
                        on:click=move |_| editor.write("POST", "/api/sessions".into(), None)>{i18n::t("session.start_button")}</button>
                }.into_any(),
                Some(Err(_)) => view! { <span role="alert">{i18n::t("session.manual_load_error")}</span> }.into_any(),
                None => ().into_any(),
            }}
        </div>
    }
}

/// Cover shown when there is no session to read (no operator account yet, or none of its games uploaded).
#[component]
fn NoSession() -> impl IntoView {
    let operator = use_operator();
    let toons = use_owner_toons();
    let standalone = crate::standalone::use_standalone();
    move || {
        let desktop = standalone.status.with(Option::is_some);
        let configured = !operator.with(Vec::is_empty) || !toons.with(Vec::is_empty);
        let sub = if configured && desktop {
            i18n::t("session.none_configured_desktop")
        } else if configured {
            i18n::t("session.none_configured")
        } else {
            i18n::t("session.none_unconfigured")
        };
        view! {
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("nav.session")}</div>
                <h1 class="ds-title" style="cursor: default">{i18n::t("session.none_title")}</h1>
                <div class="ds-subtitle" style="cursor: default">{sub}</div>
                <div class="ds-cover-foot">
                    <Link class="ds-btn primary" to="/admin">{i18n::t("session.open_admin")}</Link>
                    <Link class="ds-btn" to="/matches">{i18n::t("session.browse_matches")}</Link>
                    {desktop.then(|| view! { <Link class="ds-btn" to="/welcome">{i18n::t("nexus.replay_import")}</Link> })}
                </div>
            </header>
        }
    }
}

#[component]
fn SessionLoadError() -> impl IntoView {
    view! {
        <header class="ds-cover" style="margin-top: 18px" role="alert">
            <div class="ds-kicker">{i18n::t("nav.session")}</div>
            <h1 class="ds-title" style="cursor: default">{i18n::t("session.load_error_title")}</h1>
            <div class="ds-subtitle" style="cursor: default">{i18n::t("session.load_error_sub")}</div>
        </header>
    }
}

/// One session: cover, review, games.
#[component]
fn SessionView(id: i64, account: Option<String>) -> impl IntoView {
    let editor = expect_context::<Editor>();
    let filter = account.clone();
    let url = operator_stats_url(move || {
        editor.revision.track();
        account_api(format!("/api/sessions/{id}"), filter.as_deref())
    });
    let review = crate::ui::fetch_erased_json::<Option<Review>>(move || {
        let url = url();
        Box::pin(async move {
            net::get_json_or_not_found::<Value>(&url).await.map(|opt| {
                std::rc::Rc::new(opt.map(|v| Review::from_json(&v))) as crate::ui::AnyJson
            })
        })
    });
    move || {
        let Some(res) = review.get() else {
            return view! { <LoadingBlock label=i18n::t("loading.session") shape=Shape::Cards /> }
                .into_any();
        };
        let latest = account_api("/".into(), account.as_deref());
        match res {
            Ok(Some(r)) => view! { <SessionBody r=r account=account.clone() /> }.into_any(),
            Err(_) => view! { <SessionLoadError /> }.into_any(),
            Ok(None) => view! {
                <header class="ds-cover" style="margin-top: 18px">
                    <div class="ds-kicker">{i18n::t("nav.session")}</div>
                    <h1 class="ds-title" style="cursor: default">{i18n::t("session.not_found_title")}</h1>
                    <div class="ds-subtitle" style="cursor: default">{i18n::t("session.not_found_sub")}</div>
                    <div class="ds-cover-foot"><Link class="ds-btn primary" to=latest>{i18n::t("session.latest_button")}</Link></div>
                </header>
            }
            .into_any(),
        }
    }
}

fn session_link(id: i64, account: Option<&str>) -> String {
    account_api(format!("/?s={id}"), account)
}

#[component]
fn SessionNav(
    prev: Option<i64>,
    next: Option<i64>,
    label: String,
    account: Option<String>,
) -> impl IntoView {
    view! {
        <div class="ds-kicker">
            {prev.map(|id| view! { <Link class="ds-sess-nav" to=session_link(id, account.as_deref())>{i18n::t("session.prev_session")}</Link> })}
            {label}
            {next.map(|id| view! { <Link class="ds-sess-nav" to=session_link(id, account.as_deref())>{i18n::t("session.next_session")}</Link> })}
        </div>
    }
}

#[component]
fn RenameSession(id: i64, name: Option<String>) -> impl IntoView {
    let editor = expect_context::<Editor>();
    let name = RwSignal::new(name.unwrap_or_default());
    // i18n-ignore
    let field = format!("session-name-{id}");
    view! {
        <form class="ds-cover-foot" style="align-items: end" on:submit=move |event| {
            event.prevent_default();
            // i18n-ignore
            editor.write("PATCH", format!("/api/sessions/{id}"), Some(json!({ "name": name.get_untracked() })));
        }>
            <div><label class="ds-label" for=field.clone()>{i18n::t("session.name_label")}</label>
                <input id=field class="ds-input" type="text" placeholder=i18n::t("session.manual_default") prop:value=move || name.get()
                    on:input=move |e| name.set(event_target_value(&e)) />
            </div>
            <button type="submit" class="ds-btn" disabled=move || editor.busy.get()>{i18n::t("session.rename_button")}</button>
        </form>
    }
}

#[component]
fn MatchAssignment(match_id: i64, session_id: i64) -> impl IntoView {
    let editor = expect_context::<Editor>();
    let target = RwSignal::new(String::new());
    // i18n-ignore
    let field = format!("group-match-{match_id}");
    let match_id_s = match_id.to_string();
    view! {
        {move || editor.windows.get().and_then(Result::ok).filter(|l| !l.sessions.is_empty()).map(|l| view! {
            <form class="ds-cover-foot" style="align-items: end" on:submit=move |event| {
                event.prevent_default();
                let body = match target.get_untracked().as_str() {
                    // i18n-ignore
                    "automatic" => json!({"kind": "automatic"}),
                    // i18n-ignore
                    "window" => json!({"kind": "window"}),
                    id => match id.parse::<i64>() {
                        // i18n-ignore
                        Ok(id) => json!({"kind": "manual", "session_id": id}),
                        Err(_) => return,
                    },
                };
                // i18n-ignore
                editor.write("PUT", format!("/api/sessions/assignments/{match_id}"), Some(body));
            }>
                <div style="min-width: 0; max-width: 100%; flex: 1 1 200px"><label class="ds-label" for=field.clone()>{i18n::t_args("session.group_match", &[("id", match_id_s.as_str())])}</label>
                    <select id=field.clone() class="ds-input" style="width: 100%; max-width: 100%; min-width: 0" prop:value=move || target.get() on:change=move |e| target.set(event_target_value(&e))>
                        <option value="">{i18n::t("session.choose_grouping")}</option>
                        <option value="automatic">{i18n::t("session.grouping_automatic")}</option>
                        <option value="window">{i18n::t("session.grouping_window")}</option>
                        {l.sessions.into_iter().map(|s| {
                            let cur = if s.id == session_id { i18n::t("session.current_suffix") } else { String::new() };
                            let label = format!("{} · {} · #{}{}", s.meta.label(), s.meta.opened_at.as_deref().map(net::long_date).unwrap_or_default(), s.id, cur);
                            view! { <option value=s.id.to_string()>{label}</option> }
                        }).collect_view()}
                    </select>
                </div>
                <button type="submit" class="ds-btn small" disabled=move || editor.busy.get() || target.with(String::is_empty)>{i18n::t("session.save_grouping")}</button>
            </form>
        })}
    }
}

#[component]
fn SessionBody(r: Review, account: Option<String>) -> impl IntoView {
    let editable = account.is_none();
    let manual_title = r.meta.manual.then(|| r.meta.label().to_owned());
    let rename = (editable && r.meta.manual)
        .then(|| view! { <RenameSession id=r.id name=r.meta.name.clone() /> });
    let session_id = r.id;
    if r.games.is_empty() {
        let title = manual_title.unwrap_or_else(|| i18n::t("nav.session"));
        let label = if r.meta.open {
            i18n::t("session.manual_open_kicker")
        } else {
            i18n::t("session.manual_ended_kicker")
        };
        return view! {
            <header class="ds-cover" style="margin-top: 18px">
                <SessionNav prev=r.prev next=r.next label=label account=account />
                <h1 class="ds-title" style="cursor: default">{title}</h1>
                <div class="ds-subtitle">{i18n::t("session.empty_games")}</div>
                {rename}
            </header>
        }
        .into_any();
    }
    let n = r.games.len();
    let wins = r.record.wins as usize;
    let (tk, td, ta) = r.games.iter().fold((0u32, 0u32, 0u32), |(k, d, a), g| {
        let x = kda(&g.card().1);
        (k + x.0, d + x.1, a + x.2)
    });
    let mvps = r
        .games
        .iter()
        // i18n-ignore
        .filter(|g| g.award.as_deref().unwrap_or("").contains("MVP"))
        .count();
    let mut heroes: Vec<String> = Vec::new();
    for h in r
        .games
        .iter()
        .filter_map(|g| g.hero.clone())
        .filter(|h| !h.is_empty())
    {
        if !heroes.contains(&h) {
            heroes.push(h);
        }
    }
    let Some(last) = r.games.last().cloned() else {
        return ().into_any();
    };
    let first_at = r.start.clone();
    let last_at = last.played_at.clone();
    let is_today = r.next.is_none() && net::local_day(&last_at) == net::today_local();
    let title = if is_today {
        i18n::t("nexus.session_tonight")
    } else if r.next.is_none() {
        i18n::t("nexus.session_latest")
    } else {
        i18n::t("nav.session")
    };
    let dim = use_dim();
    let map_labels = use_maps();
    let last_award = last.award.clone();
    let cover_style = format!(
        "margin-top: 18px; {}",
        last.map
            .as_deref()
            .filter(|m| has_map_art(m))
            .map(map_art)
            .unwrap_or_default()
    );
    let last_map = last.map.clone();
    let last_mode = mode_name(last.mode);
    let last_hero = last.hero.clone();
    let last_where = move || {
        format!(
            "{} · {last_mode}",
            last_map
                .as_deref()
                .map(|m| map_labels.with(|ml| ml.label(m)))
                .unwrap_or_default(),
        )
    };
    let verdict_s = verdict(wins, n);
    let games_s = games_label(n);
    let played_s = fmt_dur(Some(r.played_s));
    let sub_cover = i18n::t_args(
        "session.sub_cover",
        &[
            ("verdict", verdict_s.as_str()),
            ("games", games_s.as_str()),
            ("duration", played_s.as_str()),
        ],
    );
    let pips: Vec<bool> = r.games.iter().map(|g| g.win).collect();
    let cards: Vec<ReviewGame> = r.games.iter().rev().cloned().collect();
    let kind_label = if r.meta.open {
        i18n::t("session.manual_open")
    } else if r.meta.manual {
        i18n::t("session.manual_ended")
    } else {
        i18n::t("nav.session")
    };
    let label = format!(
        "{} · {} · {} → {}",
        kind_label,
        net::long_date(&first_at),
        net::hhmm(&first_at),
        net::hhmm(&last_at)
    );
    let title = manual_title.unwrap_or(title);
    let kda_ratio = to_fixed1(f64::from(tk + ta) / f64::from(td.max(1)));
    let games_n_lbl = games_label(n);
    view! {
        <header class="ds-cover nexus-session" style=cover_style>
            <SessionNav prev=r.prev next=r.next label=label account=account />
            <div class="ds-cover-grid">
                <div>
                    <h1 class="ds-title" style="cursor: default">{title}</h1>
                    <div class="ds-bigrec"><b class="nexus-win">{wins}</b><span>"–"</span><b class="nexus-loss">{n - wins}</b></div>
                    <Pips games=pips />
                    <div class="ds-subtitle" style="cursor: default; margin-top: 6px">{sub_cover}</div>
                    <Link to="/matches" class="ds-btn small nexus-open-archive">{i18n::t("nexus.open_archive")}</Link>
                </div>
                <div class="nexus-session-detail">
                <Link class="ds-lastgame" to=format!("/match/{}", last.match_id)>
                    {last.hero.clone().map(|h| view! { <Portrait hero=h size=132 tone=if last.win { Tone::Pick } else { Tone::Loss } /> })}
                    <div>
                        <span class="ds-label">{i18n::t("nexus.latest_replay")}</span>
                        <strong>{move || last_hero.as_deref().map_or_else(|| "?".into(), |h| dim.with(|d| d.label(h)))}</strong>
                        <em>{last_where}</em>
                        <span style="display: flex; gap: 8px; align-items: center; flex-wrap: wrap">
                            <span class=format!("ds-tag {}", if last.win { "win" } else { "loss" })>{if last.win { i18n::t("result.win") } else { i18n::t("result.loss") }}</span>
                            <AwardTag raw=last_award />
                            <span class="ds-btn primary small">{i18n::t("nexus.open_match")}</span>
                        </span>
                    </div>
                </Link>
                    <SessionMoment id=last.match_id />
                </div>
            </div>
            <div class="ds-statline">
                <div class="ds-stat"><span class="ds-label">{i18n::t("common.win_rate")}</span><strong>{pct_of(wins as u32, n as u32)}<span>"%"</span></strong><small>{format!("{wins}/{n}")}</small></div>
                <div class="ds-stat"><span class="ds-label">{i18n::t("session.kda_header")}</span><strong>{tk}<span>"/"</span>{td}<span>"/"</span>{ta}</strong>
                    <small>{i18n::t_args("session.kda_ratio", &[("ratio", kda_ratio.as_str())])}</small></div>
                <div class="ds-stat"><span class="ds-label">{i18n::t("award.mvp")}</span><strong>{mvps}</strong><small>{i18n::t_args("session.of_games", &[("games", games_n_lbl.as_str())])}</small></div>
                <div class="ds-stat"><span class="ds-label">{i18n::t("nav.heroes")}</span><strong>{heroes.len()}</strong><small>{move || dim.with(|d| heroes.iter().map(|h| d.label(h)).collect::<Vec<_>>().join(" · "))}</small></div>
            </div>
            {rename}
        </header>

        <ReviewSection r=r />

        <section class="ds-sec">
            <SecHead num=2 title=if is_today { i18n::t("session.tonights_games") } else { i18n::t("session.session_games") } sub=i18n::t("session.newest_first") />
            <div class="ds-gcards">
                {cards.into_iter().map(|g| {
                    let (m, me) = g.card();
                    view! {
                        <div>
                            <GameCard m=m me=me won=g.win />
                            {editable.then(|| view! { <MatchAssignment match_id=g.match_id session_id=session_id /> })}
                        </div>
                    }
                }).collect_view()}
            </div>
        </section>
    }
    .into_any()
}

fn tone(stat: &str, delta: f64) -> &'static str {
    match better(stat, delta) {
        // i18n-ignore
        Some(true) => "ds-delta up",
        // i18n-ignore
        Some(false) => "ds-delta down",
        // i18n-ignore
        None => "ds-delta",
    }
}

fn rows_panel(
    label: String,
    rows: Vec<Row>,
    display: impl Fn(&str) -> String + Copy + Send + Sync + 'static,
) -> impl IntoView {
    view! {
        <div class="ds-panel">
            <span class="ds-label">{label}</span>
            {rows.into_iter().map(|x| {
                let base = match rate(x.base_wins, x.base_games) {
                    Some(p) => {
                        let ps = p.to_string();
                        let gs = x.base_games.to_string();
                        i18n::t_args("session.usual_games", &[("pct", ps.as_str()), ("games", gs.as_str())])
                    }
                    None => i18n::t("session.no_baseline"),
                };
                let key = x.name;
                view! {
                    <div class="ds-revrow">
                        <span>{move || display(&key)}</span>
                        <strong>{format!("{}–{}", x.wins, x.games.saturating_sub(x.wins))}</strong>
                        <em>{base}{x.small_sample.then(|| i18n::t("session.small_sample_suffix"))}</em>
                    </div>
                }
            }).collect_view()}
        </div>
    }
}

/// "Review": record against the usual win rate, streaks and duration, stat deltas, heroes and maps, best and
/// worst game.
#[component]
fn ReviewSection(r: Review) -> impl IntoView {
    let dim = use_dim();
    let map_labels = use_maps();
    let b = r.baseline.clone();
    let session_rate = rate(r.record.wins, r.games.len() as u32).unwrap_or(0);
    let base_rate = rate(b.wins, b.games);
    let modes: Vec<String> = b.modes.iter().map(|m| mode_name(*m)).collect();
    let modes_joined = modes.join(" · ");
    let base_games_lbl = games_label(b.games as usize);
    let sub = i18n::t_args(
        "session.review_sub",
        &[
            ("modes", modes_joined.as_str()),
            ("games", base_games_lbl.as_str()),
        ],
    );
    let deltas = mean_deltas(&r.games);
    let pick =
        |id: Option<i64>| id.and_then(|id| r.games.iter().find(|g| g.match_id == id).cloned());
    let picks = [
        (i18n::t("session.best_game"), pick(r.best)),
        (i18n::t("session.worst_game"), pick(r.worst)),
    ];
    let has_picks = picks.iter().any(|(_, g)| g.is_some());
    let s = r.streaks.clone();
    let best_win_s = s.best_win.to_string();
    let worst_loss_s = s.worst_loss.to_string();
    let played_span_s = fmt_span(r.played_s);
    view! {
        <section class="ds-sec">
            <SecHead num=1 title=i18n::t("session.review_title") sub=sub />
            {b.small_sample.then(|| {
                let count = b.games.to_string();
                view! { <div class="ds-empty">{i18n::t_plural("common.small_sample_hint", i64::from(b.games), &[("count", count.as_str())])}</div> }
            })}
            <div class="ds-statline">
                <div class="ds-stat"><span class="ds-label">{i18n::t("session.win_rate_vs_usual")}</span>
                    <strong>{session_rate}<span>"%"</span></strong>
                    <small>{match base_rate {
                        Some(p) => {
                            let ps = p.to_string();
                            let ws = b.wins.to_string();
                            let gs = b.games.to_string();
                            i18n::t_args("session.usual_record", &[("pct", ps.as_str()), ("wins", ws.as_str()), ("games", gs.as_str())])
                        }
                        None => i18n::t("session.no_baseline"),
                    }}</small></div>
                <div class="ds-stat"><span class="ds-label">{i18n::t("session.streak_end")}</span>
                    <strong>{streak_label(s.current)}</strong>
                    <small>{i18n::t_args("session.longest_streaks", &[("win", best_win_s.as_str()), ("loss", worst_loss_s.as_str())])}</small></div>
                <div class="ds-stat"><span class="ds-label">{i18n::t("session.duration")}</span>
                    <strong>{fmt_span(r.span_s)}</strong>
                    <small>{i18n::t_args("session.in_game_span", &[("span", played_span_s.as_str())])}</small></div>
            </div>
            <div class="ds-panel">
                <span class="ds-label">{i18n::t("session.deltas_label")}</span>
                <div class="ds-deltas">
                    {deltas.into_iter().map(|(k, label, v)| view! {
                        <div><em>{label}</em><strong class=tone(k, v)>{fmt_delta(v)}</strong></div>
                    }).collect_view()}
                </div>
            </div>
            <div class="ds-grid2" style="margin-top: 14px">
                {rows_panel(i18n::t("session.heroes_vs_usual"), r.heroes.clone(), move |k| dim.with(|d| d.label(k)))}
                {rows_panel(i18n::t("session.maps_vs_usual"), r.maps.clone(), move |k| map_labels.with(|ml| ml.label(k)))}
            </div>
            {has_picks.then(|| view! {
                <div class="ds-gcards" style="margin-top: 14px">
                    {picks.into_iter().filter_map(|(label, g)| {
                        let g = g?;
                        let (m, me) = g.card();
                        let above_s = g.above().to_string();
                        let total_s = g.deltas.len().to_string();
                        let head = i18n::t_args(
                            "session.stats_above_usual",
                            &[("label", label.as_str()), ("above", above_s.as_str()), ("total", total_s.as_str())],
                        );
                        Some(view! {
                            <div>
                                <span class="ds-label">{head}</span>
                                <GameCard m=m me=me won=g.win />
                            </div>
                        })
                    }).collect_view()}
                </div>
            })}
        </section>
    }
}

/// "Your form" over the last 500 games in the archive (unchanged by the session review).
#[component]
fn YourForm() -> impl IntoView {
    let dim = use_dim();
    let operator = use_operator();
    let toons = use_owner_toons();
    let bus = expect_context::<LiveBus>();
    let matches = fetch_reference_json(
        move || {
            bus.matches.track(); // a parsed match re-reads the list
            "/api/matches?limit=500".to_string()
        },
        MatchSummary::list_from_json,
    );
    move || {
        let list = matches.get()?.ok()?;
        let names = operator.get();
        let handles = toons.get();
        let games = my_games(&list, &names, &handles);
        if games.is_empty() {
            return None;
        }
        let form: Vec<bool> = games.iter().map(|g| g.won).collect();
        let form_wins = form.iter().filter(|w| **w).count();
        let heroes6: Vec<_> = by_hero(&games).into_iter().take(6).collect();
        let max_hero = heroes6.first().map_or(1, |h| h.games);
        let modes = by_mode(&games, mode_name);
        let games_n = games.len();
        let games_n_s = games_n.to_string();
        let last_n_s = form.len().min(30).to_string();
        let form_wins_s = form_wins.to_string();
        let form_len_s = form.len().to_string();
        Some(view! {
            <section class="ds-sec">
                <SecHead num=3 title=i18n::t("session.your_form") sub=i18n::t_args("session.last_archive_games", &[("count", games_n_s.as_str())]) />
                <div class="ds-grid2">
                    <div class="ds-panel">
                        <span class="ds-label">{i18n::t_args("session.last_results", &[("count", last_n_s.as_str())])}</span>
                        <Pips games=form.iter().take(30).copied().collect() />
                        <div class="ds-formstats">
                            <div><strong>{pct_of(form_wins as u32, form.len() as u32)}<span>"%"</span></strong><em>{i18n::t_args("session.form_win_rate", &[("wins", form_wins_s.as_str()), ("total", form_len_s.as_str())])}</em></div>
                            <div><strong>{form.iter().take(10).filter(|w| **w).count()}<span>{format!("/{}", form.len().min(10))}</span></strong><em>{i18n::t("session.last_ten")}</em></div>
                        </div>
                        <span class="ds-label" style="margin-top: 22px">{i18n::t("session.by_mode")}</span>
                        {modes.into_iter().map(|t| {
                            let p = pct_of(t.wins, t.games);
                            view! {
                                <div class="ds-modrow">
                                    <span><span class=format!("ds-mode {}", mode_fam(&t.key))>{t.key.clone()}</span></span>
                                    <i class="ds-bar"><b style=format!("width: {p}%")></b></i>
                                    <em>{format!("{p}% · {}/{}", t.wins, t.games)}</em>
                                </div>
                            }
                        }).collect_view()}
                    </div>
                    <div class="ds-panel">
                        <span class="ds-label">{i18n::t("common.most_played")}</span>
                        {heroes6.into_iter().map(|h| {
                            let gs = h.games.to_string();
                            let ps = pct_of(h.wins, h.games).to_string();
                            view! {
                                <Link to=format!("/hero/{}", uri_component(&h.key)) class="ds-hrow">
                                    <Portrait hero=h.key.clone() size=34 />
                                    <span>{dim.with(|d| d.label(&h.key))}</span>
                                    <i class="ds-bar"><b style=format!("width: {}%", ((h.games * 100) as f64 / max_hero as f64).round())></b></i>
                                    <em>{i18n::t_args("common.games_short_pct", &[("games", gs.as_str()), ("pct", ps.as_str())])}</em>
                                </Link>
                            }
                        }).collect_view()}
                    </div>
                </div>
            </section>
        })
    }
}

/// Keep the latest match link usable while local fight analysis loads or when it is unavailable.
#[component]
fn SessionMoment(id: i64) -> impl IntoView {
    let data = fetch_reference_json(
        move || format!("/api/matches/{id}/insights"),
        MatchInsights::from_json,
    );
    view! {
        {move || data.get().and_then(Result::ok).and_then(|insights| {
            let fight = featured_fight(&insights)?;
            Some(view! {
                <div class="nexus-key-moment">
                    <span class="ds-kicker">{i18n::t("nexus.key_moment")}</span>
                    <strong>{fmt_clock(fight.start)}</strong>
                    <Link class="ds-btn small" to=format!("/match/{id}?moment={}", fight.start)>
                        {i18n::t("nexus.open_replay")}
                    </Link>
                </div>
            })
        })}
    }
}
