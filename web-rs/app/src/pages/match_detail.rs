//! Match detail: header and verdict, draft, scoreboard, level advantage, team XP, timeline, chat, taunts and pings,
//! full data. The data is the rich storm-stats JSON, read as `serde_json::Value`.
//! The Replay 2D tab is `replay.rs`.
//! Port of `web/src/pages/MatchDetail.tsx`.

use crate::loading::{LoadingBlock, Shape};
use std::{collections::HashMap, sync::Arc};

use leptos::{prelude::*, task::spawn_local, web_sys};
use leptos_router::hooks::{use_location, use_params_map};
use serde_json::Value;
use storm_web_core::{
    aggregates::{has_map_art, minimap_image},
    card::{build_card, CardInput},
    herodetail::{decamelize, DimTalent},
    insights::MatchInsights,
    matchdetail::{
        announce_label, arr, ban_hero, ban_phase, bar_width, chat_count, chat_counts_by_toon,
        chat_shown, chat_transcript, col_maxes, count, fmt_clock, fmt_k, get, idx, is_num,
        level_adv, num, num_eq, pings, score_rows, some, target, text, timeline_events,
        timeline_max, truthy, xp_lines, ChatFilter, EvKind, Mark, COLS, MSG_ANNOUNCE, MSG_CHAT,
        MSG_PING,
    },
    net,
    route::{replay_moment, uri_component},
    session::fmt_dur,
};

use crate::{
    matchui::{AwardTag, ModeTag},
    pages::match_insights::{MatchInsightsSections, Who},
    ui::{
        fetch_reference, map_art, portrait_src, use_dim, use_maps, use_operator, use_owner_toons,
        use_talents, Link, Portrait, SecHead, Tone,
    },
};

/// `id` of the chat section: the section chip, the header count and the scoreboard badges all
/// scroll to it, so the anchor is named once.
const CHAT_ANCHOR: &str = "sec-chat";

/// Scrolls a section of the page into view. `.ds-sec { scroll-margin-top }` keeps the heading clear
/// of the sticky top bar and of the section chips.
fn scroll_to(anchor: &str) {
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(anchor))
    {
        el.scroll_into_view_with_bool(true);
    }
}

fn pill(on: bool) -> &'static str {
    if on {
        "ds-pill on"
    } else {
        "ds-pill"
    }
}

fn tone_of(team: i64) -> Tone {
    if team == 1 {
        Tone::Red
    } else {
        Tone::Blue
    }
}

/// Talent build of a player as chips in level order.
#[component]
fn TalentStrip(picks: Vec<String>, talents: RwSignal<HashMap<String, DimTalent>>) -> impl IntoView {
    (!picks.is_empty()).then(|| {
        view! {
            <div class="ds-talents">
                {picks.into_iter().enumerate().map(|(i, tid)| {
                    let info = {
                        let tid = tid.clone();
                        move || talents.with(|m| m.get(&tid).cloned())
                    };
                    let (title_info, tier_info, name_info) = (info.clone(), info.clone(), info);
                    let fallback = decamelize(&tid);
                    view! {
                        <span class="ds-talent" title=move || format!("Tier {}{}", i + 1, title_info().map(|t| format!(" · {}", t.label())).unwrap_or_default())>
                            <b>{move || tier_info().map_or(i as i64 + 1, |t| t.tier)}</b>
                            {move || name_info().map_or(fallback.clone(), |t| t.label().to_string())}
                        </span>
                    }
                }).collect_view()}
            </div>
        }
    })
}

#[component]
fn ScoreTable(
    players: Arc<Vec<Value>>,
    team: i64,
    label: &'static str,
    adv: RwSignal<bool>,
    me_toon: Option<String>,
    maxes: Vec<f64>,
    talents: RwSignal<HashMap<String, DimTalent>>,
    /// Chat messages per toon handle, for the badge that opens the feed on that player.
    chat: Arc<HashMap<String, usize>>,
    /// Called with a toon handle when its badge is pressed.
    pick: Callback<String>,
) -> impl IntoView {
    let dim = use_dim();
    let refs: Vec<&Value> = players.iter().collect();
    let rows = score_rows(&refs, team);
    let red = team == 1;
    let cols = move || {
        COLS.iter()
            .enumerate()
            .filter(|(_, c)| !c.adv || adv.get())
            .collect::<Vec<_>>()
    };
    let total_k: f64 = rows.iter().map(|r| r.kills).sum();
    let total_d: f64 = rows.iter().map(|r| r.deaths).sum();
    let col_totals: Vec<f64> = (0..COLS.len())
        .map(|i| rows.iter().map(|r| r.vals[i]).sum())
        .collect();
    let rows = Arc::new(rows);
    let maxes = Arc::new(maxes);
    let col_totals = Arc::new(col_totals);
    let (rows_b, maxes_b) = ((*rows).clone(), maxes.clone());
    view! {
        <div class="ds-panel flush scroll" style="margin-top: 14px">
            <table class="ds-table">
                <thead>
                    <tr>
                        <th class=if red { "ds-them" } else { "ds-us" }>{label}</th>
                        <th>"K/D/A"</th>
                        {move || cols().into_iter().map(|(_, c)| view! { <th>{c.label}</th> }).collect_view()}
                    </tr>
                </thead>
                <tbody>
                    {rows_b.into_iter().map(|r| {
                        let me = me_toon.as_deref() == Some(r.toon.as_str());
                        let (vals, maxes) = (r.vals.clone(), maxes_b.clone());
                        let cells = move || cols().into_iter().map(|(i, c)| {
                            let v = vals[i];
                            if c.bar {
                                view! {
                                    <td><div class="ds-cell"><span>{fmt_k(v)}</span>
                                        <i class=if red { "ds-bar red" } else { "ds-bar" }><b style=format!("width: {}%", bar_width(v, maxes[i]))></b></i></div></td>
                                }.into_any()
                            } else {
                                view! { <td><span class="ds-num">{net::fmt_n(v)}</span></td> }.into_any()
                            }
                        }).collect_view();
                        let tal = r.talents.clone().map(|picks| {
                            view! {
                                <tr class=if me { "me tal" } else { "tal" }>
                                    <td colspan=move || (cols().len() + 2).to_string()><TalentStrip picks=picks talents=talents /></td>
                                </tr>
                            }
                        });
                        // Only a player who spoke gets a badge: a `0` on eight rows would be noise.
                        let said = chat.get(&r.toon).copied().unwrap_or(0);
                        let (badge_toon, badge_name) = (r.toon.clone(), r.name.clone());
                        let badge = (said > 0).then(|| view! {
                            <button type="button" class="ds-pill ds-chatbadge"
                                title=format!("{said} chat message{} from {badge_name} — opens the chat on this player", if said > 1 { "s" } else { "" })
                                on:click=move |_| pick.run(badge_toon.clone())>{format!("\u{1f4ac} {said}")}</button>
                        });
                        let hero_lbl = r.hero.clone();
                        view! {
                            <tr class=if me { "me" } else { "" }>
                                <td>
                                    <Link to=format!("/player/{}", uri_component(&r.toon)) class="ds-who">
                                        <Portrait hero=r.hero.clone() size=36 tone=tone_of(team) />
                                        <div><strong>{move || dim.with(|d| d.label(&hero_lbl))}</strong><em>{r.name.clone()}</em></div>
                                        <AwardTag raw=r.award.clone() />
                                    </Link>
                                    {badge}
                                </td>
                                <td class="ds-kda">{r.kills}<i>"/"</i>{r.deaths}<i>"/"</i>{r.assists}</td>
                                {cells}
                            </tr>
                            {tal}
                        }
                    }).collect_view()}
                    <tr class="total">
                        <td>"Team total"</td>
                        <td>{format!("{total_k}/{total_d}")}</td>
                        {move || cols().into_iter().map(|(i, c)| view! { <td>{if c.total { net::fmt_n(col_totals[i]) } else { String::new() }}</td> }.into_any()).collect_view()}
                    </tr>
                </tbody>
            </table>
        </div>
    }
}

