//! Session sources: `/ticker` (corner pill), `/widget` (last game card) and `/queue` (between-games panel).
//! Port of `web/src/pages/Ticker.tsx`, `Widget.tsx` and `Queue.tsx`; the computations live in
//! `storm_web_core::session` (tested natively).

use crate::frame::{
    operator_names, operator_settings, provide_dim, provide_maps, recent_matches, Avatar,
    OverlayFrame,
};
use leptos::prelude::*;
use storm_web_core::{
    heroes::Dim,
    i18n::{t, t_args, t_plural},
    maps::MapLabels,
    net,
    route::Anchor,
    session::*,
};
use storm_web_sources::options::WidgetOptions;

// ── /ticker ────────────────────────────────────────────────────────────────────

pub fn mount_ticker() {
    mount_to_body(standalone_ticker);
}

#[derive(Clone, PartialEq)]
struct TickerData {
    hero: Option<String>,
    wins: usize,
    losses: usize,
    streak: i32,
}

fn standalone_ticker() -> impl IntoView {
    provide_dim();
    let names = operator_names().read_only();
    let matches = recent_matches(200).read_only();
    view! {
        <OverlayFrame anchor=Anchor::TopRight top=250.0>
            {ticker_content(names, matches)}
        </OverlayFrame>
    }
}

pub fn ticker_content(
    names: ReadSignal<Vec<String>>,
    matches: ReadSignal<Vec<MatchSummary>>,
) -> impl IntoView {
    // the operator's session: today (local time), else the last day played
    let data = Memo::new(move |_| {
        let names = names.get();
        matches.with(|ms| {
            let all = operator_games(ms, &names, net::local_day);
            let (games, _) = session_games(&all, &net::today_local());
            let last = games.first()?;
            let wins = games.iter().filter(|g| g.won).count();
            let results: Vec<bool> = games.iter().map(|g| g.won).collect();
            Some(TickerData {
                hero: last.me.hero.clone(),
                wins,
                losses: games.len() - wins,
                streak: current_streak(&results),
            })
        })
    });
    // milestone flash: a brief glow/scale pulse + caption when the streak length just crossed 3/5/7/10 (not on
    // every re-render with the same value — only when it actually changed), settling back to the quiet pill.
    let flash = RwSignal::new(false);
    let last_streak = RwSignal::new(None::<i32>);
    Effect::new(move |_| {
        let Some(t) = data.get() else { return };
        let prev = last_streak.get_untracked();
        last_streak.set(Some(t.streak));
        if prev != Some(t.streak) && streak_milestone(t.streak).is_some() {
            flash.set(true);
            net::after_ms(4000, move || {
                flash.try_set(false); // the instance may have been removed
            });
        }
    });
    view! {
        {move || match data.get() {
            None => view! { <div></div> }.into_any(),
            Some(td) => {
                let is_flash = flash.get();
                let tone = if td.streak > 0 { "var(--win)" } else { "var(--loss)" }; // i18n-ignore
                let class = if is_flash {
                    format!("ticker-pill flash {}", if td.streak > 0 { "flash-win" } else { "flash-loss" }) // i18n-ignore
                } else {
                    "ticker-pill".to_string() // i18n-ignore
                };
                let caption = is_flash.then(|| streak_milestone_caption(td.streak)).flatten();
                view! {
                <div class=class style="display:inline-flex;align-items:center;gap:9px;background:rgba(14,16,22,.92);border:1px solid var(--hairline-strong);border-radius:999px;padding:6px 13px 6px 7px;box-shadow:0 6px 20px rgba(0,0,0,.5);font-size:15px">
                    <Avatar hero=td.hero size=24.0 />
                    <span class="mono" style="font-weight:600">
                        <span style="color:var(--win)">{td.wins}{t("result.win_letter")}</span>
                        <span style="color:var(--text-2)">"–"</span>
                        <span style="color:var(--loss)">{td.losses}{t("result.loss_letter")}</span>
                    </span>
                    {(td.streak != 0).then(|| view! {
                        <span class="mono" style=format!("font-size:12.5px;color:{}", if td.streak > 0 { "var(--win)" } else { "var(--loss)" })>
                            {if td.streak > 0 {
                                t_args("obs.ticker_streak_win", &[("count", &td.streak.to_string())])
                            } else {
                                t_args("obs.ticker_streak_loss", &[("count", &(-td.streak).to_string())])
                            }}
                        </span>
                    })}
                    {caption.map(|c| view! { <span class="ticker-caption" style=format!("color:{tone}")>{c}</span> })}
                </div>
                }
            }
            .into_any(),
        }}
    }
}

