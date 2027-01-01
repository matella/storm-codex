//! Scouting report: the "dossier" page of one report. Port of `web/src/pages/ScoutingReport.tsx` and of the `ds`
//! components it uses. The HTML export is `crate::export` (pure generator in `core/reportexport.rs`).

use crate::loading::{LoadingBlock, Shape};
use std::{collections::HashMap, sync::Arc};

use leptos::{ev, html, prelude::*, task::spawn_local};
use leptos_router::hooks::{use_navigate, use_params_map};
use serde_json::Value;
use storm_web_core::{
    aggregates::has_map_art,
    api_error::{error_parts_from_body, warning_text},
    i18n, net,
    players::ChatHabits,
    route::uri_component,
    scouting::{
        compact_evidence, day, fmt_len, fmt_rate, humanize, kn, map_anchor, maps_with_plans, pct,
        pid_names, upload_label, Analysis, Count, Evidence, Facts, GameRow, HeroCall, HeroRow,
        MapCall, MapFacts, MapPlan, Point, Rate, ScoutGame, ScoutingReport as Report,
    },
    session::to_fixed1,
};

use crate::ui::{
    fetch_json, fetch_reference_json, map_art, use_dim, use_maps, Link, Portrait, SecHead, Tone,
};

type Names = Arc<HashMap<String, String>>;

fn fixed0(x: f64) -> String {
    format!("{}", (x + 0.5).floor() as i64)
}

fn pct_or_dash(r: Option<Rate>) -> impl IntoView {
    match pct(r) {
        Some(p) => view! { {p}<span>"%"</span> }.into_any(),
        None => "—".into_any(),
    }
}

// ── ds components ───────────────────────────────────────────────────────────

#[component]
fn Pips(games: Vec<bool>) -> impl IntoView {
    view! { <span class="ds-pips">{games.into_iter().map(|w| view! { <i class=if w { "w" } else { "l" }></i> }).collect_view()}</span> }
}

#[component]
fn Meter(conf: Option<String>) -> impl IntoView {
    let lv = match conf.as_deref() {
        // i18n-ignore
        Some("high") => 3,
        // i18n-ignore
        Some("medium") => 2,
        // i18n-ignore
        Some("low") => 1,
        _ => 0,
    };
    (lv > 0).then(|| {
        let level = match lv {
            3 => i18n::t("report_export.confidence_high"),
            2 => i18n::t("report_export.confidence_medium"),
            _ => i18n::t("report_export.confidence_low"),
        };
        let title = i18n::t_args("report_export.confidence_title", &[("level", level.as_str())]);
        let caption = i18n::t_args("report_export.confidence_level", &[("level", level.as_str())]);
        view! {
            <span class="ds-meter" title=title>
                // i18n-ignore
                {(1..=3).map(|n| { let on = if lv >= n { "on" } else { "" }; view! { <i class=on></i> } }).collect_view()}
                <em>{caption}</em>
            </span>
        }
    })
}

#[component]
fn EvLine(
    ev: Vec<Evidence>,
    unsupported: bool,
    names: Names,
    map: Option<String>,
) -> impl IntoView {
    if unsupported {
        return Some(
            view! { <div class="ds-ev bad">{i18n::t("report_export.unsupported")}</div> }
                .into_any(),
        );
    }
    let known: Vec<&Evidence> = ev.iter().filter(|e| e.known).take(2).collect();
    let unknown: Vec<&Evidence> = ev.iter().filter(|e| !e.known).collect();
    if known.is_empty() && unknown.is_empty() {
        return None;
    }
    let spans = known
        .into_iter()
        .map(|e| {
            let (label, text) = compact_evidence(e, &names, map.as_deref());
            // i18n-ignore
            view! { <span class=if e.low == Some(true) { "low" } else { "" } title=e.id.clone()>{format!("{label} ")}<b>{text}</b></span> }
        })
        .collect_view();
    let warn = (!unknown.is_empty()).then(|| {
        let ids = unknown
            .iter()
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let n = unknown.len();
        let ns = n.to_string();
        let lbl = i18n::t_plural(
            "scouting.unknown_fact_ids",
            n as i64,
            &[("count", ns.as_str())],
        );
        view! { <span class="bad" title=ids>{lbl}</span> }
    });
    Some(view! { <div class="ds-ev">{spans}{warn}</div> }.into_any())
}

#[component]
fn CallCard(h: HeroCall, tone: Tone, names: Names, map: Option<String>) -> impl IntoView {
    let dim = use_dim();
    let tag = match tone {
        Tone::Ban => {
            let t = match h.phase.as_deref() {
                // i18n-ignore
                Some("mid") => i18n::t("report_export.mid_ban_tag"),
                // i18n-ignore
                Some("first") => i18n::t("report_export.first_ban_tag"),
                _ => i18n::t("report_export.ban_tag"),
            };
            Some(view! { <span class="ds-tag ban">{t}</span> }.into_any())
        }
        Tone::Them => h.player.clone().map(|p| {
            let shown = names.get(&p).cloned().unwrap_or(p);
            view! { <span class="ds-tag them">{shown}</span> }.into_any()
        }),
        _ => None,
    };
    let hero_lbl = h.hero.clone();
    view! {
        <div class="ds-call">
            <Portrait hero=h.hero.clone() size=64 tone=tone />
            <div>
                <div class="ds-call-hd"><strong>{move || dim.with(|d| d.label(&hero_lbl))}</strong>{tag}</div>
                <p>{humanize(&h.why, &names)}</p>
                <EvLine ev=h.evidence.clone() unsupported=h.unsupported names=names.clone() map=map />
            </div>
        </div>
    }
}

#[component]
fn Lane(
    #[prop(into)] title: String,
    kind: &'static str,
    #[prop(into)] empty: String,
    count: usize,
    children: Children,
) -> impl IntoView {
    view! {
        <div class=format!("ds-lane {kind}")>
            <div class="ds-lane-hd">{title}</div>
            {if count > 0 { children().into_any() } else { view! { <div class="ds-lane-empty">{empty}</div> }.into_any() }}
        </div>
    }
}

#[component]
fn Consider(
    points: Vec<Point>,
    names: Names,
    #[prop(optional)] map: Option<String>,
) -> impl IntoView {
    (!points.is_empty()).then(|| {
        view! {
            <div class="ds-consider-wrap">
                <div class="ds-lane-hd">{i18n::t("report_export.consider")}</div>
                <ul class="ds-consider">
                    {points.into_iter().map(|p| view! {
                        <li><span>{humanize(&p.point, &names)}</span><EvLine ev=p.evidence unsupported=p.unsupported names=names.clone() map=map.clone() /></li>
                    }).collect_view()}
                </ul>
            </div>
        }
    })
}

fn none_dash() -> AnyView {
    view! { <span class="ds-none">"—"</span> }.into_any()
}

#[component]
fn Chips(list: Vec<Count>, #[prop(default = Tone::Plain)] tone: Tone) -> impl IntoView {
    let dim = use_dim();
    if list.is_empty() {
        return none_dash();
    }
    list.into_iter()
        .take(6)
        .map(|c| {
            let hero_lbl = c.key.clone();
            view! {
                <span class="ds-chip" title=c.id.clone()><Portrait hero=c.key size=26 tone=tone /><span>{move || dim.with(|d| d.label(&hero_lbl))}</span><b>{format!("{}×", c.count.k)}</b></span>
            }
        })
        .collect_view()
        .into_any()
}

#[component]
fn TextChips(list: Vec<Count>) -> impl IntoView {
    if list.is_empty() {
        return none_dash();
    }
    list.into_iter()
        .map(|c| view! { <span class="ds-chip text"><span>{c.key.clone()}</span><b>{format!("{}×", c.count.k)}</b></span> })
        .collect_view()
        .into_any()
}

#[component]
fn PickChips(list: Vec<HeroRow>, names: Names) -> impl IntoView {
    let dim = use_dim();
    if list.is_empty() {
        return none_dash();
    }
    list.into_iter()
        .map(|h| {
            let mut who: Vec<String> = Vec::new();
            for p in &h.by {
                let n = names.get(p).cloned().unwrap_or_else(|| p.clone());
                if !who.contains(&n) {
                    who.push(n);
                }
            }
            let who_view =
                (!who.is_empty()).then(|| view! { <em>{format!(" {}", who.join(", "))}</em> });
            let hero_lbl = h.hero.clone();
            view! {
                <span class="ds-chip" title=h.id.clone()>
                    <Portrait hero=h.hero size=26 />
                    <span>{move || dim.with(|d| d.label(&hero_lbl))}{who_view}</span>
                    <b>{format!("{}×", h.picks.k)}</b>
                </span>
            }
        })
        .collect_view()
        .into_any()
}

/// Cards of a list of hero calls.
fn calls(tone: Tone, list: &[HeroCall], names: &Names, map: Option<&str>) -> impl IntoView {
    list.iter()
        .map(|h| view! { <CallCard h=h.clone() tone=tone names=names.clone() map=map.map(str::to_string) /> })
        .collect_view()
}

// ── cover and banners ───────────────────────────────────────────────────────