/// Timeline of the events: a track of marks plus the list. Colour is the team that scores.
#[component]
fn MatchTimeline(m: Arc<Value>, players: Arc<Value>, n: u32) -> impl IntoView {
    let evs = timeline_events(&m, &players);
    if evs.is_empty() {
        return None;
    }
    let max_t = timeline_max(num(get(&m, "length")), &evs);
    let col = |team: i64| {
        if team == 0 {
            "var(--tm-blue)"
        } else {
            "var(--tm-red)"
        }
    };
    let sub = format!(
        "{} events · kills below the line, 🏰 structures and 🎯 objectives above",
        evs.len()
    );
    let marks = evs.iter().map(|e| {
        let left = format!("{}%", (e.t / max_t) * 100.0);
        let title = format!("{} · {}", fmt_dur(Some(e.t)), e.label);
        match e.kind {
            EvKind::Kill => view! { <span class="k" title=title style=format!("left: {left}; background: {}", col(e.team))></span> }.into_any(),
            k => view! {
                <span class="pin" title=title style=format!("left: {left}; top: {}px; border-bottom: 2px solid {}", if k == EvKind::Obj { 0 } else { 12 }, col(e.team))>{if k == EvKind::Obj { "🎯" } else { "🏰" }}</span>
            }.into_any(),
        }
    }).collect_view();
    let rows = evs.iter().map(|e| {
        let icon = match e.kind {
            EvKind::Kill => "⚔️",
            EvKind::Struct => "🏰",
            EvKind::Obj => "🎯",
        };
        view! {
            <div class=format!("ds-ev-row {}", if e.team == 0 { "blue" } else { "red" })>
                <span class="t">{fmt_dur(Some(e.t))}</span>
                <span>{icon}</span>
                {(e.kind == EvKind::Kill).then(|| e.hero.clone()).flatten().map(|h| view! { <Portrait hero=h size=20 /> })}
                <span>{e.label.clone()}</span>
                <span class=if e.team == 0 { "ds-us" } else { "ds-them" } style="margin-left: auto; font-size: 10px; font-family: var(--mono)">{if e.team == 0 { "BLUE" } else { "RED" }}</span>
            </div>
        }
    }).collect_view();
    Some(view! {
        <section class="ds-sec" id="sec-timeline">
            <SecHead num=n title="Timeline" sub=sub />
            <div class="ds-panel">
                <div class="ds-track"><div class="base"></div>{marks}</div>
                <div class="ds-lvl-legend"><span>"0:00"</span><span>{fmt_dur(Some(max_t))}</span></div>
            </div>
            <div class="ds-panel flush ds-evlist" style="margin-top: 12px">{rows}</div>
        </section>
    })
}