// ── /widget ────────────────────────────────────────────────────────────────────

pub fn mount_widget() {
    mount_to_body(standalone_widget);
}

#[derive(Clone, PartialEq)]
struct WidgetData {
    won: bool,
    hero: Option<String>,
    map: String,
    mode: (&'static str, &'static str),
    kad: (u32, u32, u32),
    kp: Option<u32>,
    award: Option<Award>,
    length: String,
    phrase: String,
    map_bg: Option<String>,
}

/// Summary of the last game from the operator's point of view (`?me=<in-game name>`, else a configured operator
/// name, else the first player).
fn standalone_widget() -> impl IntoView {
    provide_dim();
    provide_maps();
    let names = operator_names().read_only();
    let matches = recent_matches(1).read_only();
    let options = WidgetOptions::from_search(&net::search());
    view! {
        <OverlayFrame anchor=Anchor::TopRight top=250.0>
            {widget_content(options, names, matches)}
        </OverlayFrame>
    }
}

pub fn widget_content(
    options: WidgetOptions,
    names: ReadSignal<Vec<String>>,
    matches: ReadSignal<Vec<MatchSummary>>,
) -> impl IntoView {
    let dim = expect_context::<RwSignal<Dim>>();
    let data = Memo::new(move |_| {
        let names = names.get();
        matches.with(|ms| {
            let m = ms.first()?;
            let players = m.players.clone().unwrap_or_default();
            let me = pick_operator_for(m, options.me.as_deref(), &names);
            let won = me.is_some_and(|p| p.team.is_some() && m.winner == p.team);
            let (k, a, d) = me.map(kad).unwrap_or((0, 0, 0));
            let td = me.and_then(|p| p.takedowns).unwrap_or(0);
            let hero = me.and_then(|p| p.hero.clone());
            let hero_label = hero.as_deref().map(|h| dim.with(|x| x.label(h)));
            // `/widget` is unaffected by `/queue`'s trigger expansion and `brief_voice` toggle,
            // rendering the brief in the active UI language from the catalog (D9).
            let phrase = jarvis_phrase(
                won,
                hero_label.as_deref(),
                d,
                td,
                0,
                false,
                false,
                false,
                None,
                BriefVoice::On,
            )
            .unwrap_or_default();
            Some(WidgetData {
                won,
                kp: me.and_then(|p| kill_participation(&players, p)),
                award: award_label(me.and_then(|p| p.award.as_deref())),
                hero,
                map: m.map.clone().unwrap_or_default(),
                mode: mode_badge(m.mode),
                kad: (k, a, d),
                length: fmt_dur(m.length),
                phrase,
                map_bg: map_image(m.map.as_deref()),
            })
        })
    });
    view! {
        {move || match data.get() {
            None => view! { <div></div> }.into_any(),
            Some(w) => widget_card(w).into_any(),
        }}
    }
}