#[component]
fn Cover(r: Signal<Report>, on_patch: Callback<Value>, children: Children) -> impl IntoView {
    let editing = RwSignal::new(false);
    let title = RwSignal::new(String::new());
    let target = RwSignal::new(String::new());
    let start = move || {
        let rep = r.get_untracked();
        title.set(rep.title.clone());
        target.set(rep.target_name.clone().unwrap_or_default());
        editing.set(true);
    };
    let save = move || {
        editing.set(false);
        let rep = r.get_untracked();
        let (t, tg) = (title.get_untracked(), target.get_untracked());
        if !t.trim().is_empty()
            && (t != rep.title || tg != rep.target_name.clone().unwrap_or_default())
        {
            // i18n-ignore
            on_patch.run(serde_json::json!({ "title": t, "target_name": tg }));
        }
    };
    let keys = move |e: ev::KeyboardEvent| match e.key().as_str() {
        // i18n-ignore
        "Enter" => save(),
        // i18n-ignore
        "Escape" => editing.set(false),
        _ => {}
    };
    let facts = move || r.get().snapshot.map(|s| s.facts);
    let bg = move || {
        facts()
            .and_then(|f| {
                f.maps
                    .first()
                    .filter(|m| has_map_art(&m.map))
                    .map(|m| map_art(&m.map))
            })
            .unwrap_or_default()
    };
    let children = children();
    view! {
        <header class="ds-cover" style=bg>
            <div class="ds-kicker">{move || {
                let id_s = r.get().id.to_string();
                i18n::t_args("scouting.dossier_kicker", &[("id", id_s.as_str())])
            }}</div>
            {move || if editing.get() {
                view! {
                    <div class="ds-edit">
                        <input autofocus class="ds-input big" placeholder=i18n::t("admin.teams_name_placeholder") prop:value=move || target.get()
                            on:input=move |e| target.set(event_target_value(&e)) on:keydown=keys />
                        <input class="ds-input" style="flex: 2; min-width: 220px" placeholder=i18n::t("scouting.report_title_placeholder") prop:value=move || title.get()
                            on:input=move |e| title.set(event_target_value(&e)) on:keydown=keys />
                        <button type="button" class="ds-btn primary" on:click=move |_| save()>{i18n::t("common.save")}</button>
                        <button type="button" class="ds-btn" on:click=move |_| editing.set(false)>{i18n::t("scouting.cancel")}</button>
                    </div>
                }.into_any()
            } else {
                let rep = r.get();
                view! {
                    <h1 class="ds-title"><button type="button" class="ds-rename-btn" title=i18n::t("scouting.click_to_rename") on:click=move |_| start()>{rep.target_name.clone().unwrap_or_else(|| i18n::t("report_export.unnamed"))}</button></h1>
                    <div class="ds-subtitle"><button type="button" class="ds-rename-btn" title=i18n::t("scouting.click_to_rename") on:click=move |_| start()>{rep.title.clone()}<span class="edit">{i18n::t("scouting.rename_badge")}</span></button></div>
                }.into_any()
            }}
            {move || {
                let f = facts();
                let o = f.as_ref().map(|f| f.overview.clone());
                let games: Vec<bool> = f.as_ref().map(|f| f.games.iter().map(|g| g.won).collect()).unwrap_or_default();
                let first_pick = f.as_ref().map(|f| f.draft.first_pick);
                let record = match &o {
                    Some(o) => view! { {o.record.k}<span>"–"</span>{o.record.n - o.record.k} }.into_any(),
                    None => "—".into_any(),
                };
                let n_games = o.as_ref().map_or(0, |o| o.games);
                let range = match &o {
                    Some(o) if o.games > 0 => format!("{} → {}", day(o.first_date.as_deref()), day(o.last_date.as_deref())),
                    _ => i18n::t("scouting.add_replays_below"),
                };
                let avg = match &o {
                    Some(o) if o.games > 0 => fmt_len(Some(o.avg_length_s)),
                    _ => "—".to_string(),
                };
                let builds = o.as_ref().map(|o| o.builds.iter().map(i64::to_string).collect::<Vec<_>>().join(", ")).filter(|b| !b.is_empty()).unwrap_or_else(|| "?".to_string());
                let sample = o.as_ref().filter(|o| o.games > 0 && o.games < 5).map(|o| {
                    let gs = o.games.to_string();
                    i18n::t_plural("scouting.small_sample", o.games, &[("count", gs.as_str())])
                });
                let roster: Vec<_> = f.as_ref().map(|f| f.players.iter().filter(|p| p.core).cloned().collect()).unwrap_or_default();
                view! {
                    <div class="ds-statline">
                        <div class="ds-stat big"><span class="ds-label">{i18n::t("report_export.record")}</span><strong>{record}</strong><Pips games=games /></div>
                        <div class="ds-stat"><span class="ds-label">{i18n::t("report_export.games")}</span><strong>{n_games}</strong><small>{range}</small></div>
                        <div class="ds-stat"><span class="ds-label">{i18n::t("report_export.first_pick")}</span><strong>{pct_or_dash(first_pick)}</strong><small>{kn(first_pick)}</small></div>
                        <div class="ds-stat"><span class="ds-label">{i18n::t("report_export.avg")}</span><strong>{avg}</strong><small>{i18n::t_args("scouting.builds_value", &[("builds", builds.as_str())])}</small></div>
                        {sample.map(|s| view! { <div class="ds-sample">{s}</div> })}
                    </div>
                    {(!roster.is_empty()).then(|| view! {
                        <div class="ds-roster">
                            {roster.into_iter().map(|p| view! {
                                <div class="ds-rm">
                                    {p.heroes.first().map(|h| view! { <Portrait hero=h.hero.clone() size=58 /> })}
                                    <div>
                                        <strong>{p.name.clone()}</strong>
                                        <span>{p.roles.first().map(|r| r.key.clone()).unwrap_or_default()}</span>
                                        <em>{p.heroes.iter().take(3).map(|h| h.hero.clone()).collect::<Vec<_>>().join(" · ")}</em>
                                    </div>
                                </div>
                            }).collect_view()}
                        </div>
                    })}
                }
            }}
            {children}
        </header>
    }
}

#[component]
fn Banners(r: Signal<Report>) -> impl IntoView {
    move || {
        let rep = r.get();
        let snap = rep.snapshot.clone();
        let games = snap.as_ref().map_or(0, |s| s.facts.overview.games);
        let excluded = snap.as_ref().map_or(0, |s| s.facts.overview.excluded);
        let ambiguous = snap
            .as_ref()
            .is_some_and(|s| s.detection.ambiguous && s.roster_auto)
            && rep.anchors.is_empty()
            && !rep.games.is_empty();
        view! {
            {ambiguous.then(|| view! {
                <div class="ds-banner">
                    {i18n::t("scouting.ambiguous_before")}<a href="#roster">{i18n::t("scouting.anchor_player")}</a>{i18n::t("scouting.ambiguous_after")}
                </div>
            })}
            {(snap.is_some() && excluded > 0).then(|| {
                let ex_s = excluded.to_string();
                let ex_msg = i18n::t_plural("scouting.replays_excluded", excluded, &[("count", ex_s.as_str())]);
                view! {
                    <div class="ds-banner">
                        {ex_msg}" "<a href="#games">{i18n::t("scouting.pick_side_by_hand")}</a>{i18n::t("scouting.or_adjust_roster")}
                    </div>
                }
            })}
            {(rep.status == storm_web_core::scouting::ReportStatus::Stale).then(|| {
                let old_s = rep.analysis_facts_version.map_or("—".to_string(), |v| v.to_string());
                let cur_s = rep.facts_version.to_string();
                view! {
                    <div class="ds-banner">
                        {i18n::t_args("scouting.stale_banner", &[("old", old_s.as_str()), ("current", cur_s.as_str())])}
                    </div>
                }
            })}
            {(rep.analysis.is_none() && snap.is_some() && games > 0).then(|| view! {
                <div class="ds-banner" style="color: var(--accent-2); border-color: rgba(127,119,221,.35); background: rgba(127,119,221,.06)">
                    {i18n::t("scouting.no_plan_banner_1")}<b>{i18n::t("scouting.copy_pack")}</b>{i18n::t("scouting.no_plan_banner_2")}<b>{i18n::t("scouting.import_analysis")}</b>{i18n::t("scouting.no_plan_banner_3")}
                </div>
            })}
        }
    }
}

// ── sections ────────────────────────────────────────────────────────────────