#[component]
fn ChatLog(
    m: Arc<Value>,
    players: Arc<Value>,
    n: u32,
    /// Shared with the scoreboard badges, which open the feed on one player.
    filter: RwSignal<ChatFilter>,
    /// Context line of the copy exports (map, date, duration): the transcript lines do not carry it.
    header: String,
    /// Called with a message's time in seconds: shows that moment in the Replay 2D tab.
    on_seek: Callback<f64>,
) -> impl IntoView {
    let msgs = Arc::new(get(&m, "messages").clone());
    let total = chat_count(&msgs);
    let kind_count = |t: i64| {
        arr(&msgs)
            .iter()
            .filter(|x| num_eq(get(x, "type"), t))
            .count()
    };
    let (ping, announce) = (kind_count(MSG_PING), kind_count(MSG_ANNOUNCE));
    // Speakers only — blue team first, then the loudest: a silent player gets no chip at all.
    let mut speakers: Vec<(String, String, i64, usize)> = chat_counts_by_toon(&msgs)
        .into_iter()
        .map(|(toon, said)| {
            let p = get(&players, &toon);
            let name = text(get(p, "name")).unwrap_or(&toon).to_string();
            let team = if is_num(get(p, "team"), 1.0) { 1 } else { 0 };
            (toon, name, team, said)
        })
        .collect();
    speakers.sort_by(|a, b| a.2.cmp(&b.2).then(b.3.cmp(&a.3)).then(a.1.cmp(&b.1)));
    // Only the recipients the replay carries get a chip: observer messages are discarded by the
    // parser, so an `obs` chip would never match anything.
    let recipients: Vec<i64> = [0_i64, 1, 4]
        .into_iter()
        .filter(|r| {
            arr(&msgs)
                .iter()
                .any(|x| num_eq(get(x, "type"), MSG_CHAT) && is_num(get(x, "recipient"), *r as f64))
        })
        .collect();
    let toast = RwSignal::new(None::<(String, bool)>);
    let flash = Callback::new(move |t: String| {
        let bad = t.starts_with('\u{2717}');
        toast.set(Some((t, bad)));
        net::after_ms(6000, move || toast.set(None));
    });
    let copy = {
        let (msgs, players, header) = (msgs.clone(), players.clone(), header);
        move |markdown: bool| {
            let out = chat_transcript(&msgs, &players, &filter.get_untracked(), &header, markdown);
            spawn_local(async move {
                if out.trim().is_empty() {
                    flash.run(
                        "\u{2717} nothing to copy \u{2014} the filter hides every message".into(),
                    );
                    return;
                }
                let lines = out.lines().filter(|l| l.starts_with('[')).count();
                flash.run(match net::copy_text(&out).await {
                    Ok(()) => format!(
                        "\u{2713} {lines} line{} copied",
                        if lines == 1 { "" } else { "s" }
                    ),
                    Err(_) => {
                        "\u{2717} could not copy \u{2014} the browser refused the clipboard".into()
                    }
                });
            });
        }
    };
    let (copy_plain, copy_md) = (copy.clone(), copy);
    // Keeping the kinds out of `reset` is deliberate: pings and callouts are what the feed shows,
    // not a filter over it, and the counter stays quiet for them.
    let reset = move || {
        filter.update(|f| {
            *f = ChatFilter {
                pings: f.pings,
                announces: f.announces,
                ..Default::default()
            }
        })
    };
    let toggle_team =
        move |t: i64| filter.update(|f| f.team = if f.team == Some(t) { None } else { Some(t) });
    let toggle_recipient = move |r: i64| {
        filter.update(|f| {
            f.recipient = if f.recipient == Some(r) {
                None
            } else {
                Some(r)
            }
        })
    };
    let toggle_player = move |toon: String| {
        filter.update(|f| match f.players.iter().position(|p| *p == toon) {
            Some(i) => {
                f.players.remove(i);
            }
            None => f.players.push(toon),
        })
    };
    let (feed_msgs, feed_players) = (msgs.clone(), players.clone());
    let counter_msgs = msgs.clone();
    // Arriving from the chat search: `#msg-<loop>` names a row of this feed. The rows only exist
    // once the match JSON has loaded and this component is built, so the scroll is attempted from
    // here rather than on page load, and only for that one anchor shape.
    if let Some(id) = web_sys::window()
        .and_then(|w| w.location().hash().ok())
        .and_then(|h| h.strip_prefix('#').map(str::to_string))
        .filter(|id| id.starts_with("msg-"))
    {
        net::after_ms(60, move || scroll_to(&id));
    }
    view! {
        <section class="ds-sec" id=CHAT_ANCHOR>
            <SecHead num=n title="Match chat" sub="search it, or click a player to read only them" />
            <div class="ds-panel flush">
                <div class="ds-panel-hd ds-pills">
                    <span class="ds-pill on">{move || {
                        let f = filter.get();
                        if !f.narrows() {
                            return format!("{total} messages");
                        }
                        // Count messages against messages: pings and callouts are extra lines with
                        // their own pills, so letting them into the numerator could print `105 / 98`.
                        let shown = chat_shown(&counter_msgs, &f)
                            .into_iter()
                            .filter(|x| num_eq(get(x, "type"), MSG_CHAT))
                            .count();
                        format!("{shown} / {total} messages")
                    }}</span>
                    {(ping > 0).then(|| view! {
                        <button type="button" class=move || pill(filter.get().pings) aria-pressed=move || filter.get().pings.to_string()
                            on:click=move |_| filter.update(|f| f.pings = !f.pings)>{format!("pings ({ping})")}</button>
                    })}
                    {(announce > 0).then(|| view! {
                        <button type="button" class=move || pill(filter.get().announces) aria-pressed=move || filter.get().announces.to_string()
                            on:click=move |_| filter.update(|f| f.announces = !f.announces)>{format!("callouts ({announce})")}</button>
                    })}
                    {[0_i64, 1].map(|t| {
                        let label = if t == 0 { "blue only" } else { "red only" };
                        view! {
                            <button type="button" class=move || pill(filter.get().team == Some(t)) aria-pressed=move || (filter.get().team == Some(t)).to_string()
                                on:click=move |_| toggle_team(t)>{label}</button>
                        }
                    }).collect_view()}
                    {recipients.into_iter().map(|r| {
                        let label = target(&Value::from(r as f64)).unwrap_or("?");
                        view! {
                            <button type="button" class=move || pill(filter.get().recipient == Some(r)) aria-pressed=move || (filter.get().recipient == Some(r)).to_string()
                                title=format!("only messages sent to {label}")
                                on:click=move |_| toggle_recipient(r)>{format!("to {label}")}</button>
                        }
                    }).collect_view()}
                    <button type="button" class="ds-btn" title="Copy the shown messages as plain text" on:click=move |_| copy_plain(false)>"Copy text"</button>
                    <button type="button" class="ds-btn" title="Copy the shown messages as Markdown, ready to paste into Discord or a forum" on:click=move |_| copy_md(true)>"Copy Markdown"</button>
                    {move || filter.get().narrows().then(|| view! {
                        <button type="button" class="ds-pill" on:click=move |_| reset()>"reset filters"</button>
                    })}
                </div>
                {(!speakers.is_empty()).then(|| view! {
                    <div class="ds-panel-hd ds-pills">
                        <input class="ds-input" type="search" style="padding: 6px 10px; font-size: 12px; min-width: 170px"
                            placeholder="search the chat" aria-label="Search the chat"
                            prop:value=move || filter.get().q
                            on:input=move |e| { let v = event_target_value(&e); filter.update(|f| f.q = v); } />
                        {speakers.into_iter().map(|(toon, name, team, said)| {
                            let side = if team == 1 { "red" } else { "blue" };
                            let (on_toon, cls_toon, aria_toon) = (toon.clone(), toon.clone(), toon);
                            view! {
                                <button type="button" class=move || pill(filter.get().players.contains(&cls_toon))
                                    aria-pressed=move || filter.get().players.contains(&aria_toon).to_string()
                                    title=format!("{name} \u{2014} {side} team, {said} message{}", if said == 1 { "" } else { "s" })
                                    on:click=move |_| toggle_player(on_toon.clone())>{format!("{name} ({said})")}</button>
                            }
                        }).collect_view()}
                    </div>
                })}
                {move || {
                    let f = filter.get();
                    let shown = chat_shown(&feed_msgs, &f);
                    if shown.is_empty() {
                        // Say which of the two empties this is: a quiet game, or a filter that hides everything.
                        return if total == 0 && ping == 0 && announce == 0 {
                            view! { <div class="ds-empty-row">"No chat in this replay. Observer messages are discarded when the replay is parsed (hots-parser parity), so a game played with an observer can look silent."</div> }.into_any()
                        } else if f.narrows() {
                            view! { <div class="ds-empty-row">"No message matches the filter. "
                                <button type="button" class="ds-pill" on:click=move |_| reset()>"reset filters"</button></div> }.into_any()
                        } else {
                            view! { <div class="ds-empty-row">"No message."</div> }.into_any()
                        };
                    }
                    shown.into_iter().map(|msg| {
                        let toon = text(get(msg, "player")).unwrap_or("");
                        let p = get(&feed_players, toon);
                        let team = get(msg, "team");
                        let who_class = if is_num(team, 0.0) { "who ds-us" } else if is_num(team, 1.0) { "who ds-them" } else { "who muted" };
                        let name = text(get(p, "name")).unwrap_or(toon).to_string();
                        let hero = text(get(p, "hero")).filter(|h| !h.is_empty()).map(str::to_string);
                        let body = if num_eq(get(msg, "type"), MSG_CHAT) {
                            view! {
                                <span class="ds-tag award">{target(get(msg, "recipient")).unwrap_or("?")}</span>
                                <span class="msg">{text(get(msg, "text")).unwrap_or("").to_string()}</span>
                            }.into_any()
                        } else {
                            let label = if num_eq(get(msg, "type"), MSG_PING) {
                                format!("ping {}", target(get(msg, "recipient")).unwrap_or("")).trim().to_string()
                            } else {
                                announce_label(get(msg, "announcement")).to_string()
                            };
                            view! { <span class="muted" style="font-size: 11px; padding-top: 3px">{label}</span> }.into_any()
                        };
                        let at = num(get(msg, "time"));
                        let clock = fmt_clock(at);
                        view! {
                            <div class="ds-chat-row" id=format!("msg-{}", num(get(msg, "loop")) as i64)>
                                <button type="button" class="t" title=format!("Show {clock} in the Replay 2D viewer")
                                    on:click=move |_| on_seek.run(at)>{clock.clone()}</button>
                                {match hero {
                                    Some(h) => view! { <Portrait hero=h size=22 tone=tone_of(if is_num(team, 1.0) { 1 } else { 0 }) /> }.into_any(),
                                    None => view! { <span style="width: 22px"></span> }.into_any(),
                                }}
                                <span class=who_class title=toon.to_string()>{name}</span>
                                {body}
                            </div>
                        }
                    }).collect_view().into_any()
                }}
            </div>
            {move || toast.get().map(|(t, bad)| view! { <div class=if bad { "ds-toast bad" } else { "ds-toast" } role="status">{t}</div> })}
        </section>
    }
}