fn widget_card(w: WidgetData) -> impl IntoView {
    let dim = expect_context::<RwSignal<Dim>>();
    let map_labels = expect_context::<RwSignal<MapLabels>>();
    let tone = if w.won { "var(--win)" } else { "var(--loss)" }; // i18n-ignore
    let bg = match &w.map_bg {
        // map art under a heavy veil so the text stays readable
        Some(url) if storm_web_core::sanitize::url_safe(url, true) && !url.contains('\'') => {
            format!("background-image:linear-gradient(90deg, rgba(14,16,22,.96) 0%, rgba(14,16,22,.86) 55%, rgba(14,16,22,.68) 100%), url('{url}');")
            // i18n-ignore
        }
        _ => String::new(),
    };
    let (k, a, d) = w.kad;
    let hero_key = w.hero.clone();
    let map_key = w.map;
    view! {
        <div style=format!("max-width:360px;background-color:rgba(14,16,22,.92);{bg}background-size:cover;background-position:center 30%;border:1px solid {tone};border-radius:12px;padding:12px 14px;display:flex;align-items:center;gap:12px;box-shadow:0 8px 30px rgba(0,0,0,.5)")>
            <Avatar hero=w.hero size=44.0 />
            <div style="flex:1">
                <div style="font-size:13px;font-weight:600;display:flex;align-items:center;gap:7px">
                    <span style=format!("color:{tone}")>{if w.won { t("result.victory") } else { t("result.defeat") }}</span>
                    <span style="color:var(--text-2);font-weight:400">{move || format!("· {} · {}", hero_key.as_deref().map_or_else(|| "?".into(), |h| dim.with(|x| x.label(h))), map_labels.with(|ml| ml.label(&map_key)))}</span>
                    {w.award.map(|aw| view! {
                        <span style=format!("margin-left:auto;font-size:10.5px;font-weight:700;padding:2px 7px;border-radius:999px;color:{};background:{};box-shadow:{};white-space:nowrap",
                            if aw.mvp { "#1a1500" } else { "var(--text)" },
                            if aw.mvp { "linear-gradient(90deg,#f5c542,#e0a818)" } else { "rgba(255,255,255,.1)" },
                            if aw.mvp { "0 0 10px rgba(245,197,66,.5)" } else { "none" })>
                            {if aw.mvp { t("award.mvp_badge") } else { format!("{} {}", aw.icon, aw.label) }}
                        </span>
                    })}
                </div>
                <div class="mono" style="font-size:12px;color:#cfd3e0;margin-top:3px">
                    {format!("{k}/{a}/{d}")}
                    {w.kp.map(|kp| view! { <span style="color:var(--text-2)">{t_args("obs.kp_suffix", &[("kp", &kp.to_string())])}</span> })}
                    <span style="color:var(--text-2)">" · "</span>
                    <span class=format!("bdg {}", w.mode.1)>{w.mode.0}</span>
                    <span style="color:var(--text-2)">{format!(" · {}", w.length)}</span>
                </div>
                <div style="font-size:11px;color:var(--u-nexus);font-style:italic;margin-top:5px">
                    {t_args("obs.jarvis_quote", &[("phrase", &w.phrase)])}
                </div>
            </div>
        </div>
    }
}

// ── /queue ─────────────────────────────────────────────────────────────────────

pub fn mount_queue() {
    mount_to_body(standalone_queue);
}

#[derive(Clone, PartialEq)]
struct QueueRow {
    won: bool,
    map: String,
    mode: (&'static str, &'static str),
    hero: Option<String>,
    account: Option<String>,
    award: Option<Award>,
    kad: (u32, u32, u32),
}

#[derive(Clone, PartialEq)]
struct QueueData {
    label: String,
    day: Option<String>,
    wins: usize,
    losses: usize,
    games: usize,
    wr: u32,
    streak: i32,
    by_mode: Vec<(Option<i64>, u32, u32)>,
    /// Oldest first, for the W/L dots.
    chrono: Vec<(i64, bool, String)>,
    rows: Vec<QueueRow>,
    heroes: Vec<(String, u32, u32)>,
    totals: SessionTotals,
    jarvis: Option<String>,
}

/// Between-games panel: tonight's record, recent games, heroes played, KDA and a Jarvis line, next to framed
/// slots for the camera and the game capture. English UI, transparent background.
fn standalone_queue() -> impl IntoView {
    provide_dim();
    provide_maps();
    let (names, voice) = operator_settings();
    let names = names.read_only();
    let voice = voice.read_only();
    let matches = recent_matches(200).read_only();
    queue_content(names, matches, voice)
}

