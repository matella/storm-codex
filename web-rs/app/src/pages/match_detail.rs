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
    herodetail::{DimTalent, TALENT_TIER_LEVELS},
    i18n,
    insights::MatchInsights,
    matchdetail::{
        announce_label, arr, assists, ban_hero, ban_phase, bar_width, chat_count,
        chat_counts_by_toon, chat_shown, chat_transcript, col_maxes, count, fmt_clock, fmt_k,
        format_match_summary, get, idx, is_num, level_adv, match_deaths, num, num_eq, party_size,
        performance_score, pings, player_vitals, project_death_point, score_rows, some, target,
        text, timeline_events, timeline_max, truthy, xp_lines, ChatFilter, EvKind, Mark,
        MatchSummaryText, PlayerVitals, XpBreakdown, COLS, MSG_ANNOUNCE, MSG_CHAT, MSG_PING,
    },
    net,
    route::{replay_moment, uri_component},
    session::fmt_dur,
};

use crate::{
    matchui::{AwardTag, ModeTag},
    pages::match_insights::{MatchInsightsSections, Who},
    talents_ui::{attr, el, el_attr, kid, svg_el, txt},
    ui::{
        fetch_opt_reference_json, fetch_reference, fetch_reference_json, map_art,
        pill_class as pill, portrait_src, use_dim, use_maps, use_operator, use_owner_toons,
        use_talents, JsonResource, Link, Portrait, SecHead, Tone,
    },
};

/// `id` of the chat section: the section chip, the header count and the scoreboard badges all
/// scroll to it, so the anchor is named once.
// i18n-ignore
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

fn tone_of(team: i64) -> Tone {
    if team == 1 {
        Tone::Red
    } else {
        Tone::Blue
    }
}

/// Talent build of a player as a left-to-right icon + `#num` strip with inline `[T...]` Copy.
#[component]
fn TalentStrip(
    hero: String,
    picks: Vec<String>,
    talents: RwSignal<HashMap<String, DimTalent>>,
) -> impl IntoView {
    let dim = use_dim();
    let rev_sig = crate::reference::use_reference().revision;
    (!picks.is_empty()).then_some(move || {
        let rev = rev_sig.get();
        talents.with(|td| {
            let items: Vec<(i64, String)> = picks
                .iter()
                .enumerate()
                .filter(|(_, tid)| !tid.is_empty())
                .map(|(i, tid)| {
                    let tier = td
                        .get(tid)
                        .map(|d| d.tier)
                        .filter(|t| TALENT_TIER_LEVELS.contains(t))
                        .unwrap_or_else(|| {
                            TALENT_TIER_LEVELS.get(i).copied().unwrap_or(i as i64 + 1)
                        });
                    (tier, tid.clone())
                })
                .collect();
            dim.with(|d| {
                crate::talents_ui::render_build_row(items, &hero, td, d, rev.as_deref(), true, true)
            })
        })
    })
}

fn score_tag_class(score: u8) -> &'static str {
    if score >= 70 {
        // i18n-ignore
        "ds-tag win ds-score-badge"
    } else if score < 45 {
        // i18n-ignore
        "ds-tag loss ds-score-badge"
    } else {
        // i18n-ignore
        "ds-tag award ds-score-badge"
    }
}

fn xp_source_label(src: &str) -> String {
    match src {
        // i18n-ignore
        "minion" => i18n::t("match.xp_minion"),
        // i18n-ignore
        "creep" => i18n::t("match.xp_creep"),
        // i18n-ignore
        "structure" => i18n::t("match.xp_structure"),
        // i18n-ignore
        "hero" => i18n::t("match.xp_hero"),
        _ => i18n::t("match.xp_trickle"),
    }
}

fn xp_source_color(src: &str) -> &'static str {
    match src {
        // i18n-ignore
        "minion" => "#5b9bd5",
        // i18n-ignore
        "creep" => "#6bbf8e",
        // i18n-ignore
        "structure" => "#e0a458",
        // i18n-ignore
        "hero" => "#c96dd8",
        // i18n-ignore
        _ => "#7e879c",
    }
}

#[component]
fn XpSourcesPanel(xp: XpBreakdown) -> impl IntoView {
    let max_total = xp.max_total();
    let title = i18n::t("match.xp_sources_title");
    let blue_lbl = i18n::t("match.side_blue_upper");
    let red_lbl = i18n::t("match.side_red_upper");
    let host_ref = NodeRef::<leptos::html::Div>::new();
    Effect::new(move |_| {
        let Some(host) = host_ref.get() else {
            return;
        };
        host.set_text_content(None);
        // i18n-ignore
        let stack = el("div", "ds-xp-stack");
        // i18n-ignore
        let lbl = txt("div", "ds-label", &title);
        // i18n-ignore
        attr(&lbl, "style", "margin-bottom:8px");
        kid(&stack, &lbl);
        for (side_lbl, side_cls, totals) in [
            // i18n-ignore
            (&blue_lbl, "ds-xp-side ds-us", &xp.team0),
            // i18n-ignore
            (&red_lbl, "ds-xp-side ds-them", &xp.team1),
        ] {
            let bar_pct = (totals.total / max_total * 100.0).clamp(0.0, 100.0);
            let denom = totals.total.max(1.0);
            // i18n-ignore
            let row = el("div", "ds-xp-row");
            // i18n-ignore
            kid(&row, &txt("span", side_cls, side_lbl));
            // i18n-ignore
            let track = el("div", "ds-xp-bar-track");
            // i18n-ignore
            let bar = el_attr("div", "ds-xp-bar", "style", &format!("width:{bar_pct:.1}%"));
            for (k, v) in totals.segments().into_iter().filter(|(_, v)| *v > 0.0) {
                let seg_p = v / denom * 100.0;
                let seg = el_attr(
                    "span", // i18n-ignore
                    // i18n-ignore
                    &format!("ds-xp-seg {k}"),
                    // i18n-ignore
                    "title",
                    &format!("{}: {}", xp_source_label(k), fmt_k(v)),
                );
                attr(
                    &seg,
                    // i18n-ignore
                    "style",
                    // i18n-ignore
                    &format!("width:{seg_p:.2}%;background:{}", xp_source_color(k)),
                );
                kid(&bar, &seg);
            }
            kid(&track, &bar);
            kid(&row, &track);
            // i18n-ignore
            kid(&row, &txt("strong", "ds-num", &fmt_k(totals.total)));
            kid(&stack, &row);
        }
        // i18n-ignore
        let leg = el("div", "ds-xp-legend");
        for ((k, v0), (_, v1)) in xp.team0.segments().into_iter().zip(xp.team1.segments()) {
            // i18n-ignore
            let item = el("span", "ds-xp-leg-item");
            kid(
                &item,
                &el_attr(
                    "i", // i18n-ignore
                    "",
                    "style",                                       // i18n-ignore
                    &format!("background:{}", xp_source_color(k)), // i18n-ignore
                ),
            );
            // i18n-ignore
            kid(&item, &txt("span", "", &xp_source_label(k)));
            kid(
                &item,
                &txt("em", "ds-num", &format!("{} / {}", fmt_k(v0), fmt_k(v1))), // i18n-ignore
            );
            kid(&leg, &item);
        }
        kid(&stack, &leg);
        kid(&host, &stack);
    });
    view! { <div node_ref=host_ref></div> }
}