#[component]
fn BmTable(players: Arc<Vec<Value>>, m: Arc<Value>, n: u32) -> impl IntoView {
    let dim = use_dim();
    let messages = get(&m, "messages");
    let tally = |p: &Value| {
        let toon = text(get(p, "ToonHandle")).unwrap_or("");
        (
            count(get(p, "taunts")),
            count(get(p, "dances")),
            count(get(p, "sprays")),
            count(get(p, "voiceLines")),
            pings(messages, toon),
        )
    };
    if !players.iter().any(|p| {
        let t = tally(p);
        t.0 + t.1 + t.2 + t.3 + t.4 > 0
    }) {
        return None;
    }
    let rows = players.iter().map(|p| {
        let (taunts, dances, sprays, voice, pings) = tally(p);
        let team = if is_num(get(p, "team"), 1.0) { 1 } else { 0 };
        let hero = text(get(p, "hero")).unwrap_or("").to_string();
        let hero_lbl = hero.clone();
        view! {
            <tr>
                <td><span class="ds-who" style="min-width: 0"><Portrait hero=hero size=24 tone=tone_of(team) /><span>{move || dim.with(|d| d.label(&hero_lbl))}</span></span></td>
                <td class="ds-num">{taunts}</td><td class="ds-num">{dances}</td><td class="ds-num">{sprays}</td>
                <td class="ds-num">{voice}</td><td class="ds-num">{pings}</td>
            </tr>
        }
    }).collect_view();
    Some(view! {
        <section class="ds-sec" id="sec-bm">
            <SecHead num=n title="Taunts & pings" />
            <div class="ds-panel flush scroll">
                <table class="ds-table">
                    <thead><tr><th>"Player"</th><th>"Taunts"</th><th>"Dances"</th><th>"Sprays"</th><th>"Voice"</th><th>"Pings"</th></tr></thead>
                    <tbody>{rows}</tbody>
                </table>
            </div>
        </section>
    })
}

#[component]
fn LevelAdvantage(svg: storm_web_core::matchdetail::LevelAdvSvg) -> impl IntoView {
    let (w, h, mid) = (svg.w, svg.h, svg.mid);
    view! {
        <svg class="ds-lvl" viewBox=format!("0 0 {w} {h}") preserveAspectRatio="none" role="img" aria-label="Level advantage over time">
            <defs>
                <clipPath id="lvl-up"><rect x="0" y="0" width=w height=mid></rect></clipPath>
                <clipPath id="lvl-dn"><rect x="0" y=mid width=w height=mid></rect></clipPath>
            </defs>
            <line x1="0" x2=w y1=mid y2=mid class="axis"></line>
            {svg.ticks.iter().map(|x| view! { <line x1=*x x2=*x y1=h - 6.0 y2=h class="axis"></line> }).collect_view()}
            <path d=format!("{} Z", svg.d) class="up" clip-path="url(#lvl-up)"></path>
            <path d=format!("{} Z", svg.d) class="dn" clip-path="url(#lvl-dn)"></path>
            <path d=svg.d.clone() class="line"></path>
            {svg.marks.iter().map(|(x, mk)| view! { <line x1=*x x2=*x y1="4" y2=h - 4.0 class="mark"><title>{mk.label.clone()}</title></line> }).collect_view()}
            {svg.rects.iter().map(|(x, rw, title)| view! { <rect x=*x width=*rw y="0" height=h fill="transparent"><title>{title.clone()}</title></rect> }).collect_view()}
        </svg>
        <div class="ds-lvl-legend">
            <span>"0:00"</span>
            {svg.marks.iter().map(|(_, mk)| view! { <span><b>"┆"</b>{format!(" {} · {}", mk.label, fmt_dur(Some(mk.t)))}</span> }).collect_view()}
            <span>{fmt_dur(Some(svg.length))}</span>
        </div>
    }
}