pub fn queue_content(
    names: ReadSignal<Vec<String>>,
    matches: ReadSignal<Vec<MatchSummary>>,
    voice: ReadSignal<BriefVoice>,
) -> impl IntoView {
    let dim = expect_context::<RwSignal<Dim>>();
    let map_labels = expect_context::<RwSignal<MapLabels>>();
    let data = Memo::new(move |_| {
        let names = names.get();
        let voice = voice.get();
        matches.with(|ms| {
            let all = operator_games(ms, &names, net::local_day);
            let (games, is_today) = session_games(&all, &net::today_local());
            let multi = names.len() > 1;
            let wins = games.iter().filter(|g| g.won).count();
            let results: Vec<bool> = games.iter().map(|g| g.won).collect();
            let streak = current_streak(&results);
            let n = games.len();
            // `/queue` has no live lobby subscription (that is `/nemesis`'s `GET /api/lobby`
            // feed) and no persisted "current nemesis" toon, so threading a real nemesis check
            // through here would mean adding a new live dependency just for this one line — per
            // the spec, the trigger degrades to always-false instead (the toon-intersection
            // logic itself, `beat_nemesis`, is implemented and unit tested for when a nemesis
            // toon becomes available here, see docs/specs/2026-11-21-butler-brief-full-fledged.md).
            let best_kda = is_session_best_kda(&games);
            QueueData {
                label: if is_today || n == 0 {
                    t("obs.todays_session")
                } else {
                    t("obs.last_session")
                },
                day: (!is_today && n > 0).then(|| games[0].day.clone()),
                wins,
                losses: n - wins,
                games: n,
                wr: if n > 0 {
                    (100.0 * wins as f64 / n as f64).round() as u32
                } else {
                    0
                },
                streak,
                by_mode: record_by(&games, |g| g.m.mode),
                chrono: games
                    .iter()
                    .rev()
                    .map(|g| (g.m.id, g.won, g.m.map.clone().unwrap_or_default()))
                    .collect(),
                rows: games
                    .iter()
                    .take(8)
                    .map(|g| QueueRow {
                        won: g.won,
                        map: g.m.map.clone().unwrap_or_default(),
                        mode: mode_badge(g.m.mode),
                        hero: g.me.hero.clone(),
                        account: if multi {
                            g.me.name.clone().filter(|n| !n.is_empty())
                        } else {
                            None
                        },
                        award: award_label(g.me.award.as_deref()),
                        kad: kad(g.me),
                    })
                    .collect(),
                heroes: record_by(&games, |g| g.me.hero.clone().unwrap_or_else(|| "?".into()))
                    .into_iter()
                    .take(10)
                    .collect(),
                totals: session_totals(&games),
                jarvis: games.first().and_then(|g| {
                    let mvp = award_label(g.me.award.as_deref()).is_some_and(|a| a.mvp);
                    let hero_label = g.me.hero.as_deref().map(|h| dim.with(|x| x.label(h)));
                    let map_label =
                        g.m.map
                            .as_deref()
                            .map(|m| map_labels.with(|ml| ml.label(m)));
                    jarvis_phrase(
                        g.won,
                        hero_label.as_deref(),
                        g.me.deaths.unwrap_or(0),
                        g.me.takedowns.unwrap_or(0),
                        streak,
                        mvp,
                        beat_nemesis(g.won, &[], None),
                        best_kda,
                        map_label.as_deref(),
                        voice,
                    )
                }),
            }
        })
    });
    view! {
        <div style="width:1920px;height:1080px;display:grid;grid-template-columns:minmax(0,1.5fr) minmax(0,1fr);gap:18px;padding:24px;box-sizing:border-box">
            {move || queue_panel(data.get())}
            // Right column: camera and game are framed slots to drop the OBS sources into.
            <div style="display:grid;grid-template-rows:1fr 1fr;gap:18px;height:100%;min-height:0;box-sizing:border-box">
                <Frame label=t("obs.frame_camera") />
                <Frame label=t("obs.frame_game_queue") />
            </div>
        </div>
    }
}