#[component]
fn MatchDeathHeatmap(
    map: String,
    dots: Arc<Vec<storm_web_core::matchdetail::DeathDot>>,
    bounds: storm_web_core::matchdetail::DeathBounds,
    cores: Option<[(f64, f64); 2]>,
    n: u32,
) -> impl IntoView {
    let dim = use_dim();
    let open = RwSignal::new(true);
    let side_filter = RwSignal::new(None::<i64>);
    let total = dots.len();
    let blue_n = dots.iter().filter(|d| d.team == 0).count();
    let red_n = dots.iter().filter(|d| d.team == 1).count();
    let total_s = total.to_string();
    let blue_s = blue_n.to_string();
    let red_s = red_n.to_string();
    let art = has_map_art(&map);
    let bg_href = minimap_image(&map);
    let map_for_proj = map.clone();
    let projected: Arc<Vec<storm_web_core::matchdetail::DeathDot>> = Arc::new(
        dots.iter()
            .map(|d| {
                let (px, py) = project_death_point(d.x, d.y, &bounds, &map_for_proj, cores);
                storm_web_core::matchdetail::DeathDot {
                    x: px * 100.0,
                    y: py * 100.0,
                    team: d.team,
                    hero: d.hero.clone(),
                    time_s: d.time_s,
                }
            })
            .collect(),
    );
    view! {
        <section class="ds-sec" id="sec-deaths">
            <SecHead num=n title=i18n::t("match.deaths_title")
                sub=i18n::t_args("match.deaths_sub", &[("count", total_s.as_str())])>
                <button type="button" class=move || pill(open.get())
                    aria-pressed=move || open.get().to_string()
                    on:click=move |_| open.update(|v| *v = !*v)>
                    {move || if open.get() { i18n::t("match.deaths_hide") } else { i18n::t("match.deaths_show") }}
                </button>
            </SecHead>
            {move || open.get().then(|| {
                let pts = projected.clone();
                let bg = bg_href.clone();
                let svg_ref = NodeRef::<leptos::svg::Svg>::new();
                Effect::new(move |_| {
                    let Some(svg) = svg_ref.get() else {
                        return;
                    };
                    let sf = side_filter.get();
                    svg.set_text_content(None);
                    if art {
                        kid(
                            &svg,
                            // i18n-ignore
                            &svg_el("image", &[("href", &bg), ("x", "0"), ("y", "0"), ("width", "100"), ("height", "100"), ("preserveAspectRatio", "xMidYMid slice")]),
                        );
                        kid(
                            &svg,
                            // i18n-ignore
                            &svg_el("rect", &[("x", "0"), ("y", "0"), ("width", "100"), ("height", "100"), ("fill", "rgba(10,12,20,0.38)")]),
                        );
                    }
                    for d in pts.iter().filter(|d| sf.is_none_or(|t| t == d.team)) {
                        let h_lbl = dim.with(|dm| dm.label(&d.hero));
                        let tip = format!("{h_lbl} · {}", fmt_clock(d.time_s));
                        // i18n-ignore
                        let fill = if d.team == 0 { "var(--tm-blue)" } else { "var(--tm-red)" };
                        let cx = format!("{:.2}", d.x);
                        let cy = format!("{:.2}", d.y);
                        let c = svg_el(
                            // i18n-ignore
                            "circle",
                            &[
                                // i18n-ignore
                                ("cx", &cx),
                                // i18n-ignore
                                ("cy", &cy),
                                // i18n-ignore
                                ("r", "1.8"),
                                // i18n-ignore
                                ("fill", fill),
                                // i18n-ignore
                                ("fill-opacity", "0.88"),
                                // i18n-ignore
                                ("stroke", "#0b0d14"),
                                // i18n-ignore
                                ("stroke-width", "0.4"),
                            ],
                        );
                        // i18n-ignore
                        let t = svg_el("title", &[]);
                        t.set_text_content(Some(&tip));
                        kid(&c, &t);
                        kid(&svg, &c);
                    }
                });
                view! {
                    <div class="ds-panel">
                        <div class="ds-pills" style="margin-bottom: 10px">
                            <button type="button" class=move || pill(side_filter.get().is_none())
                                on:click=move |_| side_filter.set(None)>{i18n::t("match.deaths_filter_all")}</button>
                            <button type="button" class=move || pill(side_filter.get() == Some(0))
                                on:click=move |_| side_filter.set(Some(0))>
                                {i18n::t_args("match.deaths_team_count", &[("side", &i18n::t("match.chat_side_blue_lower")), ("count", blue_s.as_str())])}
                            </button>
                            <button type="button" class=move || pill(side_filter.get() == Some(1))
                                on:click=move |_| side_filter.set(Some(1))>
                                {i18n::t_args("match.deaths_team_count", &[("side", &i18n::t("match.chat_side_red_lower")), ("count", red_s.as_str())])}
                            </button>
                        </div>
                        <div class="ds-heatmap-wrap">
                            <svg node_ref=svg_ref class="ds-heatmap-svg" viewBox="0 0 100 100" role="img"
                                aria-label=i18n::t("match.deaths_aria")></svg>
                        </div>
                    </div>
                }
            })}
        </section>
    }
}