/// What the page reads of the match, computed once.
struct Ctx {
    m: Value,
    by_toon: Value,
    players: Vec<Value>,
    id: i64,
    me_toon: Option<String>,
    my_team: Option<i64>,
}

impl Ctx {
    /// `side`: US / THEM from the operator's point of view, BLUE / RED without an operator, a dash when unknown.
    fn side(&self, t: &Value) -> String {
        match t.as_f64() {
            Some(t) if t >= 0.0 => match self.my_team {
                None => (if t == 0.0 { "BLUE" } else { "RED" }).into(),
                Some(mt) => (if t == mt as f64 { "US" } else { "THEM" }).into(),
            },
            _ => "—".into(),
        }
    }
    fn team_label(&self, t: i64) -> &'static str {
        match self.my_team {
            None => {
                if t == 0 {
                    "Blue team"
                } else {
                    "Red team"
                }
            }
            Some(mt) => {
                if t == mt {
                    "Your team"
                } else {
                    "Enemy team"
                }
            }
        }
    }
    /// Operator's team first, else blue first.
    fn order(&self) -> [usize; 2] {
        match self.my_team {
            None => [0, 1],
            Some(1) => [1, 0],
            _ => [0, 1],
        }
    }
}

/// `localStorage` key of the card's "Show player names" toggle (off by default).
const CARD_NAMES_KEY: &str = "matchCard.showNames";

/// "Save as image" (shareable PNG card, `crate::card`) and its "Show player names" toggle. Heroes and portraits
/// come from the reference-aware reads of the page (match detail, `Dim`, reference revision).
#[component]
fn SaveCard(ctx: Arc<Ctx>) -> impl IntoView {
    let names = RwSignal::new(net::storage_get(CARD_NAMES_KEY).as_deref() == Some("1"));
    let privacy_revision = RwSignal::new(0u64);
    let busy = RwSignal::new(false);
    let msg = RwSignal::new(None::<(String, bool)>);
    let dim = use_dim();
    let revision = crate::reference::use_reference().revision;
    let toggle = move |_| {
        let on = !names.get_untracked();
        if !on {
            privacy_revision.update(|r| *r = r.wrapping_add(1));
        }
        names.set(on);
        net::storage_set(CARD_NAMES_KEY, if on { "1" } else { "0" });
    };
    let save = move |_| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        msg.set(None);
        let ctx = ctx.clone();
        let show_names = names.get_untracked();
        let started_at = privacy_revision.get_untracked();
        let rev = revision.get_untracked();
        let heroes = dim.with_untracked(|d| {
            ctx.players
                .iter()
                .filter_map(|p| text(get(p, "hero")).filter(|h| !h.is_empty()))
                .map(|h| {
                    let icon = d.icon(h).map(|p| portrait_src(p, rev.as_deref()));
                    (h.to_string(), (icon, d.ring(Some(h)).to_string()))
                })
                .collect()
        });
        leptos::task::spawn_local(async move {
            let insights =
                net::get_json::<MatchInsights>(&format!("/api/matches/{}/insights", ctx.id))
                    .await
                    .ok();
            let detail = serde_json::json!({"id": ctx.id, "match": ctx.m, "players": ctx.by_toon});
            let card = build_card(&CardInput {
                detail: &detail,
                insights: insights.as_ref(),
                me_toon: ctx.me_toon.as_deref(),
                show_names,
                local_day: text(get(&ctx.m, "date")).and_then(crate::card::local_day),
            });
            let art = crate::card::Art {
                minimap: minimap_image(&card.map),
                heroes,
            };
            let png = crate::card::render_png(&card, &art).await;
            // Recheck after the final await, before a download can expose the captured names.
            // Switching them back on does not authorize the old export again.
            let Some(current) = privacy_revision.try_get_untracked() else {
                return;
            };
            let status = if show_names && current != started_at {
                (
                    "Download canceled because player names were turned off.".into(),
                    false,
                )
            } else {
                match png.and_then(|blob| crate::clip::download_blob(&blob, &card.file_name)) {
                    Ok(()) => (format!("Download started: {}", card.file_name), false),
                    Err(e) => (format!("Could not save the image ({e})"), true),
                }
            };
            msg.set(Some(status));
            busy.set(false);
        });
    };
    view! {
        <button type="button" class=move || pill(names.get()) role="switch" aria-checked=move || names.get().to_string()
            title="Show in-game player names on the image (never the #tag)" on:click=toggle>"Show player names"</button>
        <button type="button" class="ds-pill" disabled=move || busy.get() on:click=save
            title=move || if busy.get() { "Rendering the image…" } else { "Save a PNG summary of this match (1200 × 675)" }>
            {move || busy.get().then(|| view! { <crate::loading::ActivityText label=storm_web_core::i18n::t("loading.png") /> })}
            {move || (!busy.get()).then_some("Save as image")}
        </button>
        {move || msg.get().map(|(t, bad)| view! { <span class="muted" style=if bad { "color: var(--loss-soft); font-size: 11px; align-self: center" } else { "font-size: 11px; align-self: center" }>{t}</span> })}
    }
}

fn side_cls(t: &Value) -> &'static str {
    match t.as_f64() {
        Some(t) if t >= 0.0 => {
            if t == 0.0 {
                "ds-us"
            } else {
                "ds-them"
            }
        }
        _ => "",
    }
}