#[component]
fn Identity(r: Report, facts: Facts, names: Names, num: u32) -> impl IntoView {
    let d = facts.draft.clone();
    let quote = match r.analysis.as_ref().map(|a| a.summary.as_str()).filter(|s| !s.is_empty()) {
        Some(s) => view! { <blockquote class="ds-quote">{humanize(s, &names)}</blockquote> }.into_any(),
        None => view! { <blockquote class="ds-quote muted">{i18n::t("scouting.no_plan_quote")}</blockquote> }.into_any(),
    };
    let tally = r.analysis_tally.clone().map(|t| {
        let cs = t.claims.to_string();
        let us = t.unsupported.to_string();
        let ks = t.unknown_ids.to_string();
        view! { <div class="ds-tally">{i18n::t_args("scouting.tally_line", &[("claims", cs.as_str()), ("unsupported", us.as_str()), ("unknown", ks.as_str())])}</div> }
    });
    let fp_rate = fmt_rate(Some(d.first_pick));
    view! {
        <section class="ds-sec" id="identity">
            <SecHead num=num title=i18n::t("report_export.draft_identity") />
            <div class="ds-identity">
                <div>{quote}{tally}</div>
                <div class="ds-tells">
                    <div class="ds-tell"><span class="ds-label">{i18n::t("report_export.first_ban")}</span><div class="ds-chips"><Chips list=d.bans_first.clone() tone=Tone::Ban /></div></div>
                    <div class="ds-tell"><span class="ds-label">{i18n::t("report_export.mid_ban")}</span><div class="ds-chips"><Chips list=d.bans_mid.clone() tone=Tone::Ban /></div></div>
                    <div class="ds-tell"><span class="ds-label">{i18n::t("report_export.opener")}</span><div class="ds-chips"><Chips list=d.openers.clone() tone=Tone::Them /></div></div>
                    <div class="ds-tell"><span class="ds-label">{i18n::t("scouting.their_last_pick")}</span><div class="ds-chips"><Chips list=d.last_picks.clone() tone=Tone::Them /></div></div>
                    <div class="ds-tell"><span class="ds-label">{i18n::t("report_export.banned_against")}</span><div class="ds-chips"><Chips list=d.bans_against.clone() /></div></div>
                    <div class="ds-tell"><span class="ds-label">{i18n::t_args("scouting.opener_role_label", &[("rate", fp_rate.as_str())])}</span>
                        <div class="ds-chips"><TextChips list=d.opener_roles.clone() /></div></div>
                </div>
            </div>
        </section>
    }
}

#[component]
fn MapChoice(a: Analysis, names: Names, num: u32) -> impl IntoView {
    let map_labels = use_maps();
    let tile = |m: MapCall, kind: &'static str| {
        let map_lbl = m.map.clone();
        // i18n-ignore
        let badge = if kind == "go" {
            i18n::t("report_export.pick_tag")
        } else {
            i18n::t("report_export.avoid_tag")
        };
        view! {
            <a class=format!("ds-mtile {kind}") href=format!("#{}", map_anchor(&m.map)) style=if has_map_art(&m.map) { map_art(&m.map) } else { String::new() }>
                <span class="badge">{badge}</span>
                <strong>{move || map_labels.with(|ml| ml.label(&map_lbl))}</strong>
                <p>{humanize(&m.why, &names)}</p>
                <EvLine ev=m.evidence.clone() unsupported=m.unsupported names=names.clone() map=Some(m.map.clone()) />
            </a>
        }
    };
    let c = a.map_choice;
    view! {
        <section class="ds-sec" id="map-choice">
            <SecHead num=num title=i18n::t("report_export.map_choice") sub=i18n::t("report_export.map_choice_note") />
            <div class="ds-mtiles">
                // i18n-ignore
                {c.pick.into_iter().map(|m| tile(m, "go")).collect_view()}
                // i18n-ignore
                {c.avoid.into_iter().map(|m| tile(m, "no")).collect_view()}
            </div>
        </section>
    }
}

#[component]
fn MapBoard(
    map: String,
    m: Option<MapFacts>,
    plan: Option<MapPlan>,
    facts: Facts,
    names: Names,
    i: usize,
    has_analysis: bool,
) -> impl IntoView {
    let map_labels = use_maps();
    let games: Vec<bool> = facts
        .games
        .iter()
        .filter(|x| x.map == map)
        .map(|x| x.won)
        .collect();
    let rec = match &m {
        Some(m) => view! {
            <span class="rec">{format!("{}–{}", m.record.k, m.record.n - m.record.k)}</span><Pips games=games />
        }
        .into_any(),
        None => view! { <span class="rec none">{i18n::t("report_export.absent_map")}</span> }.into_any(),
    };
    let ci = m.as_ref().and_then(|m| m.wilson).map(|w| {
        view! { <span class="ds-ci">{format!("{} {}–{}%", i18n::t("report_export.interval"), fixed0(w[0]), fixed0(w[1]))}</span> }
    });
    let meter = plan
        .as_ref()
        .map(|p| view! { <Meter conf=p.confidence.clone() /> });
    let overview = plan.as_ref().filter(|p| !p.overview.is_empty()).map(|p| {
        view! {
            <p class="ds-overview">{humanize(&p.overview, &names)}</p>
            <EvLine ev=p.evidence.clone() unsupported=p.unsupported names=names.clone() map=Some(map.clone()) />
        }
    });
    let body = match &plan {
        Some(p) => {
            let bans = calls(Tone::Ban, &p.bans, &names, Some(&map));
            let picks = calls(Tone::Pick, &p.picks, &names, Some(&map));
            let theirs = calls(Tone::Them, &p.their_picks, &names, Some(&map));
            view! {
                <div class="ds-board">
                    // i18n-ignore
                    <Lane title=i18n::t("report_export.we_ban") kind="ban" empty=i18n::t("report_export.no_ban") count=p.bans.len()>{bans}</Lane>
                    // i18n-ignore
                    <Lane title=i18n::t("report_export.we_pick") kind="pick" empty=i18n::t("report_export.no_pick") count=p.picks.len()>{picks}</Lane>
                    // i18n-ignore
                    <Lane title=i18n::t("report_export.likely_pick") kind="them" empty="—" count=p.their_picks.len()>{theirs}</Lane>
                </div>
                <Consider points=p.considerations.clone() names=names.clone() map=map.clone() />
            }
            .into_any()
        }
        None => view! {
            <div class="ds-noplan">
                {if has_analysis { view! { {i18n::t("scouting.no_map_plan_prefix")}<a href="#general">{i18n::t("report_export.any_map")}</a>"." }.into_any() } else { i18n::t("scouting.no_plan_imported").into_any() }}
            </div>
        }
        .into_any(),
    };
    let last = m.map(|m| {
        view! {
            <div class="ds-lasttime">
                <div><span class="ds-label">{i18n::t("report_export.played")}</span><div class="ds-chips"><PickChips list=m.picks.clone() names=names.clone() /></div></div>
                <div><span class="ds-label">{i18n::t("report_export.banned")}</span><div class="ds-chips"><Chips list=m.bans.clone() tone=Tone::Ban /></div></div>
                <div><span class="ds-label">{i18n::t("report_export.banned_against")}</span><div class="ds-chips"><Chips list=m.bans_against.clone() /></div></div>
            </div>
        }
    });
    let map_lbl = map.clone();
    let idx_s = format!("{:02}", i + 1);
    view! {
        <article class="ds-mboard" id=map_anchor(&map)>
            <div class="ds-mboard-hd" style=if has_map_art(&map) { map_art(&map) } else { String::new() }>
                <div>
                    <span class="ds-idx">{i18n::t_args("scouting.map_idx", &[("num", idx_s.as_str())])}</span>
                    <h3>{move || map_labels.with(|ml| ml.label(&map_lbl))}</h3>
                    <div class="ds-mboard-rec">{rec}{ci}</div>
                </div>
                {meter}
            </div>
            {overview}
            {body}
            {last}
        </article>
    }
}

#[component]
fn General(a: Analysis, names: Names, num: u32) -> impl IntoView {
    let g = a.general;
    let bans = calls(Tone::Ban, &g.bans, &names, None);
    let picks = calls(Tone::Pick, &g.picks, &names, None);
    view! {
        <section class="ds-sec" id="general">
            <SecHead num=num title=i18n::t("report_export.any_map") sub=i18n::t("report_export.any_map_note") />
            <div class="ds-board two">
                // i18n-ignore
                <Lane title=i18n::t("report_export.we_ban") kind="ban" empty="—" count=g.bans.len()>{bans}</Lane>
                // i18n-ignore
                <Lane title=i18n::t("report_export.we_pick") kind="pick" empty="—" count=g.picks.len()>{picks}</Lane>
            </div>
            <Consider points=g.considerations.clone() names=names.clone() />
        </section>
    }
}

/// One-line chat habits of an account (compact `PlayerChat`): nothing when the account is not in the corpus.
#[component]
fn ChatLine(toon: String) -> impl IntoView {
    let data = fetch_json(
        move || format!("/api/players/{}/chat", uri_component(&toon)),
        ChatHabits::from_json,
    );
    move || {
        let d = data.get()?.ok()?;
        if !d.enough {
            return None;
        }
        let summary = if d.per_game < 0.5 {
            i18n::t("scouting.chat_quiet")
        } else {
            let pg = to_fixed1(d.per_game);
            let ts = ((d.team_share * 100.0).round() as i64).to_string();
            i18n::t_args(
                "scouting.chat_summary",
                &[("per_game", pg.as_str()), ("pct", ts.as_str())],
            )
        };
        Some(
            view! { <div class="ds-pstats" title=i18n::t("scouting.chat_from_yours_title")>{i18n::t("scouting.chat_prefix")}<b>{summary}</b>{i18n::t("scouting.chat_from_games_suffix")}</div> },
        )
    }
}