#[component]
fn ScoreTable(
    players: Arc<Vec<Value>>,
    team: i64,
    label: String,
    adv: RwSignal<bool>,
    me_toon: Option<String>,
    maxes: Vec<f64>,
    talents: RwSignal<HashMap<String, DimTalent>>,
    /// Chat messages per toon handle, for the badge that opens the feed on that player.
    chat: Arc<HashMap<String, usize>>,
    /// Called with a toon handle when its badge is pressed.
    pick: Callback<String>,
    party_sizes: Arc<HashMap<String, i64>>,
    performance_scores: Arc<HashMap<String, u8>>,
    vitals: Arc<HashMap<String, PlayerVitals>>,
) -> impl IntoView {
    let dim = use_dim();
    let refs: Vec<&Value> = players.iter().collect();
    let rows = score_rows(&refs, team);
    let red = team == 1;
    let has_scores = !performance_scores.is_empty();
    let has_vitals = !vitals.is_empty();
    let fixed_cols = 2 + usize::from(has_scores) + if has_vitals { 2 } else { 0 };
    let cols = move || {
        COLS.iter()
            .enumerate()
            .filter(|(_, c)| !c.adv || adv.get())
            .collect::<Vec<_>>()
    };
    let total_k: f64 = rows.iter().map(|r| r.kills).sum();
    let total_d: f64 = rows.iter().map(|r| r.deaths).sum();
    let total_globes: u64 = rows
        .iter()
        .map(|r| vitals.get(&r.toon).map_or(0, |v| v.regen_globes))
        .sum();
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
                        {has_scores.then(|| view! { <th>{i18n::t("match.col_score")}</th> })}
                        <th>{i18n::t("match.kda_short")}</th>
                        {move || cols().into_iter().map(|(_, c)| view! { <th>{i18n::tk(c.label)}</th> }).collect_view()}
                        {has_vitals.then(|| view! {
                            <th>{i18n::t("match.col_dead_pct")}</th>
                            <th>{i18n::t("match.col_globes")}</th>
                        })}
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
                        let hero_tal = r.hero.clone();
                        let tal = r.talents.clone().map(|picks| {
                            view! {
                                <tr class=if me { "me tal" } else { "tal" }>
                                    <td colspan=move || (cols().len() + fixed_cols).to_string()><TalentStrip hero=hero_tal.clone() picks=picks talents=talents /></td>
                                </tr>
                            }
                        });
                        // Only a player who spoke gets a badge: a `0` on eight rows would be noise.
                        let said = chat.get(&r.toon).copied().unwrap_or(0);
                        let (badge_toon, badge_name) = (r.toon.clone(), r.name.clone());
                        let said_s = said.to_string();
                        let badge = (said > 0).then(|| view! {
                            <button type="button" class="ds-pill ds-chatbadge"
                                title=i18n::t_plural("match.chat_badge_title", said as i64, &[("count", said_s.as_str()), ("name", badge_name.as_str())])
                                on:click=move |_| pick.run(badge_toon.clone())>{format!("\u{1f4ac} {}", said)}</button>
                        });
                        let stack_tag = party_sizes.get(&r.toon).copied().map(|sz| {
                            let sz_s = sz.to_string();
                            view! { <span class="ds-tag ds-stack">{i18n::t_args("match.stack_tag", &[("count", sz_s.as_str())])}</span> }
                        });
                        let score_cell = has_scores.then(|| {
                            match performance_scores.get(&r.toon).copied() {
                                Some(sc) => view! { <td><span class=score_tag_class(sc)>{sc}</span></td> }.into_any(),
                                None => view! { <td><span class="ds-num muted">"—"</span></td> }.into_any(),
                            }
                        });
                        let vitals_cells = has_vitals.then(|| {
                            match vitals.get(&r.toon).copied() {
                                Some(vt) => {
                                    let dur_s = fmt_dur(Some(vt.time_spent_dead));
                                    let tip = i18n::t_args("match.dead_time_title", &[("duration", dur_s.as_str())]);
                                    view! {
                                        <td><span class="ds-num" title=tip>{format!("{:.1}%", vt.dead_pct)}</span></td>
                                        <td><span class="ds-num">{vt.regen_globes}</span></td>
                                    }.into_any()
                                }
                                None => view! {
                                    <td><span class="ds-num muted">"—"</span></td>
                                    <td><span class="ds-num muted">"—"</span></td>
                                }.into_any(),
                            }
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
                                    {stack_tag}
                                    {badge}
                                </td>
                                {score_cell}
                                <td class="ds-kda">{r.kills}<i>"/"</i>{r.deaths}<i>"/"</i>{r.assists}</td>
                                {cells}
                                {vitals_cells}
                            </tr>
                            {tal}
                        }
                    }).collect_view()}
                    <tr class="total">
                        <td>{i18n::t("match.team_total")}</td>
                        {has_scores.then(|| view! { <td></td> })}
                        <td>{format!("{total_k}/{total_d}")}</td>
                        {move || cols().into_iter().map(|(i, c)| view! { <td>{if c.total { net::fmt_n(col_totals[i]) } else { String::new() }}</td> }.into_any()).collect_view()}
                        {has_vitals.then(|| view! {
                            <td></td>
                            <td class="ds-num">{total_globes}</td>
                        })}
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
    // i18n-ignore
    let max_t = timeline_max(num(get(&m, "length")), &evs);
    let col = |team: i64| {
        if team == 0 {
            // i18n-ignore
            "var(--tm-blue)"
        } else {
            // i18n-ignore
            "var(--tm-red)"
        }
    };
    let ev_count = evs.len().to_string();
    let sub = i18n::t_args("match.timeline_sub", &[("count", ev_count.as_str())]);
    let track_ref = NodeRef::<leptos::html::Div>::new();
    let marks_data: Vec<(String, String, EvKind, i64)> = evs
        .iter()
        .map(|e| {
            (
                format!("{}%", (e.t / max_t) * 100.0),
                format!("{} · {}", fmt_dur(Some(e.t)), e.label),
                e.kind,
                e.team,
            )
        })
        .collect();
    Effect::new(move |_| {
        let Some(host) = track_ref.get() else {
            return;
        };
        host.set_text_content(None);
        // i18n-ignore
        kid(&host, &el("div", "base"));
        for (left, title, kind, team) in &marks_data {
            let c = col(*team);
            match kind {
                EvKind::Kill => {
                    // i18n-ignore
                    let sp = el_attr("span", "k", "title", title);
                    // i18n-ignore
                    attr(&sp, "style", &format!("left:{left};background:{c}"));
                    kid(&host, &sp);
                }
                k => {
                    let top = if *k == EvKind::Obj { 0 } else { 12 };
                    let glyph = if *k == EvKind::Obj { "🎯" } else { "🏰" };
                    // i18n-ignore
                    let sp = txt("span", "pin", glyph);
                    // i18n-ignore
                    attr(&sp, "title", title);
                    attr(
                        &sp,
                        // i18n-ignore
                        "style",
                        // i18n-ignore
                        &format!("left:{left};top:{top}px;border-bottom:2px solid {c}"),
                    );
                    kid(&host, &sp);
                }
            }
        }
    });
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
                // i18n-ignore
                <span class=if e.team == 0 { "ds-us" } else { "ds-them" } style="margin-left: auto; font-size: 10px; font-family: var(--mono)">{if e.team == 0 { i18n::t("match.side_blue_upper") } else { i18n::t("match.side_red_upper") }}</span>
            </div>
        }
    }).collect_view();
    Some(view! {
        <section class="ds-sec" id="sec-timeline">
            <SecHead num=n title=i18n::t("match.timeline_title") sub=sub />
            <div class="ds-panel">
                <div class="ds-track" node_ref=track_ref></div>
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
    // i18n-ignore
    let msgs = Arc::new(get(&m, "messages").clone());
    let total = chat_count(&msgs);
    let kind_count = |t: i64| {
        arr(&msgs)
            .iter()
            // i18n-ignore
            .filter(|x| num_eq(get(x, "type"), t))
            .count()
    };
    let (ping, announce) = (kind_count(MSG_PING), kind_count(MSG_ANNOUNCE));
    // Speakers only — blue team first, then the loudest: a silent player gets no chip at all.
    let mut speakers: Vec<(String, String, i64, usize)> = chat_counts_by_toon(&msgs)
        .into_iter()
        .map(|(toon, said)| {
            let p = get(&players, &toon);
            // i18n-ignore
            let name = text(get(p, "name")).unwrap_or(&toon).to_string();
            // i18n-ignore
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
                // i18n-ignore
                .any(|x| num_eq(get(x, "type"), MSG_CHAT) && is_num(get(x, "recipient"), *r as f64))
        })
        .collect();
    let toast = RwSignal::new(None::<(String, bool)>);
    let toast_gen = RwSignal::new(0u32);
    let flash = Callback::new(move |t: String| {
        let bad = t.starts_with('\u{2717}');
        let Some(g) = toast_gen.try_update(|g| {
            *g = g.wrapping_add(1);
            *g
        }) else {
            return;
        };
        let _ = toast.try_set(Some((t, bad)));
        net::after_ms(6000, move || {
            if toast_gen.try_get_untracked() == Some(g) {
                let _ = toast.try_set(None);
            }
        });
    });
    let copy = {
        let (msgs, players, header) = (msgs.clone(), players.clone(), header);
        move |markdown: bool| {
            let out = chat_transcript(&msgs, &players, &filter.get_untracked(), &header, markdown);
            spawn_local(async move {
                if out.trim().is_empty() {
                    let _ = flash.try_run(i18n::t("match.copy_nothing"));
                    return;
                }
                let lines = out.lines().filter(|l| l.starts_with('[')).count();
                let lines_s = lines.to_string();
                let _ = flash.try_run(match net::copy_text(&out).await {
                    Ok(()) => i18n::t_plural(
                        "match.copy_lines",
                        lines as i64,
                        &[("count", lines_s.as_str())],
                    ),
                    Err(_) => i18n::t("match.copy_refused"),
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
        // i18n-ignore
        .filter(|id| id.starts_with("msg-"))
    {
        net::after_ms(60, move || scroll_to(&id));
    }
    let ping_s = ping.to_string();
    let announce_s = announce.to_string();
    view! {
        <section class="ds-sec" id=CHAT_ANCHOR>
            <SecHead num=n title=i18n::t("match.chat_title") sub=i18n::t("match.chat_sub") />
            <div class="ds-panel flush">
                <div class="ds-panel-hd ds-pills">
                    <span class="ds-pill on">{move || {
                        let f = filter.get();
                        let total_s = total.to_string();
                        if !f.narrows() {
                            return i18n::t_plural("chat.messages_count", total as i64, &[("count", total_s.as_str())]);
                        }
                        // Count messages against messages: pings and callouts are extra lines with
                        // their own pills, so letting them into the numerator could print `105 / 98`.
                        let shown = chat_shown(&counter_msgs, &f)
                            .into_iter()
                            // i18n-ignore
                            .filter(|x| num_eq(get(x, "type"), MSG_CHAT))
                            .count();
                        let shown_s = shown.to_string();
                        i18n::t_args("match.chat_shown_of", &[("shown", shown_s.as_str()), ("total", total_s.as_str())])
                    }}</span>
                    {(ping > 0).then(|| view! {
                        <button type="button" class=move || pill(filter.get().pings) aria-pressed=move || filter.get().pings.to_string()
                            on:click=move |_| filter.update(|f| f.pings = !f.pings)>{i18n::t_args("match.chat_pings_pill", &[("count", ping_s.as_str())])}</button>
                    })}
                    {(announce > 0).then(|| view! {
                        <button type="button" class=move || pill(filter.get().announces) aria-pressed=move || filter.get().announces.to_string()
                            on:click=move |_| filter.update(|f| f.announces = !f.announces)>{i18n::t_args("match.chat_callouts_pill", &[("count", announce_s.as_str())])}</button>
                    })}
                    {[0_i64, 1].map(|t| {
                        let label = if t == 0 { i18n::t("match.chat_blue_only") } else { i18n::t("match.chat_red_only") };
                        view! {
                            <button type="button" class=move || pill(filter.get().team == Some(t)) aria-pressed=move || (filter.get().team == Some(t)).to_string()
                                on:click=move |_| toggle_team(t)>{label}</button>
                        }
                    }).collect_view()}
                    {recipients.into_iter().map(|r| {
                        let label = target(&Value::from(r as f64)).unwrap_or_else(|| "?".to_string());
                        let title = i18n::t_args("match.chat_recipient_title", &[("target", label.as_str())]);
                        let btn = i18n::t_args("match.chat_to_target", &[("target", label.as_str())]);
                        view! {
                            <button type="button" class=move || pill(filter.get().recipient == Some(r)) aria-pressed=move || (filter.get().recipient == Some(r)).to_string()
                                title=title
                                on:click=move |_| toggle_recipient(r)>{btn}</button>
                        }
                    }).collect_view()}
                    <button type="button" class="ds-btn" title=i18n::t("match.chat_copy_text_title") on:click=move |_| copy_plain(false)>{i18n::t("match.chat_copy_text")}</button>
                    <button type="button" class="ds-btn" title=i18n::t("match.chat_copy_md_title") on:click=move |_| copy_md(true)>{i18n::t("match.chat_copy_md")}</button>
                    {move || filter.get().narrows().then(|| view! {
                        <button type="button" class="ds-pill" on:click=move |_| reset()>{i18n::t("match.chat_reset_filters")}</button>
                    })}
                </div>
                {(!speakers.is_empty()).then(|| view! {
                    <div class="ds-panel-hd ds-pills">
                        <input class="ds-input" type="search" style="padding: 6px 10px; font-size: 12px; min-width: 170px"
                            placeholder=i18n::t("match.chat_search_placeholder") aria-label=i18n::t("match.chat_search_aria")
                            prop:value=move || filter.get().q
                            on:input=move |e| { let v = event_target_value(&e); filter.update(|f| f.q = v); } />
                        {speakers.into_iter().map(|(toon, name, team, said)| {
                            let side = if team == 1 { i18n::t("match.chat_side_red_lower") } else { i18n::t("match.chat_side_blue_lower") };
                            let said_s = said.to_string();
                            let title = i18n::t_plural(
                                "match.chat_speaker_title",
                                said as i64,
                                &[("name", name.as_str()), ("side", side.as_str()), ("count", said_s.as_str())],
                            );
                            let (on_toon, cls_toon, aria_toon) = (toon.clone(), toon.clone(), toon);
                            view! {
                                <button type="button" class=move || pill(filter.get().players.contains(&cls_toon))
                                    aria-pressed=move || filter.get().players.contains(&aria_toon).to_string()
                                    title=title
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
                            view! { <div class="ds-empty-row">{i18n::t("match.chat_empty_replay")}</div> }.into_any()
                        } else if f.narrows() {
                            view! { <div class="ds-empty-row">{i18n::t("match.chat_empty_filter")}
                                <button type="button" class="ds-pill" on:click=move |_| reset()>{i18n::t("match.chat_reset_filters")}</button></div> }.into_any()
                        } else {
                            view! { <div class="ds-empty-row">{i18n::t("match.chat_empty")}</div> }.into_any()
                        };
                    }
                    shown.into_iter().map(|msg| {
                        // i18n-ignore
                        let toon = text(get(msg, "player")).unwrap_or("");
                        let p = get(&feed_players, toon);
                        // i18n-ignore
                        let team = get(msg, "team");
                        let who_class = if is_num(team, 0.0) {
                            // i18n-ignore
                            "who ds-us"
                        } else if is_num(team, 1.0) {
                            // i18n-ignore
                            "who ds-them"
                        } else {
                            // i18n-ignore
                            "who muted"
                        };
                        // i18n-ignore
                        let name = text(get(p, "name")).unwrap_or(toon).to_string();
                        // i18n-ignore
                        let hero = text(get(p, "hero")).filter(|h| !h.is_empty()).map(str::to_string);
                        // i18n-ignore
                        let body = if num_eq(get(msg, "type"), MSG_CHAT) {
                            // i18n-ignore
                            let rec = target(get(msg, "recipient")).unwrap_or_else(|| "?".to_string());
                            view! {
                                <span class="ds-tag award">{rec}</span>
                                // i18n-ignore
                                <span class="msg">{text(get(msg, "text")).unwrap_or("").to_string()}</span>
                            }.into_any()
                        } else {
                            // i18n-ignore
                            let label = if num_eq(get(msg, "type"), MSG_PING) {
                                // i18n-ignore
                                match target(get(msg, "recipient")) {
                                    Some(to) => i18n::t_args("match.ping_target", &[("target", to.as_str())]),
                                    None => i18n::t("match.ping_plain"),
                                }
                            } else {
                                // i18n-ignore
                                announce_label(get(msg, "announcement"))
                            };
                            view! { <span class="muted" style="font-size: 11px; padding-top: 3px">{label}</span> }.into_any()
                        };
                        // i18n-ignore
                        let at = num(get(msg, "time"));
                        let clock = fmt_clock(at);
                        let seek_title = i18n::t_args("match.chat_seek_title", &[("clock", clock.as_str())]);
                        view! {
                            // i18n-ignore
                            <div class="ds-chat-row" id=format!("msg-{}", num(get(msg, "loop")) as i64)>
                                <button type="button" class="t" title=seek_title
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
    // i18n-ignore
    let messages = get(&m, "messages");
    let tally = |p: &Value| {
        let toon = text(get(p, "ToonHandle")).unwrap_or("");
        (
            // i18n-ignore
            count(get(p, "taunts")),
            // i18n-ignore
            count(get(p, "dances")),
            // i18n-ignore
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
        // i18n-ignore
        let team = if is_num(get(p, "team"), 1.0) { 1 } else { 0 };
        // i18n-ignore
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
            <SecHead num=n title=i18n::t("match.bm_title") />
            <div class="ds-panel flush scroll">
                <table class="ds-table">
                    <thead><tr><th>{i18n::t("nav.player")}</th><th>{i18n::t("match.bm_col_taunts")}</th><th>{i18n::t("match.bm_col_dances")}</th><th>{i18n::t("match.bm_col_sprays")}</th><th>{i18n::t("match.bm_col_voice")}</th><th>{i18n::t("match.bm_col_pings")}</th></tr></thead>
                    <tbody>{rows}</tbody>
                </table>
            </div>
        </section>
    })
}

#[component]
fn LevelAdvantage(svg: storm_web_core::matchdetail::LevelAdvSvg) -> impl IntoView {
    let host_ref = NodeRef::<leptos::html::Div>::new();
    let aria = i18n::t("match.level_adv_aria");
    Effect::new(move |_| {
        let Some(host) = host_ref.get() else {
            return;
        };
        host.set_text_content(None);
        let (w, h, mid) = (svg.w, svg.h, svg.mid);
        let (ws, hs, mids) = (w.to_string(), h.to_string(), mid.to_string());
        let h4 = (h - 4.0).to_string();
        let h6 = (h - 6.0).to_string();
        let root = svg_el(
            // i18n-ignore
            "svg",
            &[
                // i18n-ignore
                ("class", "ds-lvl"),
                // i18n-ignore
                ("viewBox", &format!("0 0 {ws} {hs}")),
                // i18n-ignore
                ("preserveAspectRatio", "none"),
                // i18n-ignore
                ("role", "img"),
                // i18n-ignore
                ("aria-label", &aria),
            ],
        );
        // i18n-ignore
        let defs = svg_el("defs", &[]);
        // i18n-ignore
        let cu = svg_el("clipPath", &[("id", "lvl-up")]);
        // i18n-ignore
        kid(
            &cu,
            &svg_el(
                "rect",                                                       // i18n-ignore
                &[("x", "0"), ("y", "0"), ("width", &ws), ("height", &mids)], // i18n-ignore
            ),
        );
        // i18n-ignore
        let cd = svg_el("clipPath", &[("id", "lvl-dn")]);
        kid(
            &cd,
            &svg_el(
                "rect",                                                         // i18n-ignore
                &[("x", "0"), ("y", &mids), ("width", &ws), ("height", &mids)], // i18n-ignore
            ),
        );
        kid(&defs, &cu);
        kid(&defs, &cd);
        kid(&root, &defs);
        kid(
            &root,
            &svg_el(
                "line", // i18n-ignore
                &[
                    ("x1", "0"),       // i18n-ignore
                    ("x2", &ws),       // i18n-ignore
                    ("y1", &mids),     // i18n-ignore
                    ("y2", &mids),     // i18n-ignore
                    ("class", "axis"), // i18n-ignore
                ],
            ),
        );
        for x in &svg.ticks {
            let xs = x.to_string();
            kid(
                &root,
                &svg_el(
                    "line", // i18n-ignore
                    &[
                        ("x1", &xs),       // i18n-ignore
                        ("x2", &xs),       // i18n-ignore
                        ("y1", &h6),       // i18n-ignore
                        ("y2", &hs),       // i18n-ignore
                        ("class", "axis"), // i18n-ignore
                    ],
                ),
            );
        }
        // i18n-ignore
        let dz = format!("{} Z", svg.d);
        kid(
            &root,
            &svg_el(
                "path",                                                        // i18n-ignore
                &[("d", &dz), ("class", "up"), ("clip-path", "url(#lvl-up)")], // i18n-ignore
            ),
        );
        kid(
            &root,
            &svg_el(
                "path",                                                        // i18n-ignore
                &[("d", &dz), ("class", "dn"), ("clip-path", "url(#lvl-dn)")], // i18n-ignore
            ),
        );
        // i18n-ignore
        kid(&root, &svg_el("path", &[("d", &svg.d), ("class", "line")]));
        for (x, mk) in &svg.marks {
            let xs = x.to_string();
            let ln = svg_el(
                "line", // i18n-ignore
                &[
                    ("x1", &xs),       // i18n-ignore
                    ("x2", &xs),       // i18n-ignore
                    ("y1", "4"),       // i18n-ignore
                    ("y2", &h4),       // i18n-ignore
                    ("class", "mark"), // i18n-ignore
                ],
            );
            // i18n-ignore
            let t = svg_el("title", &[]);
            t.set_text_content(Some(&mk.label));
            kid(&ln, &t);
            kid(&root, &ln);
        }
        for (x, rw, title) in &svg.rects {
            let rc = svg_el(
                "rect", // i18n-ignore
                &[
                    ("x", &x.to_string()),      // i18n-ignore
                    ("width", &rw.to_string()), // i18n-ignore
                    ("y", "0"),                 // i18n-ignore
                    ("height", &hs),            // i18n-ignore
                    ("fill", "transparent"),    // i18n-ignore
                ],
            );
            // i18n-ignore
            let t = svg_el("title", &[]);
            t.set_text_content(Some(title));
            kid(&rc, &t);
            kid(&root, &rc);
        }
        kid(&host, &root);
        // i18n-ignore
        let leg = el("div", "ds-lvl-legend");
        // i18n-ignore
        kid(&leg, &txt("span", "", "0:00"));
        for (_, mk) in &svg.marks {
            // i18n-ignore
            let sp = el("span", "");
            // i18n-ignore
            kid(&sp, &txt("b", "", "┆"));
            // i18n-ignore
            let tail =
                document().create_text_node(&format!(" {} · {}", mk.label, fmt_dur(Some(mk.t))));
            let _ = sp.append_child(&tail);
            kid(&leg, &sp);
        }
        // i18n-ignore
        kid(&leg, &txt("span", "", &fmt_dur(Some(svg.length))));
        kid(&host, &leg);
    });
    view! { <div node_ref=host_ref></div> }
}

/// What the page reads of the match, computed once.
struct Ctx {
    m: Value,
    by_toon: Value,
    rank: Value,
    players: Vec<Value>,
    id: i64,
    me_toon: Option<String>,
    my_team: Option<i64>,
    party_sizes: Arc<HashMap<String, i64>>,
    performance_scores: Arc<HashMap<String, u8>>,
    vitals: Arc<HashMap<String, PlayerVitals>>,
    xp_breakdown: Option<XpBreakdown>,
}

impl Ctx {
    /// `side`: US / THEM from the operator's point of view, BLUE / RED without an operator, a dash when unknown.
    fn side(&self, t: &Value) -> String {
        match t.as_f64() {
            Some(t) if t >= 0.0 => match self.my_team {
                None => {
                    if t == 0.0 {
                        i18n::t("match.side_blue_upper")
                    } else {
                        i18n::t("match.side_red_upper")
                    }
                }
                Some(mt) => {
                    if t == mt as f64 {
                        i18n::t("match.side_us_upper")
                    } else {
                        i18n::t("match.side_them_upper")
                    }
                }
            },
            _ => "—".into(),
        }
    }
    fn team_label(&self, t: i64) -> String {
        match self.my_team {
            None => {
                if t == 0 {
                    i18n::t("card.blue_team")
                } else {
                    i18n::t("card.red_team")
                }
            }
            Some(mt) => {
                if t == mt {
                    i18n::t("card.own_team")
                } else {
                    i18n::t("card.other_team")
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

/// One-click Discord/Markdown summary copy button with transient inline confirmation.
#[component]
fn CopySummary(ctx: Arc<Ctx>) -> impl IntoView {
    let dim = use_dim();
    let map_labels = use_maps();
    let state = RwSignal::new(0u8); // 0 idle, 1 copied, 2 refused
    let gen = RwSignal::new(0u32);
    let on_click = move |_| {
        let m = &ctx.m;
        // i18n-ignore
        let map_key = text(get(m, "map")).unwrap_or("");
        let map_lbl = map_labels.with_untracked(|ml| ml.label(map_key));
        // i18n-ignore
        let mode_lbl = storm_web_core::card::mode_name(get(m, "mode").as_i64());
        // i18n-ignore
        let dur = fmt_dur(Some(num(get(m, "length"))));
        // i18n-ignore
        let winner = get(m, "winner");
        let verdict = match ctx.my_team {
            Some(t) if is_num(winner, t as f64) => i18n::t("result.victory"),
            Some(_) => i18n::t("result.defeat"),
            None if is_num(winner, 0.0) => i18n::t("card.blue_wins"),
            None => i18n::t("card.red_wins"),
        };
        // i18n-ignore
        let rank_name = text(get(&ctx.rank, "rank_name"));
        // i18n-ignore
        let rank_delta = get(&ctx.rank, "points_delta").as_i64();
        let rank = rank_name.map(|r| (r, rank_delta));
        let me = ctx.me_toon.as_deref().and_then(|t| {
            ctx.players
                .iter()
                .find(|p| text(get(p, "ToonHandle")) == Some(t))
        });
        let hero_lbl = me
            // i18n-ignore
            .and_then(|p| text(get(p, "hero")))
            .filter(|h| !h.is_empty())
            .map(|h| dim.with_untracked(|d| d.label(h)));
        let score = ctx
            .me_toon
            .as_deref()
            .and_then(|t| ctx.performance_scores.get(t).copied());
        let g = me.map(|p| get(p, "gameStats"));
        let kda = g.map(|g| {
            (
                num(get(g, "SoloKill")) as i64,
                // i18n-ignore
                num(get(g, "Deaths")) as i64,
                assists(g) as i64,
            )
        });
        let summary = format_match_summary(&MatchSummaryText {
            map: &map_lbl,
            mode: (!mode_lbl.is_empty()).then_some(mode_lbl.as_str()),
            duration: &dur,
            verdict: &verdict,
            rank,
            hero: hero_lbl.as_deref(),
            score,
            kda,
            hero_dmg: g.map(|g| num(get(g, "HeroDamage"))),
            siege_dmg: g.map(|g| num(get(g, "SiegeDamage"))),
            // i18n-ignore
            healing: g.map(|g| num(get(g, "Healing"))),
            xp: g.map(|g| num(get(g, "ExperienceContribution"))),
        });
        let Some(current) = gen.try_update(|n| {
            *n = n.wrapping_add(1);
            *n
        }) else {
            return;
        };
        spawn_local(async move {
            let next = if net::copy_text(&summary).await.is_ok() {
                1
            } else {
                2
            };
            if gen.try_get_untracked() == Some(current) {
                let _ = state.try_set(next);
                net::after_ms(2500, move || {
                    if gen.try_get_untracked() == Some(current) {
                        let _ = state.try_set(0);
                    }
                });
            }
        });
    };
    view! {
        <button type="button" class="ds-btn small" class:on=move || state.get() == 1 on:click=on_click>
            {move || match state.get() {
                1 => i18n::t("match.summary_copied"),
                2 => i18n::t("match.copy_refused"),
                _ => i18n::t("match.copy_summary"),
            }}
        </button>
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
                // i18n-ignore
                .filter_map(|p| text(get(p, "hero")).filter(|h| !h.is_empty()))
                .map(|h| {
                    let icon = d.icon(h).map(|p| portrait_src(p, rev.as_deref()));
                    (h.to_string(), (icon, d.ring(Some(h)).to_string()))
                })
                .collect()
        });
        leptos::task::spawn_local(async move {
            let insights =
                net::get_json::<serde_json::Value>(&format!("/api/matches/{}/insights", ctx.id))
                    .await
                    .ok()
                    .map(|v| MatchInsights::from_json(&v));
            // i18n-ignore
            let detail = serde_json::json!({"id": ctx.id, "match": ctx.m, "players": ctx.by_toon});
            let card = build_card(&CardInput {
                detail: &detail,
                insights: insights.as_ref(),
                me_toon: ctx.me_toon.as_deref(),
                show_names,
                // i18n-ignore
                local_day: text(get(&ctx.m, "date")).and_then(crate::card::local_day),
            });
            let art = crate::card::Art {
                minimap: if has_map_art(&card.map) {
                    minimap_image(&card.map)
                } else {
                    String::new()
                },
                heroes,
            };
            let png = crate::card::render_png(&card, &art).await;
            // Recheck after the final await, before a download can expose the captured names.
            // Switching them back on does not authorize the old export again.
            let Some(current) = privacy_revision.try_get_untracked() else {
                return;
            };
            let status = if show_names && current != started_at {
                (i18n::t("match.card_canceled"), false)
            } else {
                match png.and_then(|blob| crate::clip::download_blob(&blob, &card.file_name)) {
                    Ok(()) => (
                        i18n::t_args("match.card_started", &[("file", card.file_name.as_str())]),
                        false,
                    ),
                    Err(e) => (
                        i18n::t_args("match.card_error", &[("error", e.as_str())]),
                        true,
                    ),
                }
            };
            msg.set(Some(status));
            busy.set(false);
        });
    };
    view! {
        <button type="button" class=move || pill(names.get()) role="switch" aria-checked=move || names.get().to_string()
            title=i18n::t("match.card_names_title") on:click=toggle>{i18n::t("match.card_names_label")}</button>
        <button type="button" class="ds-pill" disabled=move || busy.get() on:click=save
            title=move || if busy.get() { i18n::t("match.card_rendering") } else { i18n::t("match.card_save_title") }>
            {move || busy.get().then(|| view! { <crate::loading::ActivityText label=i18n::t("loading.png") /> })}
            {move || (!busy.get()).then(|| i18n::t("match.card_save_button"))}
        </button>
        {move || msg.get().map(|(t, bad)| view! { <span class="muted" style=if bad { "color: var(--loss-soft); font-size: 11px; align-self: center" } else { "font-size: 11px; align-self: center" }>{t}</span> })}
    }
}

fn side_cls(t: &Value) -> &'static str {
    match t.as_f64() {
        Some(t) if t >= 0.0 => {
            if t == 0.0 {
                // i18n-ignore
                "ds-us"
            } else {
                // i18n-ignore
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
    let attrs = fetch_reference_json(
        || "/api/dim/hero-attributes".to_string(),
        |v| {
            v.as_object()
                .map(|o| {
                    o.iter()
                        .filter_map(|(k, val)| Some((k.clone(), val.as_str()?.to_owned())))
                        .collect::<HashMap<String, String>>()
                })
                .unwrap_or_default()
        },
    );
    let data = fetch_reference(move || {
        format!(
            "/api/matches/{}",
            // i18n-ignore
            uri_component(&params.read().get("id").unwrap_or_default())
        )
    });
    let base_insights_url = Memo::new(move |_| {
        // i18n-ignore
        let raw_id = params.read().get("id").unwrap_or_default();
        (!raw_id.is_empty()).then(|| format!("/api/matches/{}/insights", uri_component(&raw_id)))
    });
    let base_insights =
        fetch_opt_reference_json(move || base_insights_url.get(), MatchInsights::from_json);
    let resources = MatchResources {
        data,
        insights: base_insights,
    };
    move || {
        match data.get() {
        None => view! { <div class="ds-page"><LoadingBlock label=i18n::t("loading.match") shape=Shape::Replay /></div> }.into_any(),
        Some(Ok(d)) if d.is_object() => {
            let names: Vec<String> = operator.get().iter().map(|n| n.to_lowercase()).collect();
            // i18n-ignore
            let players: Vec<Value> = get(&d, "players").as_object().map(|o| o.values().cloned().collect()).unwrap_or_default();
            let handles = toons.get();
            // i18n-ignore
            let server_toon = text(get(&d, "perspective_toon"));
            let me = server_toon
                .and_then(|st| players.iter().find(|p| text(get(p, "ToonHandle")) == Some(st)))
                .or_else(|| {
                    players.iter().find(|p| {
                        text(get(p, "ToonHandle"))
                            .is_some_and(|t| handles.iter().any(|known| known == t))
                    })
                })
                // i18n-ignore
                .or_else(|| players.iter().find(|p| names.contains(&text(get(p, "name")).unwrap_or("").to_lowercase())));
            let mut party_sizes = HashMap::new();
            let mut performance_scores = HashMap::new();
            let mut vitals = HashMap::new();
            for p in &players {
                if let Some(toon) = text(get(p, "ToonHandle")) {
                    if let Some(ps) = party_size(&d, toon) {
                        party_sizes.insert(toon.to_string(), ps);
                    }
                    if let Some(sc) = performance_score(&d, toon) {
                        performance_scores.insert(toon.to_string(), sc);
                    }
                    if let Some(vt) = player_vitals(&d, toon) {
                        vitals.insert(toon.to_string(), vt);
                    }
                }
            }
            let xp_breakdown = XpBreakdown::from_root(&d);
            let ctx = Arc::new(Ctx {
                // i18n-ignore
                m: get(&d, "match").clone(),
                // i18n-ignore
                by_toon: get(&d, "players").clone(),
                // i18n-ignore
                rank: get(&d, "rank").clone(),
                // i18n-ignore
                id: num(get(&d, "id")) as i64,
                me_toon: me.and_then(|p| text(get(p, "ToonHandle"))).map(str::to_string),
                // i18n-ignore
                my_team: me.and_then(|p| get(p, "team").as_f64()).map(|t| t as i64),
                players,
                party_sizes: Arc::new(party_sizes),
                performance_scores: Arc::new(performance_scores),
                vitals: Arc::new(vitals),
                xp_breakdown,
            });
            header_and_tabs(ctx, adv, replay, clock, talents, attrs, resources).into_any()
        }
        Some(_) => view! {
            <div class="ds-page"><div class="ds-empty" style="margin-top: 24px">{i18n::t("match.not_found")}<Link to=super::matches::archive_return_path()>{i18n::t("archive.return")}</Link></div></div>
        }.into_any(),
    }
    }
}

#[derive(Clone, Copy)]
struct MatchResources {
    data: LocalResource<Result<Value, String>>,
    insights: JsonResource<MatchInsights>,
}

fn header_and_tabs(
    ctx: Arc<Ctx>,
    adv: RwSignal<bool>,
    replay: RwSignal<bool>,
    clock: crate::replay::ReplayClock,
    talents: RwSignal<HashMap<String, DimTalent>>,
    attrs: JsonResource<HashMap<String, String>>,
    resources: MatchResources,
) -> impl IntoView {
    let map_labels = use_maps();
    let m = &ctx.m;
    // i18n-ignore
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
    // i18n-ignore
    let tk = |t: usize| num(get(m, &format!("team{t}Takedowns")));
    // i18n-ignore
    let map = text(get(m, "map")).unwrap_or("").to_string();
    let header_style = if has_map_art(&map) {
        map_art(&map)
    } else {
        String::new()
    };
    let verdict = match ctx.my_team {
        Some(_) => view! { <span class=format!("ds-verdict {}", if won { "w" } else { "l" })>{if won { i18n::t("result.victory") } else { i18n::t("result.defeat") }}</span> }.into_any(),
        None => view! { <span class="ds-verdict n">{if is_num(winner, 0.0) { i18n::t("card.blue_wins") } else { i18n::t("card.red_wins") }}</span> }.into_any(),
    };
    let (first_obj, first_fort, first_keep) = (
        get(m, "firstObjective"),
        get(m, "firstFort"),
        get(m, "firstKeep"),
    );
    let cls = |t: usize| side_cls(&Value::from(t as f64));
    // i18n-ignore
    let version = get(get(m, "version"), "m_build");
    let build = if version.is_null() {
        String::new()
    } else {
        version.to_string()
    };
    let raw_href = format!("/api/matches/{}/raw?stream=tracker", ctx.id);
    let tab_ctx = ctx.clone();
    let card_ctx = ctx.clone();
    let copy_ctx = ctx.clone();
    // A moment of the game the page asks the viewer to show. Set by a chat message's clock, which
    // also brings the Replay 2D tab forward.
    let goto = Callback::new(move |at: f64| {
        clock.seek.set(Some(at));
        replay.set(true);
    });
    // i18n-ignore
    let mode_val = get(m, "mode").as_i64();
    // i18n-ignore
    let date_txt = net::fmt_time(text(get(m, "date")));
    // i18n-ignore
    let dur_txt = fmt_dur(Some(num(get(m, "length"))));
    // i18n-ignore
    let chat_n_hdr = chat_count(get(m, "messages"));
    let rank_info = &ctx.rank;
    let rank_badge = {
        // i18n-ignore
        let name = text(get(rank_info, "rank_name")).map(str::to_owned);
        // i18n-ignore
        let pts = get(rank_info, "total_points").as_i64();
        // i18n-ignore
        let delta = get(rank_info, "points_delta").as_i64();
        match (name, pts) {
            (Some(r), Some(p)) => {
                let ps = p.to_string();
                let lbl = i18n::t_args(
                    "match.rank_pts",
                    &[("rank", r.as_str()), ("pts", ps.as_str())],
                );
                let delta_tag = delta.map(|d| {
                    // i18n-ignore
                    let cls = if d >= 0 { "ds-tag win" } else { "ds-tag loss" };
                    let s = if d >= 0 {
                        // i18n-ignore
                        format!("+{d}")
                    } else {
                        d.to_string()
                    };
                    view! { <span class=cls>{s}</span> }
                });
                Some(view! {
                    <span class="ds-tag award">{lbl}</span>
                    {delta_tag}
                })
            }
            _ => None,
        }
    };
    let my_score_badge = ctx
        .me_toon
        .as_deref()
        .and_then(|t| ctx.performance_scores.get(t).copied())
        .map(|sc| {
            let sc_s = sc.to_string();
            view! {
                <span class=score_tag_class(sc)>
                    {i18n::t_args("match.score_badge", &[("score", sc_s.as_str())])}
                </span>
            }
        });
    view! {
        <div class="ds-page">
            <header class="ds-mhead" style=header_style>
                <div class="ds-kicker"><ModeTag mode=mode_val />" "{date_txt}" · "{dur_txt}{i18n::t("match.build_prefix")}{build}</div>
                <h1 class="ds-title" style="cursor: default">{move || map_labels.with(|ml| ml.label(&map))}</h1>
                <div style="display:flex;align-items:center;flex-wrap:wrap;gap:8px">{verdict}{my_score_badge}{rank_badge}</div>
                <div class="ds-score">
                    <div><span class="ds-label">{i18n::t("stat.takedowns")}</span><strong class=cls(order[0])>{tk(order[0])}</strong><span>"–"</span><strong class=cls(order[1])>{tk(order[1])}</strong></div>
                    <div><span class="ds-label">{i18n::t("match.team_level")}</span><strong class=cls(order[0])>{lvl(order[0])}</strong><span>"–"</span><strong class=cls(order[1])>{lvl(order[1])}</strong></div>
                    <div><span class="ds-label">{i18n::t("match.first_objective")}</span><strong class=side_cls(first_obj)>{ctx.side(first_obj)}</strong></div>
                    <div><span class="ds-label">{i18n::t("match.first_fort")}</span><strong class=side_cls(first_fort)>{ctx.side(first_fort)}</strong></div>
                    {first_keep.as_f64().is_some_and(|k| k >= 0.0).then(|| view! { <div><span class="ds-label">{i18n::t("match.first_keep")}</span><strong class=side_cls(first_keep)>{ctx.side(first_keep)}</strong></div> })}
                    <div><span class="ds-label">{i18n::t("nav.chat")}</span><strong>{chat_n_hdr}</strong></div>
                </div>
            </header>

            <div class="ds-tabs">
                <Link to=super::matches::archive_return_path() class="ds-pill">
                    {i18n::t("archive.return")}
                </Link>
                <button type="button" class=move || pill(!replay.get()) on:click=move |_| replay.set(false)>{i18n::t("match.tab_score")}</button>
                <button type="button" class=move || pill(replay.get()) on:click=move |_| replay.set(true)>{i18n::t("match.tab_replay")}</button>
                <CopySummary ctx=copy_ctx />
                <SaveCard ctx=card_ctx />
                <a class="ds-pill" href=raw_href target="_blank" rel="noreferrer">{i18n::t("match.raw_dump")}</a>
            </div>

            {move || if replay.get() {
                view! { <div style="margin-top: 16px"><crate::replay::Replay2D id=ctx.id.to_string() clock=clock match_data=resources.data insights=resources.insights /></div> }.into_any()
            } else {
                score_tab(tab_ctx.clone(), adv, talents, attrs, resources.insights, goto).into_any()
            }}
        </div>
    }
}

/// Score tab. Sections are numbered in order like React: a section that renders nothing still takes its number.
fn score_tab(
    ctx: Arc<Ctx>,
    adv: RwSignal<bool>,
    talents: RwSignal<HashMap<String, DimTalent>>,
    attrs: JsonResource<HashMap<String, String>>,
    base_insights: JsonResource<MatchInsights>,
    on_seek: Callback<f64>,
) -> impl IntoView {
    let dim = use_dim();
    let map_labels = use_maps();
    let m = &ctx.m;
    let order = ctx.order();
    // i18n-ignore
    let winner = get(m, "winner");
    // i18n-ignore
    let bans = get(m, "bans");
    // i18n-ignore
    let picks_v = get(m, "picks");
    // i18n-ignore
    let length = num(get(m, "length"));
    let players = Arc::new(ctx.players.clone());
    // One filter shared by the chat section and the scoreboard badges, so pressing a badge opens
    // the feed on that player instead of leaving the operator to find them in the list.
    let chat_filter = RwSignal::new(ChatFilter::default());
    // i18n-ignore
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
        // i18n-ignore
        let mut forts: Vec<&Value> = get(m, "structures")
            .as_object()
            .map(|o| {
                o.values()
                    // i18n-ignore
                    .filter(|s| some(get(s, "destroyed")) && text(get(s, "name")) == Some("Fort"))
                    .collect()
            })
            .unwrap_or_default();
        // i18n-ignore
        forts.sort_by(|a, b| num(get(a, "destroyed")).total_cmp(&num(get(b, "destroyed"))));
        forts.first().copied()
    };
    let marks: Vec<Mark> = fort
        .map(|f| {
            // i18n-ignore
            let owner = if is_num(get(f, "team"), 0.0) {
                1.0
            } else {
                0.0
            };
            let side_lo = ctx.side(&Value::from(owner)).to_lowercase();
            vec![Mark {
                // i18n-ignore
                t: num(get(f, "destroyed")),
                label: if ctx.my_team.is_none() {
                    i18n::t_args(
                        "match.first_fort_mark_neutral",
                        &[("side", side_lo.as_str())],
                    )
                } else {
                    i18n::t_args("match.first_fort_mark_persp", &[("side", side_lo.as_str())])
                },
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
        let fp_suffix = if some(first_pick) {
            let outcome = if first_pick.as_bool().unwrap_or(false) {
                i18n::t("compare.won_lower")
            } else {
                i18n::t("compare.lost_lower")
            };
            i18n::t_args("match.draft_first_pick", &[("outcome", outcome.as_str())])
        } else {
            String::new()
        };
        let sub = i18n::t_args("match.draft_sub", &[("first_pick", fp_suffix.as_str())]);
        let sides = order.iter().map(|&t| {
            let ps: Vec<String> = arr(idx(picks_v, t)).iter().filter_map(|x| text(x).map(str::to_string)).collect();
            // i18n-ignore
            let in_team: Vec<&Value> = ctx.players.iter().filter(|p| is_num(get(p, "team"), t as f64)).collect();
            // i18n-ignore
            let picks: Vec<String> = if ps.is_empty() { in_team.iter().map(|p| text(get(p, "hero")).unwrap_or("").to_string()).collect() } else { ps };
            let team_bans = arr(idx(bans, t)).to_vec();
            let ban_view = (!team_bans.is_empty()).then(|| view! {
                <div class="ds-dbans">
                    {team_bans.into_iter().map(|b| {
                        let phase = ban_phase(&b);
                        move || {
                            let a = attrs.get().and_then(Result::ok).unwrap_or_default();
                            match ban_hero(&b, &a) {
                                Some(h) => view! { <span class="ds-dban"><Portrait hero=h size=40 tone=Tone::Ban /><em>{phase.clone()}</em></span> }.into_any(),
                                None => view! { <span class="ds-dban"><span class="ds-tag award" style="margin-top: 12px">{i18n::t("match.draft_no_ban")}</span></span> }.into_any(),
                            }
                        }
                    }).collect_view()}
                </div>
            });
            // i18n-ignore
            let first = is_num(get(picks_v, "first"), t as f64);
            let pick_views = picks.iter().map(|h| {
                // i18n-ignore
                let p = in_team.iter().find(|x| text(get(x, "hero")) == Some(h.as_str())).copied();
                let toon = p.and_then(|p| text(get(p, "ToonHandle"))).map(str::to_string);
                let you = toon.is_some() && toon == ctx.me_toon;
                let h_lbl = h.clone();
                // i18n-ignore
                let player_nm = p.and_then(|p| text(get(p, "name"))).unwrap_or("").to_string();
                let inner = view! {
                    <Portrait hero=h.clone() size=52 tone=tone_of(t as i64) />
                    <div><strong>{move || dim.with(|d| d.label(&h_lbl))}</strong><em>{player_nm}</em></div>
                    {you.then(|| view! { <span class="ds-tag you">{i18n::t("match.badge_you")}</span> })}
                };
                match toon {
                    Some(tn) => view! { <Link to=format!("/player/{}", uri_component(&tn)) class="ds-dpick">{inner}</Link> }.into_any(),
                    None => view! { <span class="ds-dpick">{inner}</span> }.into_any(),
                }
            }).collect_view();
            let side_lo = if t == 0 { i18n::t("match.chat_side_blue_lower") } else { i18n::t("match.chat_side_red_lower") };
            view! {
                <div class=format!("ds-dside {}", if t == 0 { "blue" } else { "red" })>
                    <div class="ds-dside-hd">
                        <span class=format!("ds-label {}", if t == 0 { "ds-us" } else { "ds-them" }) style="margin: 0">{format!("{} · {}", ctx.team_label(t as i64), side_lo)}</span>
                        {first.then(|| view! { <span class="ds-tag fp">{i18n::t("match.draft_first_pick_badge")}</span> })}
                    </div>
                    {ban_view}
                    <div class="ds-dpicks">{pick_views}</div>
                </div>
            }
        }).collect_view();
        view! {
            <section class="ds-sec" id="sec-draft">
                <SecHead num=n title=i18n::t("match.draft_title") sub=sub />
                <div class="ds-draft">{sides}</div>
            </section>
        }
    });
    let board_n = next();
    let tables = order.iter().map(|&t| view! {
        <ScoreTable players=players.clone() team=t as i64 label=ctx.team_label(t as i64) adv=adv me_toon=ctx.me_toon.clone() maxes=maxes.clone() talents=talents chat=chat_counts.clone() pick=pick_chat
            party_sizes=ctx.party_sizes.clone() performance_scores=ctx.performance_scores.clone() vitals=ctx.vitals.clone() />
    }).collect_view();
    let level_n = (arr(get(m, "levelAdvTimeline")).len() > 1).then(&mut next);
    let level = {
        let tl = arr(get(m, "levelAdvTimeline"));
        level_n.map(|n| {
            let side_team = if ctx.my_team == Some(1) { 1 } else { 0 };
            let sub = if ctx.my_team.is_none() {
                i18n::t("match.level_sub_blue")
            } else {
                i18n::t("match.level_sub_you")
            };
            let svg = level_adv(tl, length, side_team, &marks);
            view! {
                <section class="ds-sec" id="sec-level">
                    <SecHead num=n title=i18n::t("match.level_title") sub=sub />
                    <div class="ds-panel">{svg.map(|svg| view! { <LevelAdvantage svg=svg /> })}</div>
                </section>
            }
        })
    };
    let xp_timeline = arr(get(m, "XPBreakdown"));
    let has_xp_line = xp_timeline.len() > 1;
    let xp_n = (has_xp_line || ctx.xp_breakdown.is_some()).then(&mut next);
    let xp = xp_n.map(|n| {
        let line_view = has_xp_line.then(|| {
            let (blue, red) = xp_lines(xp_timeline).unwrap_or_default();
            view! {
                <svg width="100%" height="130" viewBox="0 0 100 100" preserveAspectRatio="none" role="img" aria-label=i18n::t("match.team_xp_aria")>
                    <polyline points=blue fill="none" stroke="var(--tm-blue)" stroke-width="2" vector-effect="non-scaling-stroke"></polyline>
                    <polyline points=red fill="none" stroke="var(--tm-red)" stroke-width="2" vector-effect="non-scaling-stroke"></polyline>
                </svg>
            }
        });
        let sources_view = ctx.xp_breakdown.map(|bd| view! { <XpSourcesPanel xp=bd /> });
        view! {
            <section class="ds-sec" id="sec-xp">
                <SecHead num=n title=i18n::t("match.team_xp_title")>
                    <span class="ds-us">{i18n::t("match.chat_side_blue_lower")}</span>" / "<span class="ds-them">{i18n::t("match.chat_side_red_lower")}</span>
                </SecHead>
                <div class="ds-panel">
                    {line_view}
                    {sources_view}
                </div>
            </section>
        }
    });
    let death_data = match_deaths(&ctx.players, m);
    let deaths_n = (!death_data.dots.is_empty()).then(&mut next);
    let deaths_panel = deaths_n.map(|n| {
        // i18n-ignore
        let map_name = text(get(m, "map")).unwrap_or("").to_string();
        view! { <MatchDeathHeatmap map=map_name dots=Arc::new(death_data.dots) bounds=death_data.bounds cores=death_data.cores n=n /> }
    });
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
                    // i18n-ignore
                    name: text(get(p, "name")).unwrap_or("").to_string(),
                    // i18n-ignore
                    hero: text(get(p, "hero")).unwrap_or("").to_string(),
                    // i18n-ignore
                    team: if is_num(get(p, "team"), 1.0) { 1 } else { 0 },
                },
            ))
        })
        .collect();
    let has_timeline = !timeline_events(m, &ctx.by_toon).is_empty();
    // i18n-ignore
    let messages_v = get(m, "messages");
    let has_bm = ctx.players.iter().any(|p| {
        // i18n-ignore
        let toon = text(get(p, "ToonHandle")).unwrap_or("");
        // i18n-ignore
        count(get(p, "taunts"))
            // i18n-ignore
            + count(get(p, "dances"))
            // i18n-ignore
            + count(get(p, "sprays"))
            // i18n-ignore
            + count(get(p, "voiceLines"))
            + pings(messages_v, toon)
            > 0
    });
    let timeline_n = has_timeline.then(&mut next);
    let chat_n = next();
    let bm_n = has_bm.then(&mut next);
    let full_n = next();
    // i18n-ignore
    let kills_total = count(get(m, "takedowns"));
    let blue_wins = is_num(winner, 0.0);
    let raw_href = format!("/api/matches/{}/raw?stream=tracker", ctx.id);
    // i18n-ignore
    let chat_total = chat_count(get(m, "messages"));
    // Context line of the chat exports: the transcript lines carry a clock, not a game.
    let chat_header = format!(
        "{} \u{2014} {} \u{2014} {}",
        // i18n-ignore
        text(get(m, "map"))
            .map(|k| map_labels.with_untracked(|ml| ml.label(k)))
            .unwrap_or_else(|| i18n::t("chat.unknown_map")),
        // i18n-ignore
        net::fmt_time(text(get(m, "date"))),
        fmt_dur(Some(length))
    );
    let chat_num_s = format!("{chat_n:02}");
    let chat_total_s = chat_total.to_string();
    // One chip per section of the tab, in the same order and with the same numbers: an 11-section
    // dossier is otherwise navigable only by scrolling, which is what hid the chat.
    let chips: Vec<(String, &'static str)> = [
        draft_n.map(|n| {
            (
                format!("{n:02} {}", i18n::t("match.draft_title")),
                // i18n-ignore
                "sec-draft",
            )
        }),
        Some((
            format!("{board_n:02} {}", i18n::t("match.scoreboard_title")),
            // i18n-ignore
            "sec-board",
        )),
        level_n.map(|n| {
            (
                format!("{n:02} {}", i18n::t("match.level_title")),
                // i18n-ignore
                "sec-level",
            )
        }),
        xp_n.map(|n| {
            (
                format!("{n:02} {}", i18n::t("match.team_xp_title")),
                // i18n-ignore
                "sec-xp",
            )
        }),
        deaths_n.map(|n| {
            (
                format!("{n:02} {}", i18n::t("match.deaths_title")),
                // i18n-ignore
                "sec-deaths",
            )
        }),
        Some((
            format!("{insights_n:02} {}", i18n::t("insights.fights_title")),
            // i18n-ignore
            "sec-fights",
        )),
        Some((
            format!("{:02} {}", insights_n + 1, i18n::t("insights.window_title")),
            // i18n-ignore
            "sec-window",
        )),
        Some((
            format!("{:02} {}", insights_n + 2, i18n::t("insights.col_camps")),
            // i18n-ignore
            "sec-camps",
        )),
        timeline_n.map(|n| {
            (
                format!("{n:02} {}", i18n::t("match.timeline_title")),
                // i18n-ignore
                "sec-timeline",
            )
        }),
        Some((
            i18n::t_args(
                "match.chip_chat",
                &[
                    ("num", chat_num_s.as_str()),
                    ("count", chat_total_s.as_str()),
                ],
            ),
            CHAT_ANCHOR,
        )),
        bm_n.map(|n| {
            (
                format!("{n:02} {}", i18n::t("match.bm_title")),
                // i18n-ignore
                "sec-bm",
            )
        }),
        Some((
            format!("{full_n:02} {}", i18n::t("match.full_data_title")),
            // i18n-ignore
            "sec-full",
        )),
    ]
    .into_iter()
    .flatten()
    .collect();
    let (mm, by_toon) = (Arc::new(ctx.m.clone()), Arc::new(ctx.by_toon.clone()));
    view! {
        <nav class="ds-nav" aria-label=i18n::t("match.sections_aria")>
            {chips.into_iter().map(|(label, anchor)| view! {
                <button type="button" on:click=move |_| scroll_to(anchor)>{label}</button>
            }).collect_view()}
        </nav>
        {draft}
        <section class="ds-sec" id="sec-board">
            <SecHead num=board_n title=i18n::t("match.scoreboard_title")>
                <button type="button" class=move || pill(adv.get()) on:click=move |_| adv.update(|a| *a = !*a)>{move || if adv.get() { i18n::t("match.basic_stats") } else { i18n::t("match.advanced_stats") }}</button>
            </SecHead>
            {tables}
        </section>
        {level}
        {xp}
        {deaths_panel}
        <MatchInsightsSections id=ctx.id my_team=ctx.my_team who=who first=insights_n base_insights=base_insights />
        {timeline_n.map(|n| view! { <MatchTimeline m=mm.clone() players=by_toon.clone() n=n /> })}
        <ChatLog m=mm.clone() players=by_toon n=chat_n filter=chat_filter header=chat_header on_seek=on_seek />
        {bm_n.map(|n| view! { <BmTable players=players m=mm n=n /> })}
        <section class="ds-sec" id="sec-full">
            <SecHead num=full_n title=i18n::t("match.full_data_title") />
            <div class="ds-panel flush">
                <div class="ds-kv"><span>{i18n::t("match.winner_label")}</span><span class=if blue_wins { "ds-us" } else { "ds-them" }>{if blue_wins { i18n::t("card.blue_team") } else { i18n::t("card.red_team") }}</span></div>
                <div class="ds-kv"><span>{i18n::t("stat.takedowns")}</span><span class="ds-num">{kills_total}</span></div>
                <div class="ds-kv"><span>{i18n::t("match.raw_decoded_dump")}</span><a style="color: var(--accent-2)" href=raw_href target="_blank" rel="noreferrer">{i18n::t("match.tracker_events_link")}</a></div>
            </div>
        </section>
    }
}