#[component]
pub fn MatchDetail() -> impl IntoView {
    let params = use_params_map();
    let adv = RwSignal::new(false);
    let search = use_location().search;
    let replay = RwSignal::new(replay_moment(&search.get_untracked()).is_some());
    let clock = crate::replay::ReplayClock {
        position: RwSignal::new(0.0),
        seek: RwSignal::new(replay_moment(&search.get_untracked())),
    };
    Effect::new(move |_| {
        params.track();
        let moment = replay_moment(&search.get());
        clock.position.set(0.0);
        clock.seek.set(moment);
        replay.set(moment.is_some());
    });
    let operator = use_operator();
    let toons = use_owner_toons();
    let talents = use_talents();
    let attrs =
        fetch_reference::<HashMap<String, String>>(|| "/api/dim/hero-attributes".to_string());
    let data = fetch_reference::<Value>(move || {
        format!(
            "/api/matches/{}",
            uri_component(&params.read().get("id").unwrap_or_default())
        )
    });
    move || {
        match data.get() {
        None => view! { <div class="ds-page"><LoadingBlock label=storm_web_core::i18n::t("loading.match") shape=Shape::Replay /></div> }.into_any(),
        Some(Ok(d)) if d.is_object() => {
            let names: Vec<String> = operator.get().iter().map(|n| n.to_lowercase()).collect();
            let players: Vec<Value> = get(&d, "players").as_object().map(|o| o.values().cloned().collect()).unwrap_or_default();
            let handles = toons.get();
            let me = players.iter().find(|p| text(get(p, "ToonHandle")).is_some_and(|t| handles.iter().any(|known| known == t)))
                .or_else(|| players.iter().find(|p| names.contains(&text(get(p, "name")).unwrap_or("").to_lowercase())));
            let ctx = Arc::new(Ctx {
                m: get(&d, "match").clone(),
                by_toon: get(&d, "players").clone(),
                id: num(get(&d, "id")) as i64,
                me_toon: me.and_then(|p| text(get(p, "ToonHandle"))).map(str::to_string),
                my_team: me.and_then(|p| get(p, "team").as_f64()).map(|t| t as i64),
                players,
            });
            header_and_tabs(ctx, adv, replay, clock, talents, attrs).into_any()
        }
        Some(_) => view! {
            <div class="ds-page"><div class="ds-empty" style="margin-top: 24px">"Match not found. "<Link to=super::matches::archive_return_path()>{storm_web_core::i18n::t("archive.return")}</Link></div></div>
        }.into_any(),
    }
    }
}

fn header_and_tabs(
    ctx: Arc<Ctx>,
    adv: RwSignal<bool>,
    replay: RwSignal<bool>,
    clock: crate::replay::ReplayClock,
    talents: RwSignal<HashMap<String, DimTalent>>,
    attrs: LocalResource<Result<HashMap<String, String>, String>>,
) -> impl IntoView {
    let map_labels = use_maps();
    let m = &ctx.m;
    let winner = get(m, "winner");
    let won = ctx.my_team.is_some_and(|t| is_num(winner, t as f64));
    let order = ctx.order();
    let lvl = |t: usize| -> f64 {
        get(get(m, "levelTimes"), &t.to_string())
            .as_object()
            .map(|o| {
                o.keys()
                    .filter_map(|k| k.parse::<f64>().ok())
                    .fold(0.0, f64::max)
            })
            .unwrap_or(0.0)
    };
    let tk = |t: usize| num(get(m, &format!("team{t}Takedowns")));
    let map = text(get(m, "map")).unwrap_or("").to_string();
    let header_style = if has_map_art(&map) {
        map_art(&map)
    } else {
        String::new()
    };
    let verdict = match ctx.my_team {
        Some(_) => view! { <span class=format!("ds-verdict {}", if won { "w" } else { "l" })>{if won { "VICTORY" } else { "DEFEAT" }}</span> }.into_any(),
        None => view! { <span class="ds-verdict n">{if is_num(winner, 0.0) { "BLUE" } else { "RED" }}" TEAM WINS"</span> }.into_any(),
    };
    let (first_obj, first_fort, first_keep) = (
        get(m, "firstObjective"),
        get(m, "firstFort"),
        get(m, "firstKeep"),
    );
    let cls = |t: usize| side_cls(&Value::from(t as f64));
    let version = get(get(m, "version"), "m_build");
    let build = if version.is_null() {
        String::new()
    } else {
        version.to_string()
    };
    let raw_href = format!("/api/matches/{}/raw?stream=tracker", ctx.id);
    let tab_ctx = ctx.clone();
    let card_ctx = ctx.clone();
    // A moment of the game the page asks the viewer to show. Set by a chat message's clock, which
    // also brings the Replay 2D tab forward.
    let goto = Callback::new(move |at: f64| {
        clock.seek.set(Some(at));
        replay.set(true);
    });
    view! {
        <div class="ds-page">
            <header class="ds-mhead" style=header_style>
                <div class="ds-kicker"><ModeTag mode=get(m, "mode").as_i64() />" "{net::fmt_time(text(get(m, "date")))}" · "{fmt_dur(Some(num(get(m, "length"))))}" · build "{build}</div>
                <h1 class="ds-title" style="cursor: default">{move || map_labels.with(|ml| ml.label(&map))}</h1>
                {verdict}
                <div class="ds-score">
                    <div><span class="ds-label">"Takedowns"</span><strong class=cls(order[0])>{tk(order[0])}</strong><span>"–"</span><strong class=cls(order[1])>{tk(order[1])}</strong></div>
                    <div><span class="ds-label">"Team level"</span><strong class=cls(order[0])>{lvl(order[0])}</strong><span>"–"</span><strong class=cls(order[1])>{lvl(order[1])}</strong></div>
                    <div><span class="ds-label">"First objective"</span><strong class=side_cls(first_obj)>{ctx.side(first_obj)}</strong></div>
                    <div><span class="ds-label">"First fort"</span><strong class=side_cls(first_fort)>{ctx.side(first_fort)}</strong></div>
                    {first_keep.as_f64().is_some_and(|k| k >= 0.0).then(|| view! { <div><span class="ds-label">"First keep"</span><strong class=side_cls(first_keep)>{ctx.side(first_keep)}</strong></div> })}
                    <div><span class="ds-label">"Chat"</span><strong>{chat_count(get(m, "messages"))}</strong></div>
                </div>
            </header>

            <div class="ds-tabs">
                <Link to=super::matches::archive_return_path() class="ds-pill">
                    {storm_web_core::i18n::t("archive.return")}
                </Link>
                <button type="button" class=move || pill(!replay.get()) on:click=move |_| replay.set(false)>"Score"</button>
                <button type="button" class=move || pill(replay.get()) on:click=move |_| replay.set(true)>"Replay 2D"</button>
                <SaveCard ctx=card_ctx />
                <a class="ds-pill" href=raw_href target="_blank" rel="noreferrer">"raw dump ›"</a>
            </div>

            {move || if replay.get() {
                view! { <div style="margin-top: 16px"><crate::replay::Replay2D id=ctx.id.to_string() clock=clock /></div> }.into_any()
            } else {
                score_tab(tab_ctx.clone(), adv, talents, attrs, goto).into_any()
            }}
        </div>
    }
}