#[component]
fn Players(facts: Facts, num: u32) -> impl IntoView {
    let dim = use_dim();
    if facts.players.is_empty() {
        return None;
    }
    Some(view! {
        <section class="ds-sec" id="players">
            <SecHead num=num title=i18n::t("report_export.players") />
            <div class="ds-pcards">
                {facts.players.into_iter().map(|p| {
                    let max = p.heroes.iter().map(|h| h.picks.k).max().unwrap_or(0).max(1);
                    let roles = p.roles.iter().map(|x| x.key.clone()).collect::<Vec<_>>().join(" / ");
                    let sub_suffix = if p.core { String::new() } else { i18n::t("report_export.substitute") };
                    let rec_rate = fmt_rate(Some(p.record));
                    let wins_lbl = i18n::t_args("scouting.wins_rate", &[("rate", rec_rate.as_str())]);
                    let s = p.stats.clone();
                    view! {
                        <div class="ds-pcard">
                            <div class="ds-pcard-hd">
                                {p.heroes.first().map(|h| view! { <Portrait hero=h.hero.clone() size=72 /> })}
                                <div><strong>{p.name.clone()}</strong><span>{format!("{}{}", roles, sub_suffix)}</span><em>{wins_lbl}</em></div>
                            </div>
                            {p.heroes.iter().map(|h| {
                                let hero_lbl = h.hero.clone();
                                let gs = h.picks.k.to_string();
                                // i18n-ignore
                                let ps = pct(Some(h.record)).map_or("null".to_string(), |v| v.to_string());
                                let stat_lbl = i18n::t_args("common.games_short_pct", &[("games", gs.as_str()), ("pct", ps.as_str())]);
                                view! {
                                    <div class="ds-pool-row" title=h.id.clone()>
                                        <Portrait hero=h.hero.clone() size=24 /><span>{move || dim.with(|d| d.label(&hero_lbl))}</span>
                                        <i class="ds-bar"><b style=format!("width: {}%", ((h.picks.k * 100) as f64 / max as f64 + 0.5).floor() as i64)></b></i>
                                        <em>{stat_lbl}</em>
                                    </div>
                                }
                            }).collect_view()}
                            <div class="ds-pstats">
                                {i18n::t("scouting.pstats_kda")}<b>{format!("{}/{}/{}", to_fixed1(s.kills), to_fixed1(s.deaths), to_fixed1(s.assists))}</b>{i18n::t("scouting.pstats_kp")}<b>{format!("{}%", fixed0(s.kill_participation_pct))}</b>{i18n::t("scouting.pstats_dmg")}
                                <b>{fixed0(s.hero_damage_pm)}</b>{i18n::t("scouting.pstats_heal")}<b>{fixed0(s.healing_pm)}</b>{i18n::t("scouting.pstats_dead")}<b>{format!("{}%", to_fixed1(s.time_dead_pct))}</b>
                            </div>
                            <ChatLine toon=p.toon.clone() />
                        </div>
                    }
                }).collect_view()}
            </div>
        </section>
    })
}

#[component]
fn Faced(facts: Facts, num: u32) -> impl IntoView {
    let dim = use_dim();
    let mut list = facts.draft.faced.clone();
    list.sort_by(|x, y| {
        let (px, py) = (
            pct(Some(x.record)).unwrap_or(0),
            pct(Some(y.record)).unwrap_or(0),
        );
        px.cmp(&py).then(y.picks.k.cmp(&x.picks.k))
    });
    if list.is_empty() {
        return None;
    }
    Some(view! {
        <section class="ds-sec" id="faced">
            <SecHead num=num title=i18n::t("report_export.faced")>
                {i18n::t("report_export.faced_note")}" · "<b class="lg-hot">{i18n::t("report_export.green")}</b>{i18n::t("scouting.faced_never_beat")}
            </SecHead>
            <div class="ds-faced">
                {list.into_iter().map(|h| {
                    let p = pct(Some(h.record)).unwrap_or(0);
                    // i18n-ignore
                    let class = format!("ds-fc {}", if p == 0 { "hot" } else if p == 100 { "cold" } else { "" });
                    let hero_lbl = h.hero.clone();
                    view! { <div class=class title=h.id.clone()><Portrait hero=h.hero size=44 /><span>{move || dim.with(|d| d.label(&hero_lbl))}</span><em>{format!("{}/{}", h.record.k, h.record.n)}</em></div> }
                }).collect_view()}
            </div>
        </section>
    })
}

#[component]
fn Flow(facts: Facts, num: u32) -> impl IntoView {
    let fl = facts.flow;
    let tile = |label: String, r: Rate, sub: Option<String>| {
        view! {
            <div class="ds-stat"><span class="ds-label">{label}</span><strong>{pct_or_dash(Some(r))}</strong>
                <small>{format!("{}{}", kn(Some(r)), sub.map(|s| format!(" · {s}")).unwrap_or_default())}</small></div>
        }
    };
    let won = |r: Rate| {
        (r.n > 0).then(|| {
            let k = kn(Some(r));
            i18n::t_args("scouting.won_then", &[("rate", k.as_str())])
        })
    };
    view! {
        <section class="ds-sec" id="flow">
            <SecHead num=num title=i18n::t("scouting.flow_title") sub=i18n::t("scouting.flow_sub") />
            <div class="ds-flow">
                {tile(i18n::t("scouting.first_to_10"), fl.first_to_10, won(fl.first_to_10_record))}
                {tile(i18n::t("scouting.first_fort"), fl.first_fort, won(fl.first_fort_record))}
                {tile(i18n::t("scouting.first_objective"), fl.first_objective, won(fl.first_objective_record))}
                {tile(i18n::t("scouting.comebacks"), fl.comebacks, Some(i18n::t("scouting.comebacks_sub")))}
                {tile(i18n::t("scouting.throws"), fl.throws, Some(i18n::t("scouting.throws_sub")))}
                {fl.level_diff.iter().map(|l| {
                    let ms = l.minute.to_string();
                    let ns = l.n.to_string();
                    let lbl = i18n::t_args("scouting.level_lead_at", &[("min", ms.as_str())]);
                    let gc = i18n::t_plural("common.games_count", l.n, &[("count", ns.as_str())]);
                    view! {
                        <div class="ds-stat"><span class="ds-label">{lbl}</span>
                            <strong>{if l.n > 0 { format!("{}{}", if l.avg >= 0.0 { "+" } else { "" }, to_fixed1(l.avg)) } else { "—".to_string() }}</strong>
                            <small>{gc}</small></div>
                    }
                }).collect_view()}
                {fl.length.iter().filter(|b| b.record.n > 0).map(|b| tile(i18n::t_args("scouting.games_bucket", &[("bucket", b.label.as_str())]), b.record, None)).collect_view()}
            </div>
        </section>
    }
}

// ── replays, roster, import ─────────────────────────────────────────────────