fn queue_panel(q: QueueData) -> impl IntoView {
    let t_tot = &q.totals;
    let n = q.games.max(1) as f64;
    let kda_color = if t_tot.kda >= 3.0 {
        "var(--win)" // i18n-ignore
    } else {
        "#cfd3e0" // i18n-ignore
    };
    let avg = format!(
        "{}/{}/{}",
        to_fixed1(t_tot.kills as f64 / n),
        to_fixed1(t_tot.assists as f64 / n),
        to_fixed1(t_tot.deaths as f64 / n)
    );
    let takedowns = t_plural(
        "obs.takedowns",
        i64::from(t_tot.takedowns),
        &[("count", &t_tot.takedowns.to_string())],
    );
    let avg_len = t_tot
        .avg_len
        .map(|l| t_args("obs.avg_suffix", &[("dur", &fmt_dur(Some(l)))]));
    let modes = (q.by_mode.len() >= 2).then(|| {
        q.by_mode
            .iter()
            .map(|(mode, w, l)| {
                let mb = mode_badge(*mode);
                view! {
                    <span style="display:inline-flex;align-items:center;gap:6px;font-size:14px">
                        <span class=format!("bdg {}", mb.1)>{mb.0}</span>
                        <span class="mono">
                            <span style="color:var(--win)">{*w}</span>"–"<span style="color:var(--loss)">{*l}</span>
                        </span>
                    </span>
                }
            })
            .collect_view()
    });
    let dim = expect_context::<RwSignal<Dim>>();
    let map_labels = expect_context::<RwSignal<MapLabels>>();
    let last_idx = q.chrono.len().saturating_sub(1);
    let dots = q.chrono.iter().enumerate().map(|(i, (_, won, map))| {
        let last = i == last_idx;
        let won = *won;
        let map_key = map.clone();
        view! {
            <span title=move || format!("{} · {}", if won { t("result.win_letter") } else { t("result.loss_letter") }, map_labels.with(|ml| ml.label(&map_key)))
                style=format!("width:17px;height:17px;border-radius:5px;background:{};opacity:{};box-shadow:{}",
                    if won { "var(--win)" } else { "var(--loss)" },
                    if last { "1" } else { "0.82" },
                    if last { "0 0 0 2px rgba(255,255,255,.35)" } else { "none" })></span>
        }
    }).collect_view();
    let rows = q.rows.iter().map(|r| {
        let (k, a, d) = r.kad;
        let map_key = r.map.clone();
        view! {
            <div style="display:flex;align-items:center;gap:10px;padding:7px 0;border-bottom:1px solid var(--hairline);font-size:15px">
                <span class=format!("bdg {}", r.mode.1)>{r.mode.0}</span>
                <Avatar hero=r.hero.clone() size=28.0 />
                <span style="flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">
                    {move || map_labels.with(|ml| ml.label(&map_key))}
                    {r.account.clone().map(|a| view! { <span class="muted" style="font-size:11px;margin-left:8px">{format!("· {a}")}</span> })}
                </span>
                {r.award.clone().map(|aw| if aw.mvp {
                    view! { <span title=t("award.mvp") style="font-size:10px;font-weight:700;padding:1px 6px;border-radius:999px;color:#1a1500;background:linear-gradient(90deg,#f5c542,#e0a818)">{t("award.mvp_badge")}</span> }.into_any()
                } else {
                    view! { <span title=aw.label.clone() style="font-size:13px">{aw.icon}</span> }.into_any()
                })}
                <span class=format!("bdg {}", if r.won { "b-win" } else { "b-loss" })>{if r.won { t("result.win_letter") } else { t("result.loss_letter") }}</span>
                <span class="mono" style="color:#cfd3e0">{format!("{k}/{a}/{d}")}</span>
            </div>
        }
    }).collect_view();
    let heroes = q.heroes.iter().map(|(h, w, l)| {
        let hero_key = h.clone();
        view! {
            <div style="display:flex;align-items:center;gap:9px;margin-bottom:6px;font-size:14px">
                <Avatar hero=Some(h.clone()) size=24.0 />
                <span style="flex:1">{move || dim.with(|x| x.label(&hero_key))}</span>
                <span class="mono" style="color:#cfd3e0">
                    <span style="color:var(--win)">{*w}</span>"–"<span style="color:var(--loss)">{*l}</span>
                </span>
            </div>
        }
    }).collect_view();
    let summary = t_plural(
        "obs.queue_summary",
        q.games as i64,
        &[
            ("streak", &streak_label(q.streak)),
            ("count", &q.games.to_string()),
            ("rate", &q.wr.to_string()),
        ],
    );
    view! {
        <div style="background:rgba(14,16,22,.92);border:1px solid var(--hairline-strong);border-radius:16px;padding:22px 26px;box-shadow:0 8px 30px rgba(0,0,0,.5);height:100%;box-sizing:border-box;display:flex;flex-direction:column;overflow:hidden">
            <div style="display:flex;align-items:baseline;gap:10px">
                <span style="font-size:22px;font-weight:600;letter-spacing:.04em">{q.label}</span>
                {q.day.clone().map(|d| view! { <span class="mono" style="font-size:13px;color:var(--text-2)">{net::fmt_day(&d)}</span> })}
                <span class="mono" style="margin-left:auto;font-size:24px">
                    <span style="color:var(--win)">{q.wins}{t("result.win_letter")}</span>" – "<span style="color:var(--loss)">{q.losses}{t("result.loss_letter")}</span>
                </span>
            </div>
            <div class="mono" style="font-size:13px;color:var(--text-2);margin-top:4px">
                {summary}
            </div>
            {modes.map(|m| view! { <div style="display:flex;flex-wrap:wrap;gap:12px;margin-top:8px">{m}</div> })}
            {(!q.chrono.is_empty()).then(|| view! { <div style="display:flex;flex-wrap:wrap;gap:5px;margin-top:16px">{dots}</div> })}
            <div class="kick" style="margin:18px 0 6px;font-size:12px">{t("obs.recent_games")}</div>
            {rows}
            {(q.games == 0).then(|| view! { <div style="font-size:14px;color:var(--text-2)">{t("obs.no_games_today")}</div> })}
            <div style="display:flex;gap:28px;margin-top:20px">
                <div style="flex:1">
                    <div class="kick" style="margin:0 0 8px;font-size:12px">{t("obs.heroes_today")}</div>
                    {if q.heroes.is_empty() { view! { <span style="font-size:13px;color:var(--text-2)">"—"</span> }.into_any() } else { heroes.into_any() }}
                </div>
                {(q.games > 0).then(|| view! {
                    <div style="flex:1">
                        <div class="kick" style="margin:0 0 8px;font-size:12px">{t("obs.session")}</div>
                        <div style="display:flex;align-items:baseline;gap:8px">
                            <span class="mono" style=format!("font-size:28px;font-weight:700;color:{kda_color}")>{to_fixed1(t_tot.kda)}</span>
                            <span class="muted" style="font-size:12px">{t("obs.kda_ratio")}</span>
                        </div>
                        <div class="mono" style="font-size:13px;color:var(--text-2);margin-top:8px;line-height:1.8">
                            <div>{t("obs.avg_prefix")}<span style="color:#cfd3e0">{avg}</span>{t("obs.per_game_suffix")}</div>
                            <div>{takedowns}{avg_len}</div>
                        </div>
                    </div>
                })}
            </div>
            // spacer pushes the Jarvis line to the bottom of the full-height panel
            <div style="flex:1;min-height:16px"></div>
            {q.jarvis.map(|j| view! {
                <div style="font-size:16px;color:var(--u-nexus);font-style:italic;border-top:1px solid var(--hairline);padding-top:14px">
                    {t_args("obs.jarvis_quote", &[("phrase", &j)])}
                </div>
            })}
        </div>
    }
}

/// Bordered placeholder zone: align the matching OBS source (camera / game capture) inside it.
#[component]
fn Frame(label: String) -> impl IntoView {
    view! {
        <div style="position:relative;border:1.5px dashed var(--hairline-strong);border-radius:12px;min-height:0">
            <span class="kick" style="position:absolute;top:10px;left:14px;font-size:11px">{label}</span>
        </div>
    }
}