/// Score tab. Sections are numbered in order like React: a section that renders nothing still takes its number.
fn score_tab(
    ctx: Arc<Ctx>,
    adv: RwSignal<bool>,
    talents: RwSignal<HashMap<String, DimTalent>>,
    attrs: LocalResource<Result<HashMap<String, String>, String>>,
    on_seek: Callback<f64>,
) -> impl IntoView {
    let dim = use_dim();
    let map_labels = use_maps();
    let m = &ctx.m;
    let order = ctx.order();
    let winner = get(m, "winner");
    let bans = get(m, "bans");
    let picks_v = get(m, "picks");
    let length = num(get(m, "length"));
    let players = Arc::new(ctx.players.clone());
    // One filter shared by the chat section and the scoreboard badges, so pressing a badge opens
    // the feed on that player instead of leaving the operator to find them in the list.
    let chat_filter = RwSignal::new(ChatFilter::default());
    let chat_counts = Arc::new(chat_counts_by_toon(get(m, "messages")));
    let pick_chat = Callback::new(move |toon: String| {
        chat_filter.update(|f| {
            *f = ChatFilter {
                players: vec![toon],
                pings: f.pings,
                announces: f.announces,
                ..Default::default()
            }
        });
        scroll_to(CHAT_ANCHOR);
    });
    let refs: Vec<&Value> = ctx.players.iter().collect();
    let maxes = col_maxes(&refs);
    let fort = {
        let mut forts: Vec<&Value> = get(m, "structures")
            .as_object()
            .map(|o| {
                o.values()
                    .filter(|s| some(get(s, "destroyed")) && text(get(s, "name")) == Some("Fort"))
                    .collect()
            })
            .unwrap_or_default();
        forts.sort_by(|a, b| num(get(a, "destroyed")).total_cmp(&num(get(b, "destroyed"))));
        forts.first().copied()
    };
    let marks: Vec<Mark> = fort
        .map(|f| {
            let owner = if is_num(get(f, "team"), 0.0) {
                1.0
            } else {
                0.0
            };
            vec![Mark {
                t: num(get(f, "destroyed")),
                label: format!(
                    "first fort · {} {}",
                    ctx.side(&Value::from(owner)).to_lowercase(),
                    if ctx.my_team.is_none() {
                        "team takes it"
                    } else {
                        "take it"
                    }
                ),
            }]
        })
        .unwrap_or_default();
    let has_draft = truthy(picks_v) || count(idx(bans, 0)) > 0 || count(idx(bans, 1)) > 0;
    let mut sec = 0u32;
    let mut next = || {
        sec += 1;
        sec
    };

    let draft_n = has_draft.then(&mut next);
    let draft = draft_n.map(|n| {
        let first_pick = get(m, "firstPickWin");
        let sub = format!("bans struck through · picks in team order{}", if some(first_pick) { format!(" · first pick {}", if first_pick.as_bool().unwrap_or(false) { "won" } else { "lost" }) } else { String::new() });
        let sides = order.iter().map(|&t| {
            let ps: Vec<String> = arr(idx(picks_v, t)).iter().filter_map(|x| text(x).map(str::to_string)).collect();
            let in_team: Vec<&Value> = ctx.players.iter().filter(|p| is_num(get(p, "team"), t as f64)).collect();
            let picks: Vec<String> = if ps.is_empty() { in_team.iter().map(|p| text(get(p, "hero")).unwrap_or("").to_string()).collect() } else { ps };
            let team_bans = arr(idx(bans, t)).to_vec();
            let ban_view = (!team_bans.is_empty()).then(|| view! {
                <div class="ds-dbans">
                    {team_bans.into_iter().map(|b| {
                        let phase = ban_phase(&b);
                        move || {
                            let a = attrs.get().and_then(Result::ok).unwrap_or_default();
                            match ban_hero(&b, &a) {
                                Some(h) => view! { <span class="ds-dban"><Portrait hero=h size=40 tone=Tone::Ban /><em>{phase}</em></span> }.into_any(),
                                None => view! { <span class="ds-dban"><span class="ds-tag award" style="margin-top: 12px">"no ban"</span></span> }.into_any(),
                            }
                        }
                    }).collect_view()}
                </div>
            });
            let first = is_num(get(picks_v, "first"), t as f64);
            let pick_views = picks.iter().map(|h| {
                let p = in_team.iter().find(|x| text(get(x, "hero")) == Some(h.as_str())).copied();
                let toon = p.and_then(|p| text(get(p, "ToonHandle"))).map(str::to_string);
                let you = toon.is_some() && toon == ctx.me_toon;
                let h_lbl = h.clone();
                let inner = view! {
                    <Portrait hero=h.clone() size=52 tone=tone_of(t as i64) />
                    <div><strong>{move || dim.with(|d| d.label(&h_lbl))}</strong><em>{p.and_then(|p| text(get(p, "name"))).unwrap_or("").to_string()}</em></div>
                    {you.then(|| view! { <span class="ds-tag you">"YOU"</span> })}
                };
                match toon {
                    Some(tn) => view! { <Link to=format!("/player/{}", uri_component(&tn)) class="ds-dpick">{inner}</Link> }.into_any(),
                    None => view! { <a href="#" class="ds-dpick">{inner}</a> }.into_any(),
                }
            }).collect_view();
            view! {
                <div class=format!("ds-dside {}", if t == 0 { "blue" } else { "red" })>
                    <div class="ds-dside-hd">
                        <span class=format!("ds-label {}", if t == 0 { "ds-us" } else { "ds-them" }) style="margin: 0">{format!("{} · {}", ctx.team_label(t as i64), if t == 0 { "blue" } else { "red" })}</span>
                        {first.then(|| view! { <span class="ds-tag fp">"FIRST PICK"</span> })}
                    </div>
                    {ban_view}
                    <div class="ds-dpicks">{pick_views}</div>
                </div>
            }
        }).collect_view();
        view! {
            <section class="ds-sec" id="sec-draft">
                <SecHead num=n title="Draft" sub=sub />
                <div class="ds-draft">{sides}</div>
            </section>
        }
    });
    let board_n = next();
    let tables = order.iter().map(|&t| view! {
        <ScoreTable players=players.clone() team=t as i64 label=ctx.team_label(t as i64) adv=adv me_toon=ctx.me_toon.clone() maxes=maxes.clone() talents=talents chat=chat_counts.clone() pick=pick_chat />
    }).collect_view();
    let level_n = (arr(get(m, "levelAdvTimeline")).len() > 1).then(&mut next);
    let level = {
        let tl = arr(get(m, "levelAdvTimeline"));
        level_n.map(|n| {
            let side_team = if ctx.my_team == Some(1) { 1 } else { 0 };
            let sub = if ctx.my_team.is_none() { "above the line = blue team ahead" } else { "above the line = you are ahead" };
            let svg = level_adv(tl, length, side_team, &marks);
            view! {
                <section class="ds-sec" id="sec-level">
                    <SecHead num=n title="Level advantage" sub=sub />
                    <div class="ds-panel">{svg.map(|svg| view! { <LevelAdvantage svg=svg /> })}</div>
                </section>
            }
        })
    };
    let xp_n = (arr(get(m, "XPBreakdown")).len() > 1).then(&mut next);
    let xp = {
        let data = arr(get(m, "XPBreakdown"));
        xp_n.map(|n| {
            let (blue, red) = xp_lines(data).unwrap_or_default();
            view! {
                <section class="ds-sec" id="sec-xp">
                    <SecHead num=n title="Team XP">
                        <span class="ds-us">"blue"</span>" / "<span class="ds-them">"red"</span>
                    </SecHead>
                    <div class="ds-panel">
                        <svg width="100%" height="130" viewBox="0 0 100 100" preserveAspectRatio="none" role="img" aria-label="Team XP over time">
                            <polyline points=blue fill="none" stroke="var(--tm-blue)" stroke-width="2" vector-effect="non-scaling-stroke"></polyline>
                            <polyline points=red fill="none" stroke="var(--tm-red)" stroke-width="2" vector-effect="non-scaling-stroke"></polyline>
                        </svg>
                    </div>
                </section>
            }
        })
    };
    let insights_n = next();
    next();
    next();
    let who: HashMap<String, Who> = ctx
        .players
        .iter()
        .filter_map(|p| {
            Some((
                text(get(p, "ToonHandle"))?.to_string(),
                Who {
                    name: text(get(p, "name")).unwrap_or("").to_string(),
                    hero: text(get(p, "hero")).unwrap_or("").to_string(),
                    team: if is_num(get(p, "team"), 1.0) { 1 } else { 0 },
                },
            ))
        })
        .collect();
    let timeline_n = next();
    let chat_n = next();
    let bm_n = next();
    let full_n = next();
    let kills_total = count(get(m, "takedowns"));
    let blue_wins = is_num(winner, 0.0);
    let raw_href = format!("/api/matches/{}/raw?stream=tracker", ctx.id);
    let chat_total = chat_count(get(m, "messages"));
    // Context line of the chat exports: the transcript lines carry a clock, not a game.
    let chat_header = format!(
        "{} \u{2014} {} \u{2014} {}",
        text(get(m, "map"))
            .map(|k| map_labels.with_untracked(|ml| ml.label(k)))
            .unwrap_or_else(|| "Unknown map".to_string()),
        net::fmt_time(text(get(m, "date"))),
        fmt_dur(Some(length))
    );
    // One chip per section of the tab, in the same order and with the same numbers: an 11-section
    // dossier is otherwise navigable only by scrolling, which is what hid the chat.
    let chips: Vec<(String, &'static str)> = [
        draft_n.map(|n| (format!("{n:02} Draft"), "sec-draft")),
        Some((format!("{board_n:02} Scoreboard"), "sec-board")),
        level_n.map(|n| (format!("{n:02} Level advantage"), "sec-level")),
        xp_n.map(|n| (format!("{n:02} Team XP"), "sec-xp")),
        Some((format!("{insights_n:02} Team fights"), "sec-fights")),
        Some((format!("{:02} Time window", insights_n + 1), "sec-window")),
        Some((format!("{:02} Camps", insights_n + 2), "sec-camps")),
        Some((format!("{timeline_n:02} Timeline"), "sec-timeline")),
        Some((format!("{chat_n:02} Chat ({chat_total})"), CHAT_ANCHOR)),
        Some((format!("{bm_n:02} Taunts & pings"), "sec-bm")),
        Some((format!("{full_n:02} Full data"), "sec-full")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let (mm, by_toon) = (Arc::new(ctx.m.clone()), Arc::new(ctx.by_toon.clone()));
    view! {
        <nav class="ds-nav" aria-label="Match sections">
            {chips.into_iter().map(|(label, anchor)| view! {
                <button type="button" on:click=move |_| scroll_to(anchor)>{label}</button>
            }).collect_view()}
        </nav>
        {draft}
        <section class="ds-sec" id="sec-board">
            <SecHead num=board_n title="Scoreboard">
                <button type="button" class=move || pill(adv.get()) on:click=move |_| adv.update(|a| *a = !*a)>{move || if adv.get() { "− basic stats" } else { "+ advanced stats" }}</button>
            </SecHead>
            {tables}
        </section>
        {level}
        {xp}
        <MatchInsightsSections id=ctx.id my_team=ctx.my_team who=who first=insights_n />
        <MatchTimeline m=mm.clone() players=by_toon.clone() n=timeline_n />
        <ChatLog m=mm.clone() players=by_toon n=chat_n filter=chat_filter header=chat_header on_seek=on_seek />
        <BmTable players=players m=mm n=bm_n />
        <section class="ds-sec" id="sec-full">
            <SecHead num=full_n title="Full data" />
            <div class="ds-panel flush">
                <div class="ds-kv"><span>"Winner"</span><span class=if blue_wins { "ds-us" } else { "ds-them" }>{if blue_wins { "Blue team" } else { "Red team" }}</span></div>
                <div class="ds-kv"><span>"Takedowns"</span><span class="ds-num">{kills_total}</span></div>
                <div class="ds-kv"><span>"Raw decoded dump"</span><a style="color: var(--accent-2)" href=raw_href target="_blank" rel="noreferrer">"tracker events ›"</a></div>
            </div>
        </section>
    }
}