#[component]
fn GameLine(
    g: ScoutGame,
    row: Option<GameRow>,
    names: Names,
    on_side: Callback<(ScoutGame, Option<i64>)>,
    on_delete: Callback<ScoutGame>,
) -> impl IntoView {
    let t = g.target_team;
    let won = match (t, g.winner) {
        (Some(t), Some(w)) => Some(w == t),
        _ => None,
    };
    let side = |s: i64| {
        let is_target = t == Some(s);
        let team = &g.teams[s as usize];
        // pick order read from the replay when the game is analysed, otherwise the lobby order
        let order = row.as_ref().and_then(|r| {
            if is_target {
                Some(&r.picks)
            } else if t.is_some() {
                Some(&r.opp_picks)
            } else {
                None
            }
        });
        let heroes: Vec<(String, String)> = match order {
            Some(o) => o
                .iter()
                .map(|p| {
                    let who = if is_target {
                        names
                            .get(&p.player)
                            .cloned()
                            .unwrap_or_else(|| p.player.clone())
                    } else {
                        p.player.clone()
                    };
                    (p.hero.clone(), who)
                })
                .collect(),
            None => team
                .iter()
                .map(|p| (p.hero.clone(), p.name.clone()))
                .collect(),
        };
        let bans: Vec<String> = match (&row, t) {
            (Some(r), Some(_)) => {
                if is_target {
                    r.bans.clone()
                } else {
                    r.bans_against.clone()
                }
            }
            _ => vec![],
        };
        let label = if is_target {
            i18n::t("scouting.scouted_team")
        } else if t.is_none() {
            // i18n-ignore
            let slot = if s == 0 { "A" } else { "B" };
            i18n::t_args("scouting.team_slot", &[("slot", slot)])
        } else {
            i18n::t("report_export.opponent")
        };
        let g2 = g.clone();
        view! {
            <div class=if is_target { "ds-gl-side target" } else { "ds-gl-side" }>
            <button type="button" class="ds-gl-side-btn" title=i18n::t("scouting.set_scouted_title") on:click=move |_| on_side.run((g2.clone(), Some(s)))>
                <span class="ds-label"><span>{label}</span></span>
                <div class="ds-gl-picks">
                    {heroes.into_iter().map(|(h, who)| view! { <span><Portrait hero=h size=30 /><em>{who}</em></span> }).collect_view()}
                </div>
                {(!bans.is_empty()).then(|| view! {
                    <div class="ds-gl-bans"><span class="ds-label">{i18n::t("report_export.bans")}</span>{bans.into_iter().map(|b| view! { <Portrait hero=b size=22 tone=Tone::Ban /> }).collect_view()}</div>
                })}
            </button>
            </div>
        }
    };
    let first_pick = match row.as_ref().and_then(|r| r.first_pick) {
        Some(true) => format!(" · {}", i18n::t("report_export.theirs_first")),
        Some(false) => format!(" · {}", i18n::t("report_export.opponent_first")),
        None => String::new(),
    };
    let map_labels = use_maps();
    let map_lbl = g.map.clone();
    let (g_auto, g_del) = (g.clone(), g.clone());
    // i18n-ignore
    let manual = g.target_source.as_deref() == Some("manual");
    view! {
        <div class=format!("ds-gl {}", match won { Some(true) => "w", Some(false) => "l", None => "" })>
            <div class="ds-gl-meta">
                <strong>{match won { None => "?".to_string(), Some(true) => i18n::t("report_export.game_win"), Some(false) => i18n::t("report_export.game_loss") }}</strong>
                <span>{move || map_lbl.as_deref().map_or_else(|| "?".to_string(), |m| map_labels.with(|ml| ml.label(m)))}</span>
                <em>{format!("{} · {}{first_pick}", day(g.played_at.as_deref()), fmt_len(g.length_s))}</em>
            </div>
            {side(0)}
            {side(1)}
            <div class="ds-gl-manage">
                {if t.is_some() {
                    let src = g.target_source.clone().unwrap_or_default();
                    view! { <span class="ds-src">{i18n::t_args("scouting.source_by", &[("source", src.as_str())])}</span> }.into_any()
                } else {
                    view! { <span class="ds-src missing">{i18n::t("scouting.team_not_found")}</span> }.into_any()
                }}
                <span style="display: flex; gap: 6px">
                    {manual.then(|| view! { <button type="button" class="ds-btn small" title=i18n::t("scouting.back_to_auto_title") on:click=move |_| on_side.run((g_auto.clone(), None))>{i18n::t("scouting.auto_lower")}</button> })}
                    <button type="button" class="ds-btn small danger" title=i18n::t("scouting.remove_from_report_title") on:click=move |_| on_delete.run(g_del.clone())>{i18n::t("cast.remove_lower")}</button>
                </span>
            </div>
        </div>
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UploadState {
    Waiting,
    Uploading,
    Ok,
    Err,
}

#[component]
fn Games(
    r: Signal<Report>,
    names: Signal<Names>,
    num: Signal<u32>,
    on_changed: Callback<()>,
    flash: Callback<String>,
) -> impl IntoView {
    let queue = RwSignal::new(Vec::<(String, UploadState, String)>::new());
    let over = RwSignal::new(false);
    let input = NodeRef::<html::Input>::new();
    let upload = move |files: Vec<web_sys::File>| {
        let list: Vec<web_sys::File> = files
            .into_iter()
            // i18n-ignore
            .filter(|f| f.name().to_lowercase().ends_with(".stormreplay"))
            .collect();
        if list.is_empty() {
            flash.run(i18n::t("scouting.drop_only_replays"));
            return;
        }
        queue.set(
            list.iter()
                .map(|f| {
                    (
                        f.name(),
                        UploadState::Waiting,
                        i18n::t("scouting.upload_waiting"),
                    )
                })
                .collect(),
        );
        let id = r.get_untracked().id;
        // Uploads keep going if the page is left (or re-rendered) meanwhile: the queue then updates nothing, and the
        // possibly disposed `on_changed` is skipped (`try_run`) instead of panicking.
        spawn_local(async move {
            for (i, f) in list.iter().enumerate() {
                let set = move |st: UploadState, text: String| {
                    let _ = queue.try_update(|q| {
                        if let Some(row) = q.get_mut(i) {
                            row.1 = st;
                            row.2 = text;
                        }
                    });
                };
                set(UploadState::Uploading, String::new());
                let (st, text) = match net::read_file_bytes(f).await {
                    Err(_) => (UploadState::Err, i18n::t("scouting.network_error")),
                    Ok(bytes) => {
                        let fname: String = js_sys_encode(&f.name());
                        match net::write_raw(
                            // i18n-ignore
                            "POST",
                            &format!("/api/scouting/{id}/replays"),
                            None,
                            // i18n-ignore
                            &[("X-Filename", &fname)],
                            Some(bytes),
                            None,
                        )
                        .await
                        {
                            Err(_) => (UploadState::Err, i18n::t("scouting.network_error")),
                            Ok((401, _)) => {
                                (UploadState::Err, i18n::t("scouting.unauthorized_plain"))
                            }
                            Ok((s, body)) if (200..300).contains(&s) => {
                                let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                                // i18n-ignore
                                let status = v.get("status").and_then(Value::as_str);
                                // i18n-ignore
                                let err_cls = v.get("error_class").and_then(Value::as_str);
                                // i18n-ignore
                                let target_team = v.get("target_team").and_then(Value::as_i64);
                                // i18n-ignore
                                let ok = status == Some("added") && target_team.is_some();
                                (
                                    if ok {
                                        UploadState::Ok
                                    } else {
                                        UploadState::Err
                                    },
                                    upload_label(status, err_cls, target_team),
                                )
                            }
                            Ok((s, _)) => {
                                let ss = s.to_string();
                                (
                                    UploadState::Err,
                                    i18n::t_args("scouting.http_plain", &[("status", ss.as_str())]),
                                )
                            }
                        }
                    }
                };
                set(st, text);
                on_changed.try_run(());
            }
        });
    };
    let on_files = move |list: Option<web_sys::FileList>| {
        let files: Vec<web_sys::File> = list
            .map(|l| (0..l.length()).filter_map(|i| l.item(i)).collect())
            .unwrap_or_default();
        upload(files);
    };
    let set_side = Callback::new(move |(g, team): (ScoutGame, Option<i64>)| {
        // i18n-ignore
        if team.is_some() && g.target_team == team && g.target_source.as_deref() == Some("manual") {
            return;
        }
        let id = r.get_untracked().id;
        spawn_local(async move {
            // i18n-ignore
            let body = serde_json::json!({ "target_team": team }).to_string();
            match net::write(
                // i18n-ignore
                "PATCH",
                &format!("/api/scouting/{id}/replays/{}", g.gid),
                Some(body),
                None,
            )
            .await
            {
                Ok((s, _)) if !(200..300).contains(&s) => {
                    let ss = s.to_string();
                    flash.try_run(i18n::t_args(
                        "scouting.http_error_flash",
                        &[("status", ss.as_str())],
                    ));
                }
                Err(_) => {
                    flash.try_run(i18n::t("scouting.network_error_flash"));
                }
                Ok(_) => {}
            }
            on_changed.try_run(());
        });
    });
    let map_labels = use_maps();
    let delete = Callback::new(move |g: ScoutGame| {
        let what = g
            .map
            .as_deref()
            .map(|m| map_labels.with_untracked(|ml| ml.label(m)))
            .unwrap_or_else(|| i18n::t("scouting.this_game"));
        let dt = day(g.played_at.as_deref());
        let prompt = i18n::t_args(
            "scouting.remove_game_confirm",
            &[("what", what.as_str()), ("date", dt.as_str())],
        );
        if !net::confirm(&prompt) {
            return;
        }
        let id = r.get_untracked().id;
        spawn_local(async move {
            match net::write(
                // i18n-ignore
                "DELETE",
                &format!("/api/scouting/{id}/replays/{}", g.gid),
                None,
                None,
            )
            .await
            {
                Ok((s, _)) if !(200..300).contains(&s) => {
                    let ss = s.to_string();
                    flash.try_run(i18n::t_args(
                        "scouting.http_error_flash",
                        &[("status", ss.as_str())],
                    ));
                }
                Err(_) => {
                    flash.try_run(i18n::t("scouting.network_error_flash"));
                }
                Ok(_) => {}
            }
            on_changed.try_run(());
        });
    });
    let cls = |st: UploadState| match st {
        // i18n-ignore
        UploadState::Waiting | UploadState::Uploading => "wait",
        // i18n-ignore
        UploadState::Ok => "ok",
        // i18n-ignore
        UploadState::Err => "ko",
    };
    view! {
        <section class="ds-sec" id="games">
            {move || view! { <SecHead num=num.get() title=i18n::t("cast.replays") sub=i18n::t("scouting.replays_sub") /> }}
            <div class=move || if over.get() { "ds-drop over" } else { "ds-drop" }
                on:click=move |_| { if let Some(i) = input.get() { i.click(); } }
                on:dragover=move |e: ev::DragEvent| { e.prevent_default(); over.set(true); }
                on:dragleave=move |_| over.set(false)
                on:drop=move |e: ev::DragEvent| {
                    e.prevent_default();
                    over.set(false);
                    on_files(e.data_transfer().and_then(|d| d.files()));
                }>
                <b>{i18n::t("scouting.drop_replays_title")}</b>
                {i18n::t("scouting.drop_replays_sub")}
                <input node_ref=input type="file" multiple accept=".StormReplay,.stormreplay" style="display: none"
                    on:click=move |e| e.stop_propagation()
                    on:change=move |e| {
                        let el: web_sys::HtmlInputElement = event_target(&e);
                        on_files(el.files());
                        el.set_value("");
                    } />
            </div>
            {move || { let q = queue.get(); (!q.is_empty()).then(|| view! {
                <div class="ds-queue">{q.into_iter().map(|(n, st, s)| {
                    let c = cls(st);
                    view! { <div><span>{n}</span>
                        {if st == UploadState::Uploading {
                            view! {
                                <span class=c role="status"><crate::loading::ActivityText label=i18n::t("loading.upload") /></span>
                            }.into_any()
                        } else {
                            view! { <span class=c>{s}</span> }.into_any()
                        }}
                    </div> }
                }).collect_view()}</div>
            }) }}
            {move || {
                let rep = r.get();
                let rows: HashMap<i64, GameRow> = rep.snapshot.as_ref().map(|s| s.facts.games.iter().map(|g| (g.gid, g.clone())).collect()).unwrap_or_default();
                let names = names.get();
                (!rep.games.is_empty()).then(|| view! {
                    <div class="ds-glog">
                        {rep.games.iter().map(|g| view! { <GameLine g=g.clone() row=rows.get(&g.gid).cloned() names=names.clone() on_side=set_side on_delete=delete /> }).collect_view()}
                    </div>
                })
            }}
        </section>
    }
}

fn js_sys_encode(s: &str) -> String {
    uri_component(s)
}

#[component]
fn Roster(r: Signal<Report>, num: Signal<u32>, on_patch: Callback<Value>) -> impl IntoView {
    // state initialised once per facts version (the page re-creates this component when it changes)
    let rep = r.get_untracked();
    let snap = rep.snapshot.clone();
    let initial_roster: Vec<String> = snap.as_ref().map(|s| s.roster.clone()).unwrap_or_default();
    let initial_anchors = rep.anchors.clone();
    let roster = RwSignal::new(initial_roster.clone());
    let anchors = RwSignal::new(initial_anchors.clone());
    let candidates: Vec<String> = snap
        .as_ref()
        .map(|s| {
            s.detection
                .candidates
                .iter()
                .map(|c| c.toon.clone())
                .collect()
        })
        .unwrap_or_default();
    let roster_auto = snap.as_ref().is_some_and(|s| s.roster_auto);
    // (toon, name, games, hero) of every account seen, candidates first, then most games, then name
    let mut seen: Vec<(String, String, i64, String)> = Vec::new();
    for g in &rep.games {
        for team in &g.teams {
            for p in team {
                if let Some(e) = seen.iter_mut().find(|e| e.0 == p.toon) {
                    e.2 += 1;
                    e.1 = p.name.clone();
                } else {
                    seen.push((p.toon.clone(), p.name.clone(), 1, p.hero.clone()));
                }
            }
        }
    }
    seen.sort_by(|a, b| {
        let (ca, cb) = (candidates.contains(&a.0), candidates.contains(&b.0));
        cb.cmp(&ca)
            .then(b.2.cmp(&a.2))
            .then(a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    let sorted = |v: &Vec<String>| {
        let mut v = v.clone();
        v.sort();
        v
    };
    let dirty = Signal::derive(move || {
        sorted(&roster.get()) != sorted(&initial_roster)
            || sorted(&anchors.get()) != sorted(&initial_anchors)
    });
    let toggle = |sig: RwSignal<Vec<String>>, t: String| {
        sig.update(|l| {
            if let Some(i) = l.iter().position(|x| *x == t) {
                l.remove(i);
            } else {
                l.push(t);
            }
        })
    };
    let empty = seen.is_empty();
    view! {
        <section class="ds-sec" id="roster">
            {move || view! { <SecHead num=num.get() title=i18n::t("scouting.roster_title") sub=if roster_auto { i18n::t("scouting.roster_auto") } else { i18n::t("scouting.roster_manual") } /> }}
            <div class="ds-roster-hd">
                <span>{i18n::t("scouting.roster_rule")}</span>
                <span class="ds-actions">
                    // i18n-ignore
                    {(!roster_auto).then(|| view! { <button type="button" class="ds-btn" on:click=move |_| on_patch.run(serde_json::json!({ "roster": [] }))>{i18n::t("scouting.back_to_auto")}</button> })}
                    <button type="button" class=move || if dirty.get() { "ds-btn primary" } else { "ds-btn" } aria-disabled=move || (!dirty.get()).to_string()
                        // i18n-ignore
                        on:click=move |_| if dirty.get() { on_patch.run(serde_json::json!({ "roster": roster.get_untracked(), "anchors": anchors.get_untracked() })) }>{i18n::t("scouting.save_roster")}</button>
                </span>
            </div>
            {empty.then(|| view! { <div class="ds-empty">{i18n::t("scouting.add_replays_first")}</div> })}
            <div class="ds-roster-list">
                {seen.into_iter().map(|(toon, name, games, hero)| {
                    let (t1, t2, t3, t4) = (toon.clone(), toon.clone(), toon.clone(), toon.clone());
                    let cand = candidates.contains(&toon);
                    let gs = games.to_string();
                    let gc = i18n::t_plural("common.games_count", games, &[("count", gs.as_str())]);
                    view! {
                        <label class=move || if roster.get().contains(&t1) { "ds-roster-row in" } else { "ds-roster-row" }>
                            <input type="checkbox" title=i18n::t("scouting.in_main_roster") prop:checked=move || roster.get().contains(&t2) on:change=move |_| toggle(roster, t3.clone()) />
                            <Portrait hero=hero size=30 />
                            <strong>{name}</strong>
                            {cand.then(|| view! { <span class="ds-cand">{i18n::t("scouting.candidate")}</span> })}
                            <span class="toon">{toon.clone()}</span>
                            <span class="games">{gc}</span>
                            <span class=move || if anchors.get().contains(&t4) { "ds-btn small on" } else { "ds-btn small" }
                                title=i18n::t("scouting.anchor_title")
                                on:click=move |e: ev::MouseEvent| { e.prevent_default(); toggle(anchors, toon.clone()); }>{i18n::t("scouting.anchor_btn")}</span>
                        </label>
                    }
                }).collect_view()}
            </div>
        </section>
    }
}

#[component]
fn ImportModal(r: Signal<Report>, on_close: Callback<()>, on_done: Callback<()>) -> impl IntoView {
    let text = RwSignal::new(String::new());
    // (succeeded, lines; a line flagged `true` is secondary: warnings and diagnostic detail)
    let result = RwSignal::new(None::<(bool, Vec<(String, bool)>)>);
    let busy = RwSignal::new(false);
    // A4: real <dialog> + showModal() (Esc, focus containment and return, ::backdrop) instead of a
    // plain overlay div. The component only exists in the DOM while import_open is true, so it opens
    // itself as soon as it mounts.
    let dialog_ref = NodeRef::<html::Dialog>::new();
    Effect::new(move |_| {
        if let Some(d) = dialog_ref.get() {
            let _ = d.show_modal();
        }
    });
    let submit = move || {
        let body = text.get_untracked();
        if body.trim().is_empty() {
            return;
        }
        let rep = r.get_untracked();
        let imp_date = day(rep.analysis_imported_at.as_deref());
        let confirm_msg = i18n::t_args(
            "scouting.replace_plan_confirm",
            &[("date", imp_date.as_str())],
        );
        if rep.analysis.is_some() && !net::confirm(&confirm_msg) {
            return;
        }
        busy.set(true);
        spawn_local(async move {
            let res = net::write_raw(
                // i18n-ignore
                "PUT",
                &format!("/api/scouting/{}/analysis", rep.id),
                // i18n-ignore
                Some("text/plain"),
                &[],
                Some(body.into()),
                None,
            )
            .await;
            match res {
                Ok((s, b)) => {
                    let v: Value = serde_json::from_str(&b).unwrap_or(Value::Null);
                    if (200..300).contains(&s) {
                        // i18n-ignore
                        let t = v.get("tally");
                        let n = |k: &str| {
                            t.and_then(|t| t.get(k))
                                .and_then(Value::as_i64)
                                .unwrap_or(0)
                        };
                        // i18n-ignore
                        let cs = n("claims").to_string();
                        // i18n-ignore
                        let us = n("unsupported").to_string();
                        // i18n-ignore
                        let ks = n("unknown_ids").to_string();
                        let mut lines = vec![(
                            i18n::t_args(
                                "scouting.imported_ok",
                                &[
                                    ("claims", cs.as_str()),
                                    ("unsupported", us.as_str()),
                                    ("unknown", ks.as_str()),
                                ],
                            ),
                            false,
                        )];
                        // warnings are `{"code", args…}`
                        lines.extend(
                            v
                                // i18n-ignore
                                .get("warnings")
                                .and_then(Value::as_array)
                                .into_iter()
                                .flatten()
                                .filter_map(warning_text)
                                // i18n-ignore
                                .map(|w| (format!("⚠ {w}"), true)),
                        );
                        let _ = result.try_set(Some((true, lines)));
                        on_done.try_run(());
                    } else {
                        let (why, detail) = if s == 401 {
                            (i18n::t("scouting.unauthorized_plain"), None)
                        } else {
                            error_parts_from_body(s, &b)
                        };
                        let mut lines = vec![(
                            i18n::t_args("scouting.error_flash", &[("error", why.as_str())]),
                            false,
                        )];
                        // the importer's diagnostic (e.g. the serde error): a secondary line, never alone
                        lines.extend(detail.map(|d| (d, true)));
                        lines.push((i18n::t("scouting.nothing_changed"), false));
                        let _ = result.try_set(Some((false, lines)));
                    }
                }
                Err(_) => {
                    let _ = result.try_set(Some((
                        false,
                        vec![(i18n::t("scouting.network_error_flash"), false)],
                    )));
                }
            }
            let _ = busy.try_set(false);
        });
    };
    view! {
        <dialog node_ref=dialog_ref class="ds-modal" on:close=move |_| on_close.run(()) on:click=move |e| {
            let t: web_sys::Element = event_target(&e);
            if dialog_ref.get().is_some_and(|d| t == **d) { on_close.run(()); }
        }>
                <div style="display: flex; align-items: center; margin-bottom: 12px">
                    <h2>{i18n::t("scouting.import_analysis")}</h2>
                    <button type="button" class="ds-btn" style="margin-left: auto" on:click=move |_| on_close.run(())>{i18n::t("scouting.close")}</button>
                </div>
                <div style="display: flex; flex-direction: column; gap: 10px">
                    <span class="muted" style="font-size: 13px">
                        {i18n::t("scouting.import_instructions")}
                        {move || r.get().analysis.is_some().then(|| i18n::t("scouting.import_replace_note"))}
                    </span>
                    <textarea class="ds-input" rows="14" prop:value=move || text.get() on:input=move |e| text.set(event_target_value(&e))
                        // i18n-ignore
                        placeholder=move || format!("```json\n{{ \"format_version\": 2, \"report_id\": {}, ... }}\n```", r.get().id)></textarea>
                    <div style="display: flex; gap: 8px; align-items: center">
                        <input type="file" accept=".json,.txt,.md" style="font-size: 11px; color: var(--muted-2)" on:change=move |e| {
                            let el: web_sys::HtmlInputElement = event_target(&e);
                            if let Some(f) = el.files().and_then(|l| l.item(0)) {
                                spawn_local(async move { if let Ok(t) = net::read_file_text(&f).await { let _ = text.try_set(t); } });
                            }
                        } />
                        <button type="button" class="ds-btn primary" style="margin-left: auto" aria-disabled=move || busy.get().to_string()
                            on:click=move |_| if !busy.get_untracked() { submit() }>{move || busy.get().then(|| view! { <crate::loading::ActivityText label=i18n::t("loading.analysis") /> })}{move || (!busy.get()).then(|| i18n::t("scouting.import_btn"))}</button>
                    </div>
                    {move || result.get().map(|(ok, lines)| lines.into_iter().enumerate().map(|(i, (l, secondary))| {
                        let color = if ok && i == 0 { "color: var(--win)" } else if ok || secondary { "color: var(--muted-2)" } else { "color: var(--loss-soft)" };
                        view! { <div class="res" style=color>{l}</div> }
                    }).collect_view())}
                </div>
        </dialog>
    }
}

// ── page ────────────────────────────────────────────────────────────────────

#[component]
pub fn ScoutingReport() -> impl IntoView {
    let params = use_params_map();
    // i18n-ignore
    let id = Memo::new(move |_| params.read().get("id").unwrap_or_default());
    let bump = RwSignal::new(0u32);
    // reference activation repairs the stored heroes and facts in place
    let data = fetch_reference_json(
        move || {
            bump.track();
            format!("/api/scouting/{}", id.get())
        },
        Report::from_json,
    );
    let refresh = Callback::new(move |()| bump.update(|b| *b += 1));
    let msg = RwSignal::new(None::<(String, bool)>);
    let flash_gen = RwSignal::new(0u32);
    let import_open = RwSignal::new(false);
    let nav = StoredValue::new_local(use_navigate());
    let flash = Callback::new(move |text: String| {
        let bad = text.starts_with('✗');
        let mine = flash_gen
            .try_update(|g| {
                *g = g.wrapping_add(1);
                *g
            })
            .unwrap_or(0);
        let _ = msg.try_set(Some((text, bad)));
        net::after_ms(6000, move || {
            if flash_gen.try_get_untracked() == Some(mine) {
                let _ = msg.try_set(None);
            }
        });
    });
    // the last loaded report for the current `:id`, kept while a refresh is in flight so `<Games>`
    // upload queues and `<ImportModal>` are not unmounted and destroyed on refresh.
    let report = RwSignal::new(None::<Report>);
    Effect::new(move |_| {
        let cur_id = id.get();
        if report.with_untracked(|r| r.as_ref().is_some_and(|rep| rep.id.to_string() != cur_id)) {
            report.set(None);
        }
    });
    Effect::new(move |_| {
        if let Some(Ok(rep)) = data.get() {
            if rep.id.to_string() == id.get_untracked() {
                report.set(Some(rep));
            }
        }
    });
    let loaded = Memo::new(move |_| report.with(Option::is_some));
    let r = Signal::derive(move || report.get().unwrap_or_default());
    // The async actions below may finish after the page was left: their callbacks and stored values are then
    // disposed, and running/reading one panics (aborting the release build). `try_run`/`try_with_value` skip them.
    let patch = Callback::new(move |body: Value| {
        let rid = r.get_untracked().id;
        spawn_local(async move {
            match net::write(
                // i18n-ignore
                "PATCH",
                &format!("/api/scouting/{rid}"),
                Some(body.to_string()),
                None,
            )
            .await
            {
                Ok((401, _)) => {
                    flash.try_run(i18n::t("scouting.unauthorized_flash"));
                }
                Ok((s, _)) if !(200..300).contains(&s) => {
                    let ss = s.to_string();
                    flash.try_run(i18n::t_args(
                        "scouting.http_error_flash",
                        &[("status", ss.as_str())],
                    ));
                }
                Err(_) => {
                    flash.try_run(i18n::t("scouting.network_error_flash"));
                }
                Ok(_) => {}
            }
            refresh.try_run(());
        });
    });
    let copying_pack = RwSignal::new(false);
    let copy_pack = move || {
        if copying_pack.get_untracked() {
            return;
        }
        copying_pack.set(true);
        let rid = r.get_untracked().id;
        spawn_local(async move {
            let text = net::write_raw(
                // i18n-ignore
                "GET",
                &format!("/api/scouting/{rid}/pack.md"),
                None,
                &[],
                None,
                Some(""),
            )
            .await;
            let done = match text {
                Ok((status, t)) if (200..300).contains(&status) => {
                    net::copy_text(&t).await.map(|()| t.encode_utf16().count())
                }
                Ok((status, _)) => {
                    let ss = status.to_string();
                    Err(i18n::t_args(
                        "scouting.http_plain",
                        &[("status", ss.as_str())],
                    ))
                }
                Err(e) => Err(e),
            };
            let _ = copying_pack.try_set(false);
            flash.try_run(match done {
                Ok(n) => {
                    let ks = ((n as f64 / 1000.0 + 0.5).floor() as i64).to_string();
                    i18n::t_args("scouting.pack_copied", &[("k", ks.as_str())])
                }
                Err(_) => i18n::t("scouting.copy_pack_failed"),
            });
        });
    };
    let remove = move || {
        let rep = r.get_untracked();
        let prompt = i18n::t_args(
            "scouting.delete_report_confirm",
            &[("title", rep.title.as_str())],
        );
        if !net::confirm(&prompt) {
            return;
        }
        spawn_local(async move {
            // i18n-ignore
            match net::write("DELETE", &format!("/api/scouting/{}", rep.id), None, None).await {
                Ok((s, _)) if (200..300).contains(&s) => {
                    refresh.try_run(());
                    nav.try_with_value(|n| n("/scouting", Default::default()));
                }
                Ok((s, _)) => {
                    let ss = s.to_string();
                    flash.try_run(i18n::t_args(
                        "scouting.http_error_flash",
                        &[("status", ss.as_str())],
                    ));
                }
                Err(e) => {
                    flash.try_run(i18n::t_args(
                        "scouting.error_flash",
                        &[("error", e.as_str())],
                    ));
                }
            }
        });
    };
    let facts = move || r.get().snapshot.map(|s| s.facts);
    let names = Signal::derive(move || -> Names { Arc::new(pid_names(facts().as_ref())) });
    let has_games = move || facts().is_some_and(|f| f.overview.games > 0);
    let has_choice = move || {
        r.get()
            .analysis
            .is_some_and(|a| a.map_choice.pick.len() + a.map_choice.avoid.len() > 0)
    };
    let has_general = move || {
        r.get().analysis.is_some_and(|a| {
            a.general.bans.len() + a.general.picks.len() + a.general.considerations.len() > 0
        })
    };
    let rows = Memo::new(move |_| {
        let rep = r.get();
        let plans = rep.analysis.map(|a| a.maps).unwrap_or_default();
        maps_with_plans(rep.snapshot.as_ref().map(|s| &s.facts), &plans)
    });
    // numbers of the sections after the analysis ones
    let base = move || {
        if has_games() {
            1 + u32::from(has_choice()) + 1 + u32::from(has_general()) + 3
        } else {
            0
        }
    };
    let games_num = Signal::derive(move || base() + 1);
    let roster_num = Signal::derive(move || base() + 2);
    let facts_version = Memo::new(move |_| r.get().facts_version);
    let exporting = RwSignal::new(false);
    let dim = use_dim();
    let map_labels = use_maps();
    let export_html = move || {
        if exporting.get_untracked() {
            return;
        }
        exporting.set(true);
        let rep = r.get_untracked();
        let info: Vec<crate::export::HeroInfo> = dim.with_untracked(|d| {
            storm_web_core::reportexport::heroes_of(&rep)
                .into_iter()
                .map(|name| crate::export::HeroInfo {
                    icon: d.icon(&name).map(str::to_string),
                    ring: d.ring(Some(&name)),
                    name,
                })
                .collect()
        });
        spawn_local(async move {
            let done = match crate::export::export_report(&rep, &info).await {
                Ok(s) => {
                    let kb_s = (s.bytes as f64 / 1024.0).round().to_string();
                    let p_s = s.portraits.to_string();
                    let h_s = s.heroes.to_string();
                    let m_s = s.maps.to_string();
                    i18n::t_args(
                        "scouting.export_saved",
                        &[
                            ("file", s.file_name.as_str()),
                            ("kb", kb_s.as_str()),
                            ("portraits", p_s.as_str()),
                            ("heroes", h_s.as_str()),
                            ("maps", m_s.as_str()),
                        ],
                    )
                }
                Err(_) => i18n::t("scouting.export_failed_flash"),
            };
            flash.try_run(done);
            let _ = exporting.try_set(false);
        });
    };

    view! {
        {move || match (loaded.get(), data.is_ok()) {
            (false, None) | (false, Some(true)) => view! { <div class="ds-page"><LoadingBlock label=i18n::t("loading.report") shape=Shape::Cards /></div> }.into_any(),
            (false, Some(false)) => view! {
                <div class="ds-page">
                    <div class="ds-empty" style="margin-top: 24px">
                        <h1 class="ds-title" style="cursor: default; font-size: clamp(28px, 5vw, 44px); margin: 0 0 12px">{i18n::t("scouting.report_not_found")}</h1>
                        <Link to="/scouting" class="ds-btn">{i18n::t("scouting.back_to_reports")}</Link>
                    </div>
                </div>
            }.into_any(),
            (true, _) => view! {
                <div class="ds-page">
                    <div class="ds-crumb"><Link to="/scouting">{i18n::t("nav.scouting")}</Link>{move || {
                        let id_s = r.get().id.to_string();
                        i18n::t_args("scouting.crumb_report", &[("id", id_s.as_str())])
                    }}</div>
                    <Cover r=r on_patch=patch>
                        <div class="ds-cover-foot">
                            <span class=move || format!("ds-status {}", r.get().status.class())>{move || r.get().status.label()}</span>
                            <span class="ds-meta">
                                {move || {
                                    let rep = r.get();
                                    let c_d = day(Some(&rep.created_at));
                                    let u_d = day(Some(&rep.updated_at));
                                    let v_s = rep.facts_version.to_string();
                                    let plan_s = rep.analysis_imported_at.as_deref().map(|d| {
                                        let pd = day(Some(d));
                                        let mdl = rep.analysis_model.as_deref().map(|m| format!(" ({m})")).unwrap_or_default();
                                        i18n::t_args("scouting.meta_plan_imported", &[("date", pd.as_str()), ("model", mdl.as_str())])
                                    }).unwrap_or_default();
                                    i18n::t_args(
                                        "scouting.meta_line",
                                        &[
                                            ("created", c_d.as_str()),
                                            ("updated", u_d.as_str()),
                                            ("version", v_s.as_str()),
                                            ("plan", plan_s.as_str()),
                                        ],
                                    )
                                }}
                            </span>
                            <span class="ds-actions">
                                <button type="button" class="ds-btn" title=i18n::t("scouting.copy_pack_title") aria-disabled=move || copying_pack.get().to_string() on:click=move |_| copy_pack()>
                                    {move || copying_pack.get().then(|| view! { <crate::loading::ActivityText label=i18n::t("loading.copy_pack") /> })}
                                    {move || (!copying_pack.get()).then(|| i18n::t("scouting.copy_pack"))}
                                </button>
                                // i18n-ignore
                                <a class="ds-btn" href=move || format!("/api/scouting/{}/pack.md", r.get().id) download>".md"</a>
                                // i18n-ignore
                                <a class="ds-btn" href=move || format!("/api/scouting/{}/pack.xlsx", r.get().id) download>".xlsx"</a>
                                <button type="button" class="ds-btn" on:click=move |_| import_open.set(true)>{i18n::t("scouting.import_analysis")}</button>
                                <button type="button" class="ds-btn primary" aria-disabled=move || exporting.get().to_string() title=i18n::t("scouting.export_html_title") on:click=move |_| export_html()>
                                    {move || exporting.get().then(|| view! { <crate::loading::ActivityText label=i18n::t("loading.html") /> })}
                                    {move || (!exporting.get()).then(|| i18n::t("scouting.export_html"))}
                                </button>
                                <button type="button" class="ds-btn danger" title=i18n::t("scouting.delete_report_title") on:click=move |_| remove()>{i18n::t("common.delete")}</button>
                            </span>
                        </div>
                    </Cover>

                    <nav class="ds-nav">
                        {move || has_games().then(|| view! { <a href="#identity">{i18n::t("scouting.nav_identity")}</a> })}
                        {move || has_choice().then(|| view! { <a href="#map-choice">{i18n::t("report_export.map_choice")}</a> })}
                        {move || rows.get().into_iter().map(|x| view! { <a class="map" href=format!("#{}", map_anchor(&x.map))>{map_labels.with(|ml| ml.label(&x.map))}</a> }).collect_view()}
                        {move || has_general().then(|| view! { <a href="#general">{i18n::t("report_export.any_map")}</a> })}
                        {move || has_games().then(|| view! { <a href="#players">{i18n::t("nav.players")}</a> })}
                        {move || has_games().then(|| view! { <a href="#faced">{i18n::t("scouting.nav_faced")}</a> })}
                        {move || has_games().then(|| view! { <a href="#flow">{i18n::t("scouting.flow_title")}</a> })}
                        <a href="#games">{i18n::t("cast.replays")}</a>
                        <a href="#roster">{i18n::t("scouting.roster_title")}</a>
                    </nav>
                    {move || msg.get().map(|(t, bad)| view! { <div class=if bad { "ds-toast bad" } else { "ds-toast" }>{t}</div> })}
                    <Banners r=r />

                    {move || {
                        let f = facts().filter(|f| f.overview.games > 0)?;
                        let rep = r.get();
                        let names = names.get();
                        let mut n = 0u32;
                        let mut next = || { n += 1; n };
                        let identity = view! { <Identity r=rep.clone() facts=f.clone() names=names.clone() num=next() /> };
                        let choice = if has_choice() { rep.analysis.clone().map(|a| view! { <MapChoice a=a names=names.clone() num=next() /> }) } else { None };
                        let has_analysis = rep.analysis.is_some();
                        let maps_num = next();
                        let boards = rows.get().into_iter().enumerate().map(|(i, x)| view! {
                            <MapBoard map=x.map.clone() m=x.facts.clone() plan=x.plan.clone() facts=f.clone() names=names.clone() i=i has_analysis=has_analysis />
                        }).collect_view();
                        let general = if has_general() { rep.analysis.clone().map(|a| view! { <General a=a names=names.clone() num=next() /> }) } else { None };
                        let players = view! { <Players facts=f.clone() num=next() /> };
                        let faced = view! { <Faced facts=f.clone() num=next() /> };
                        let flow = view! { <Flow facts=f.clone() num=next() /> };
                        Some(view! {
                            {identity}
                            {choice}
                            <section class="ds-sec" id="maps">
                                <SecHead num=maps_num title=i18n::t("report_export.by_map") sub=i18n::t("report_export.by_map_note") />
                                {boards}
                            </section>
                            {general}
                            {players}
                            {faced}
                            {flow}
                        })
                    }}
                    <Games r=r names=names num=games_num on_changed=refresh flash=flash />
                    {move || { facts_version.track(); view! { <Roster r=r num=roster_num on_patch=patch /> } }}
                    {move || import_open.get().then(|| view! { <ImportModal r=r on_close=Callback::new(move |()| import_open.set(false)) on_done=refresh /> })}
                </div>
            }.into_any(),
        }}
    }
}
