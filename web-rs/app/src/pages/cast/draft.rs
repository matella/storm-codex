//! Draft workspace of the control room: Live (operator console of the draft simulator) and Replay (remote control of
//! the draft from a replay). Port of `DraftWorkspace.tsx` and `DraftReplayPanel.tsx`. `series.active` locks the name,
//! player names, score and Bo (the series owns them: edited in the rail).

use crate::loading::{LoadingBlock, Shape};
use leptos::{ev, prelude::*, task::spawn_local, web_sys};
use serde_json::{json, Value};
use storm_web_core::{
    api_error::error_text,
    castctl::{
        current_phase, load_error_line, phase_label, phases_of, seconds_left, side_id, CAST_MAPS,
    },
    heroes::role_label,
    i18n::{self, dim_url, t_key, Key},
    model::{CastSeries, DraftAction, DraftState, Side},
    net,
    scenes::side_of_step,
};

use super::api::{self, Runner};
use crate::{
    layout::LiveBus,
    ui::{fetch_json, use_dim, use_interval, use_maps, Portrait, Tone},
};

const FORMATS: [(&str, Key); 3] = [
    // i18n-ignore
    ("standard", t_key("cast.draft_format_standard")),
    // i18n-ignore
    ("normal", t_key("cast.draft_format_normal")),
    // i18n-ignore
    ("fearless", t_key("cast.draft_format_fearless")),
];
// i18n-ignore
const ALL: &str = "All";

/// Draft state, read again on every `draft.updated`; the last good value stays on screen.
fn use_draft(bus: LiveBus) -> (Memo<bool>, Memo<DraftState>) {
    let data = fetch_json(
        move || {
            bus.draft.get();
            "/api/draft".to_string()
        },
        DraftState::from_json,
    );
    let latest = RwSignal::new(None::<DraftState>);
    Effect::new(move |_| {
        if let Some(Ok(d)) = data.get() {
            if latest.with_untracked(|l| l.as_ref() != Some(&d)) {
                latest.set(Some(d));
            }
        }
    });
    (
        Memo::new(move |_| latest.with(Option::is_some)),
        Memo::new(move |_| latest.get().unwrap_or_default()),
    )
}

/// Draft write: surfaces errors in the control room banner and triggers a state refetch.
fn post(bus: LiveBus, err: RwSignal<Option<String>>, path: &'static str, body: Option<Value>) {
    let _ = err.try_set(None);
    spawn_local(async move {
        if let Err(e) = api::draft_post(path, body).await {
            let _ = err.try_set(Some(e));
        }
        let _ = bus.draft.try_update(|n| *n += 1);
    });
}

#[component]
pub fn DraftWorkspace(s: Memo<CastSeries>, run: Runner) -> impl IntoView {
    let bus = expect_context::<LiveBus>();
    let (ready, d) = use_draft(bus);
    let replay_mode = RwSignal::new(false);
    let locked = Memo::new(move |_| s.with(|x| x.active));
    let series_format = Memo::new(move |_| s.with(|x| x.format.clone()));
    view! {
        <div class="cr-draft">
            <div class="cr-subtabs" role="group" aria-label=i18n::t("cast.draft_mode_aria")>
                <button type="button" aria-pressed=move || (!replay_mode.get()).to_string() class=move || if replay_mode.get() { "" } else { "on" } on:click=move |_| replay_mode.set(false)>{i18n::t("cast.draft_mode_live")}</button>
                <button type="button" aria-pressed=move || replay_mode.get().to_string() class=move || if replay_mode.get() { "on" } else { "" } on:click=move |_| replay_mode.set(true)>{i18n::t("cast.draft_mode_replay")}</button>
            </div>
            {move || if replay_mode.get() {
                view! { <ReplayPanel ready=ready d=d /> }.into_any()
            } else {
                view! { <Console ready=ready d=d locked=locked series_format=series_format err=run.err on_replay=Callback::new(move |()| replay_mode.set(true)) /> }.into_any()
            }}
        </div>
    }
}

// ── live console ───────────────────────────────────────────────────────────────

fn cfg(d: &DraftState) -> Value {
    // i18n-ignore
    json!({
        // i18n-ignore
        "format": d.format, "map": d.map, "first_pick": side_id(d.first_pick),
        // i18n-ignore
        "blue": { "name": d.blue.name, "players": d.blue.players },
        // i18n-ignore
        "red": { "name": d.red.name, "players": d.red.players },
        // i18n-ignore
        "bo": d.bo,
    })
}

#[component]
fn Stepper(v: Signal<u32>, side: &'static str, on: Callback<u32>) -> impl IntoView {
    view! {
        <div class="score">
            <span class=format!("v {side}")>{move || v.get()}</span>
            <div class="stp">
                <button on:click=move |_| on.run(v.get_untracked() + 1) aria-label=i18n::t("cast.increase_aria")>"▲"</button>
                <button on:click=move |_| on.run(v.get_untracked().saturating_sub(1)) aria-label=i18n::t("cast.decrease_aria")>"▼"</button>
            </div>
        </div>
    }
}

#[component]
fn Field(#[prop(into)] label: String, children: Children) -> impl IntoView {
    view! { <div class="fld"><label>{label}</label>{children()}</div> }
}

#[component]
fn TeamColumn(
    d: Memo<DraftState>,
    side: Side,
    locked: Memo<bool>,
    err: RwSignal<Option<String>>,
) -> impl IntoView {
    let bus = expect_context::<LiveBus>();
    let sid = side_id(side);
    let team = move || {
        d.with(|x| {
            if side == Side::Blue {
                x.blue.clone()
            } else {
                x.red.clone()
            }
        })
    };
    let name = RwSignal::new(team().name);
    let players = RwSignal::new(team().players);
    // the server's version wins whenever it changes
    Effect::new(move |_| {
        let t = team();
        if name.get_untracked() != t.name {
            name.set(t.name)
        }
        if players.get_untracked() != t.players {
            players.set(t.players)
        }
    });
    let push = move || {
        // i18n-ignore
        let info = json!({ "name": name.get_untracked(), "players": players.get_untracked() });
        let other = d.with_untracked(|x| {
            let o = if side == Side::Blue { &x.red } else { &x.blue };
            // i18n-ignore
            json!({ "name": o.name, "players": o.players })
        });
        let body = if side == Side::Blue {
            // i18n-ignore
            json!({ "blue": info, "red": other })
        } else {
            // i18n-ignore
            json!({ "blue": other, "red": info })
        };
        post(bus, err, "/teams", Some(body));
    };
    // step indices of this side
    let idx = Memo::new(move |_| {
        d.with(|x| {
            x.steps
                .iter()
                .enumerate()
                .filter(|(_, s)| side_of_step(x, s) == side)
                .map(|(i, s)| (i, s.action))
                .collect::<Vec<_>>()
        })
    });
    let bans = move || {
        idx.get()
            .into_iter()
            .filter(|(_, a)| *a == DraftAction::Ban)
            .map(|(i, _)| i)
            .collect::<Vec<_>>()
    };
    let picks = move || {
        idx.get()
            .into_iter()
            .filter(|(_, a)| *a == DraftAction::Pick)
            .map(|(i, _)| i)
            .collect::<Vec<_>>()
    };
    let dim = use_dim();
    let hero_at = move |i: usize| d.with(|x| x.assignments.get(i).cloned().flatten());
    let cur = move |i: usize| d.with(|x| x.cursor == i);
    let default_name = if side == Side::Blue {
        i18n::t("side.blue")
    } else {
        i18n::t("side.red")
    };
    view! {
        <div class=format!("team {sid}")>
            <div class="ds-label">{if side == Side::Blue { i18n::t("cast.blue_side") } else { i18n::t("cast.red_side") }}</div>
            {move || if locked.get() {
                let n = team().name;
                view! { <div class="tn ro" title=i18n::t("cast.edit_in_rail")>{if n.is_empty() { default_name.clone() } else { n }}</div> }.into_any()
            } else {
                view! { <input class="tn" placeholder=i18n::t("cast.team_name_placeholder") title=i18n::t("cast.team_name_editable") prop:value=move || name.get()
                    on:input=move |e| name.set(event_target_value(&e)) on:blur=move |_| push() /> }.into_any()
            }}
            {move || { let b = bans(); (!b.is_empty()).then(|| view! {
                <div class="bans">
                    {b.into_iter().map(|i| view! {
                        <span class=move || format!("bn {} {}", if hero_at(i).is_some() { "filled" } else { "" }, if cur(i) { "cur" } else { "" })
                            title=move || hero_at(i).map(|h| dim.with(|x| x.label(&h)))>
                            {move || match hero_at(i) { Some(h) => view! { <Portrait hero=h size=36 tone=Tone::Ban /> }.into_any(), None => i18n::t("cast.action_ban_lower").into_any() }}
                        </span>
                    }).collect_view()}
                </div>
            }) }}
            {move || picks().into_iter().enumerate().map(|(k, i)| {
                let num_s = (k + 1).to_string();
                let pl_fallback = i18n::t_args("cast.player_lower_num", &[("num", num_s.as_str())]);
                view! {
                    <div class=move || format!("slot {}", if cur(i) { "cur" } else { "" })>
                        {move || match hero_at(i) {
                            Some(h) => view! { <Portrait hero=h size=46 tone=if side == Side::Blue { Tone::Blue } else { Tone::Red } /> }.into_any(),
                            None => view! { <span class="av none" /> }.into_any(),
                        }}
                        <div class="info">
                            <div class=move || format!("hero {}", if hero_at(i).is_some() { "" } else { "none" })>
                                {move || hero_at(i).map(|h| dim.with(|x| x.label(&h))).unwrap_or_else(|| if cur(i) { i18n::t("cast.picking") } else { "—".to_string() })}
                            </div>
                            {move || if locked.get() {
                                let n = team().players.get(k).cloned().unwrap_or_default();
                                view! { <div class="pl ro" title=i18n::t("cast.edit_in_rail")>{if n.is_empty() { pl_fallback.clone() } else { n }}</div> }.into_any()
                            } else {
                                view! { <input class="pl" placeholder=pl_fallback.clone()
                                    prop:value=move || players.with(|p| p.get(k).cloned().unwrap_or_default())
                                    on:input=move |e| { let v = event_target_value(&e); players.update(|p| { while p.len() <= k { p.push(String::new()) } p[k] = v }); }
                                    on:blur=move |_| push() /> }.into_any()
                            }}
                        </div>
                    </div>
                }
            }).collect_view()}
        </div>
    }
}

/// Operator console of the draft simulator (design "dossier"). Drives the server state (REST); the overlay
/// `/draft/overlay` (OBS) reflects everything live over the WS.
#[component]
fn Console(
    ready: Memo<bool>,
    d: Memo<DraftState>,
    locked: Memo<bool>,
    series_format: Memo<String>,
    err: RwSignal<Option<String>>,
    on_replay: Callback<()>,
) -> impl IntoView {
    let bus = expect_context::<LiveBus>();
    let dim = use_dim();
    let role = RwSignal::new(ALL.to_string());
    let search = RwSignal::new(String::new());
    let pre_ban = RwSignal::new(false); // Pick (assign to the current step) vs Pre-ban (manual availability toggle)

    let heroes = Memo::new(move |_| {
        dim.with(|x| {
            x.names()
                .into_iter()
                .map(|n| {
                    let r = x
                        .get(&n)
                        .and_then(|h| h.role.clone())
                        .filter(|r| !r.is_empty());
                    (n, r)
                })
                .collect::<Vec<_>>()
        })
    });
    // roles in the order the server lists the heroes (the tab order of React)
    let ordered = crate::ui::fetch_reference(|| dim_url("/api/dim/heroes"));
    let maps = use_maps();
    let roles = Memo::new(move |_| {
        let mut all = vec![ALL.to_string()];
        let from_server: Vec<String> = match ordered.get() {
            Some(Ok(Value::Object(m))) => m
                .values()
                // i18n-ignore
                .filter_map(|h| h.get("role").and_then(Value::as_str))
                .filter(|r| !r.is_empty())
                .map(str::to_string)
                .collect(),
            _ => heroes.get().into_iter().filter_map(|(_, r)| r).collect(),
        };
        for r in from_server {
            if !all.contains(&r) {
                all.push(r)
            }
        }
        all
    });
    let used = move |name: &str| {
        d.with(|x| {
            x.assignments.iter().flatten().any(|h| h == name)
                || x.manual_unavailable.iter().any(|h| h == name)
                || x.series_bans.iter().any(|h| h == name)
        })
    };
    let filtered = Memo::new(move |_| {
        let (r, q) = (role.get(), search.get().to_lowercase());
        let mut v: Vec<(String, String)> = dim.with(|d| {
            heroes
                .get()
                .into_iter()
                .filter(|(_, hr)| r == ALL || hr.as_deref() == Some(r.as_str()))
                .filter_map(|(n, _)| {
                    let lbl = d.label(&n);
                    (q.is_empty()
                        || n.to_lowercase().contains(&q)
                        || lbl.to_lowercase().contains(&q))
                    .then_some((n, lbl))
                })
                .collect()
        });
        v.sort_by_key(|(_, l)| l.to_lowercase());
        v.into_iter().map(|(n, _)| n).collect::<Vec<String>>()
    });
    let toggle = move |name: String| {
        let on = !d.with_untracked(|x| x.manual_unavailable.contains(&name));
        post(
            bus,
            err,
            "/unavailable",
            // i18n-ignore
            Some(json!({ "hero": name, "value": on })),
        );
    };
    let on_hero = {
        move |name: String| {
            if pre_ban.get_untracked() {
                toggle(name);
                return;
            }
            if !used(&name) && d.with_untracked(|x| x.cursor < x.steps.len()) {
                // i18n-ignore
                post(bus, err, "/action", Some(json!({ "hero": name })));
            }
        }
    };
    let config = move |f: &dyn Fn(&mut Value)| {
        let mut c = d.with_untracked(cfg);
        f(&mut c);
        post(bus, err, "/config", Some(c));
    };
    let cur_side = move || d.with(|x| x.steps.get(x.cursor).map(|s| side_of_step(x, s)));
    // i18n-ignore
    let phase_class = move || cur_side().map_or("done", side_id);
    let team_name = move |side: Side, fallback: String| {
        d.with(|x| {
            let n = if side == Side::Blue {
                &x.blue.name
            } else {
                &x.red.name
            };
            if n.is_empty() {
                fallback
            } else {
                n.clone()
            }
        })
    };
    let first_pick = move || d.with(|x| x.first_pick);

    move || {
        if !ready.get() {
            return view! { <div class="ds-page"><LoadingBlock label=i18n::t("loading.draft") shape=Shape::Cards /></div> }.into_any();
        }
        view! {
            <div class="draftc ds-page">
                <header class="ds-cover dcover">
                    <div class="ds-kicker">{i18n::t("cast.draft_live_kicker")}</div>
                    <h1 class="ds-title" style="cursor: default; font-size: clamp(40px, 6vw, 76px)">
                        <span class="tb">{move || team_name(Side::Blue, i18n::t("side.blue"))}</span>" "<i>{i18n::t("cast.vs_lower")}</i>" "<span class="tr">{move || team_name(Side::Red, i18n::t("side.red"))}</span>
                    </h1>
                    <div class="ds-subtitle" style="cursor: default">
                        {move || d.with(|x| {
                            let map_lbl = maps.with(|ml| ml.label(&x.map));
                            let fmt_lbl = FORMATS.iter().find(|f| f.0 == x.format).map(|f| i18n::tk(f.1)).unwrap_or_default();
                            let bo_s = x.bo.to_string();
                            let b_s = x.score.0.to_string();
                            let r_s = x.score.1.to_string();
                            i18n::t_args(
                                "cast.draft_subtitle",
                                &[
                                    ("map", map_lbl.as_str()),
                                    ("format", fmt_lbl.as_str()),
                                    ("bo", bo_s.as_str()),
                                    ("blue", b_s.as_str()),
                                    ("red", r_s.as_str()),
                                ],
                            )
                        })}
                    </div>
                    <div class="ds-cover-foot">
                        <button type="button" class="olink linkbtn" on:click=move |_| on_replay.run(())>{i18n::t("cast.draft_from_replay_link")}</button>
                    </div>
                </header>

                <div class="bar">
                    <Field label=i18n::t("cast.format")>
                        <select disabled=move || locked.get() title=move || locked.get().then(|| i18n::t("cast.fixed_by_series"))
                            prop:value=move || if locked.get() { series_format.get() } else { d.with(|x| x.format.clone()) }
                            // i18n-ignore
                            on:change=move |e| { let v = event_target_value(&e); config(&|c| c["format"] = json!(v)) }>
                            {FORMATS.iter().map(|(v, label)| { let (v, label) = (*v, *label); view! { <option value=v selected=move || (if locked.get() { series_format.get() } else { d.with(|x| x.format.clone()) }) == v>{i18n::tk(label)}</option> } }).collect_view()}
                        </select>
                    </Field>
                    <Field label=i18n::t("cast.map_label")>
                        <select prop:value=move || d.with(|x| x.map.clone())
                            // i18n-ignore
                            on:change=move |e| { let v = event_target_value(&e); config(&|c| c["map"] = json!(v)) }>
                            {CAST_MAPS.iter().map(|m| { let m = *m; view! { <option value=m selected=move || d.with(|x| x.map == m)>{move || maps.with(|ml| ml.label(m))}</option> } }).collect_view()}
                        </select>
                    </Field>
                    <Field label=i18n::t("cast.first_pick")>
                        <div class="seg">
                            {[Side::Blue, Side::Red].into_iter().map(|sd| view! {
                                <button class=move || format!("{} {}", if first_pick() == sd { "on" } else { "" }, side_id(sd))
                                    // i18n-ignore
                                    on:click=move |_| config(&|c| c["first_pick"] = json!(side_id(sd)))>{if sd == Side::Blue { i18n::t("side.blue") } else { i18n::t("side.red") }}</button>
                            }).collect_view()}
                        </div>
                    </Field>
                    <Field label=i18n::t("cast.scene_series")>
                        {move || if locked.get() {
                            let bo_s = d.with(|x| x.bo).to_string();
                            view! { <span class="ro" title=i18n::t("cast.edit_in_rail")>{i18n::t_args("cast.bo_n", &[("n", bo_s.as_str())])}</span> }.into_any()
                        } else {
                            view! {
                                <select prop:value=move || d.with(|x| x.bo).to_string()
                                    // i18n-ignore
                                    on:change=move |e| { let v: u32 = event_target_value(&e).parse().unwrap_or(1); config(&|c| c["bo"] = json!(v)) }>
                                    {[1u32, 3, 5, 7].into_iter().map(|b| {
                                        let bs = b.to_string();
                                        let lbl = i18n::t_args("cast.bo_n", &[("n", bs.as_str())]);
                                        view! { <option value=bs selected=move || d.with(|x| x.bo == b)>{lbl}</option> }
                                    }).collect_view()}
                                </select>
                            }.into_any()
                        }}
                    </Field>
                    <Field label=i18n::t("cast.score_label")>
                        {move || if locked.get() {
                            view! {
                                <div class="score" title=i18n::t("cast.edit_in_rail")>
                                    <span class="v blue">{move || d.with(|x| x.score.0)}</span><span class="dash">"–"</span><span class="v red">{move || d.with(|x| x.score.1)}</span>
                                </div>
                            }.into_any()
                        } else {
                            view! {
                                <div class="score">
                                    // i18n-ignore
                                    <Stepper v=Signal::derive(move || d.with(|x| x.score.0)) side="blue" on=Callback::new(move |n| { let r = d.with_untracked(|x| x.score.1); post(bus, err, "/score", Some(json!({ "blue": n, "red": r }))) }) />
                                    <span class="dash">"–"</span>
                                    // i18n-ignore
                                    <Stepper v=Signal::derive(move || d.with(|x| x.score.1)) side="red" on=Callback::new(move |n| { let b = d.with_untracked(|x| x.score.0); post(bus, err, "/score", Some(json!({ "blue": b, "red": n }))) }) />
                                </div>
                            }.into_any()
                        }}
                    </Field>
                    <div class="spacer"></div>
                    <button class="ds-btn" on:click=move |_| post(bus, err, "/series/next", None)>{i18n::t("cast.next_game")}</button>
                    <button class="ds-btn primary" disabled=move || locked.get()
                        title=move || locked.get().then(|| i18n::t("cast.series_managed_in_rail"))
                        on:click=move |_| { if net::confirm(&i18n::t("cast.new_series_confirm")) { post(bus, err, "/series/new", None) } }>{i18n::t("cast.new_series")}</button>
                </div>

                <div class=move || format!("phase {}", phase_class())>
                    {move || {
                        let x = d.get();
                        match x.steps.get(x.cursor).map(|st| (side_of_step(&x, st), st.action)) {
                            Some((sd, action)) => {
                                let cur_s = (x.cursor + 1).to_string();
                                let tot_s = x.steps.len().to_string();
                                let step_lbl = i18n::t_args("cast.step_of", &[("current", cur_s.as_str()), ("total", tot_s.as_str())]);
                                view! {
                                    <span class=format!("dot {}", side_id(sd))></span>
                                    <span class="who">{if sd == Side::Blue { x.blue.name.clone() } else { x.red.name.clone() }}</span>
                                    <span class=format!("ds-tag {}", if action == DraftAction::Ban { "loss" } else { "win" })>{if action == DraftAction::Ban { i18n::t("cast.action_ban") } else { i18n::t("cast.action_pick") }}</span>
                                    <span class="step">{step_lbl}</span>
                                    <span class="prog"><span style=format!("width: {}%", x.cursor as f64 / (x.steps.len().max(1)) as f64 * 100.0)></span></span>
                                }.into_any()
                            }
                            None => {
                                let c = x.steps.len();
                                let cs = c.to_string();
                                let steps_lbl = i18n::t_plural("cast.draft_steps", c as i64, &[("count", cs.as_str())]);
                                view! {
                                    <span class="dot done"></span><span class="who">{i18n::t("cast.draft_complete")}</span><span class="step">{steps_lbl}</span>
                                }.into_any()
                            }
                        }
                    }}
                    <span class="acts">
                        <button class="ds-btn" on:click=move |_| post(bus, err, "/undo", None)>{i18n::t("cast.undo")}</button>
                        <button class="ds-btn" on:click=move |_| post(bus, err, "/reset", None)>{i18n::t("cast.reset_icon")}</button>
                    </span>
                </div>

                <div class="series">
                    <div class="lab">
                        {move || {
                            let cs = d.with(|x| x.manual_unavailable.len()).to_string();
                            i18n::t_args("cast.manual_prebans", &[("count", cs.as_str())])
                        }}
                        <span>{i18n::t("cast.preban_hint_before")}<b>{i18n::t("cast.preban_label")}</b>{i18n::t("cast.preban_hint_after")}</span>
                    </div>
                    <div class="pool">
                        {move || d.with(|x| x.manual_unavailable.is_empty()).then(|| view! { <span class="none">{i18n::t("cast.none")}</span> })}
                        {move || d.with(|x| x.manual_unavailable.clone()).into_iter().map(|h| {
                            let h_lbl = dim.with(|d| d.label(&h));
                            let (h2, title) = (h.clone(), i18n::t_args("cast.remove_hero", &[("hero", h_lbl.as_str())]));
                            // i18n-ignore
                            view! { <button class="si rm" title=title on:click=move |_| post(bus, err, "/unavailable", Some(json!({ "hero": h2, "value": false })))><Portrait hero=h size=30 tone=Tone::Ban /></button> }
                        }).collect_view()}
                    </div>
                </div>

                // i18n-ignore
                {move || (d.with(|x| x.format == "fearless" && !x.series_bans.is_empty())).then(|| view! {
                    <div class="series">
                        <div class="lab">{move || {
                            let cs = d.with(|x| x.series_bans.len()).to_string();
                            i18n::t_args("cast.series_bans_fearless", &[("count", cs.as_str())])
                        }}</div>
                        <div class="pool">{move || d.with(|x| x.series_bans.clone()).into_iter().map(|h| { let t = dim.with(|d| d.label(&h)); view! { <span class="si" title=t><Portrait hero=h size=30 tone=Tone::Ban /></span> } }).collect_view()}</div>
                    </div>
                })}

                <div class="body">
                    <TeamColumn d=d side=Side::Blue locked=locked err=err />
                    <div class="picker">
                        <div class="ptop">
                            <input type="text" placeholder=i18n::t("cast.search_hero") prop:value=move || search.get() on:input=move |e| search.set(event_target_value(&e)) />
                            <div class="seg" title=i18n::t("cast.picker_mode_title")>
                                <button class=move || if pre_ban.get() { "" } else { "on" } on:click=move |_| pre_ban.set(false)>{i18n::t("cast.action_pick")}</button>
                                <button class=move || if pre_ban.get() { "on red" } else { "" } on:click=move |_| pre_ban.set(true)>{i18n::t("cast.preban_label")}</button>
                            </div>
                        </div>
                        <div class="tabs">
                            {move || roles.get().into_iter().map(|r| {
                                let (r1, r2) = (r.clone(), r.clone());
                                let lbl = if r == ALL { i18n::t("cast.role_all") } else { role_label(&r) };
                                view! { <button class=move || if role.get() == r1 { "on" } else { "" } on:click=move |_| role.set(r2.clone())>{lbl}</button> }
                            }).collect_view()}
                        </div>
                        <div class="grid">
                            <For each=move || filtered.get() key=|n| n.clone() children=move |name| {
                                let n1 = name.clone();
                                let pre_banned = {
                                    let name = name.clone();
                                    Memo::new(move |_| {
                                        pre_ban.get()
                                            && d.with(|x| x.manual_unavailable.contains(&name))
                                    })
                                };
                                let is_used = { let name = name.clone(); move || used(&name) };
                                let (c1, c2) = (is_used.clone(), is_used);
                                let (n2, n3, n_nm) = (name.clone(), name.clone(), name.clone());
                                view! {
                                    <button class=move || format!("hx {} {}", if c1() { "out" } else { "" }, if pre_banned.get() { "banned" } else { "" })
                                        disabled=move || !pre_ban.get() && c2()
                                        title=move || dim.with(|x| x.label(&n1))
                                        on:click=move |_| on_hero(n2.clone())
                                        on:contextmenu=move |e: ev::MouseEvent| { e.prevent_default(); toggle(n3.clone()) }>
                                        {let name = name.clone(); move || view! { <Portrait hero=name.clone() size=46 tone=if pre_banned.get() { Tone::Ban } else { Tone::Plain } /> }}
                                        <span class="nm">{move || dim.with(|x| x.label(&n_nm))}</span>
                                    </button>
                                }
                            } />
                        </div>
                        <p class="hint"><b>{i18n::t("cast.action_pick")}</b>{i18n::t("cast.picker_hint_pick")}<b>{i18n::t("cast.preban_label")}</b>{i18n::t("cast.picker_hint_preban")}</p>
                    </div>
                    <TeamColumn d=d side=Side::Red locked=locked err=err />
                </div>
            </div>
        }.into_any()
    }
}

// ── replay mode ────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Default, PartialEq)]
struct LoadedGame {
    source: String,
    map: String,
}

impl LoadedGame {
    fn from_json(v: &Value) -> LoadedGame {
        LoadedGame {
            source: v
                // i18n-ignore
                .get("source")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_default(),
            map: v
                // i18n-ignore
                .get("map")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct ReplayState {
    queue: Vec<LoadedGame>,
    current: Option<usize>,
    fearless: bool,
    playing: bool,
    interval_ms: f64,
    next_at_ms: Option<f64>,
}

impl ReplayState {
    fn from_json(v: &Value) -> ReplayState {
        ReplayState {
            queue: v
                // i18n-ignore
                .get("queue")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().map(LoadedGame::from_json).collect())
                .unwrap_or_default(),
            current: v
                // i18n-ignore
                .get("current")
                .and_then(Value::as_u64)
                .map(|n| n as usize),
            fearless: v
                // i18n-ignore
                .get("fearless")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            playing: v
                // i18n-ignore
                .get("playing")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            interval_ms: v
                // i18n-ignore
                .get("interval_ms")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            // i18n-ignore
            next_at_ms: v.get("next_at_ms").and_then(Value::as_f64),
        }
    }
}

fn progress(d: &DraftState) -> String {
    let phases = phases_of(&d.steps);
    match current_phase(&phases, d.cursor) {
        None => format!("{} / {}", phases.len(), phases.len()),
        Some(c) => format!("{c} / {}", phases.len()),
    }
}

/// Remote control of the draft from a replay: loads Custom replays, prepares their hidden draft, then reveals it phase
/// by phase (manual or auto). The public sees the OBS overlay `/draft/overlay`.
#[component]
fn ReplayPanel(ready: Memo<bool>, d: Memo<DraftState>) -> impl IntoView {
    let bus = expect_context::<LiveBus>();
    let dim = use_dim();
    let map_labels = use_maps();
    let data = fetch_json(
        move || {
            bus.draft.get();
            "/api/draft/replay".to_string()
        },
        ReplayState::from_json,
    );
    let latest = RwSignal::new(None::<ReplayState>);
    Effect::new(move |_| {
        if let Some(Ok(r)) = data.get() {
            if latest.with_untracked(|l| l.as_ref() != Some(&r)) {
                latest.set(Some(r));
            }
        }
    });
    let rs = Memo::new(move |_| latest.get().unwrap_or_default());
    let err = RwSignal::new(None::<String>);
    let busy = RwSignal::new(false);
    let secs_text = RwSignal::new("30".to_string());
    let now = RwSignal::new(net::now_ms() as f64);
    use_interval(500, move || now.set(net::now_ms() as f64));
    Effect::new(move |prev: Option<f64>| {
        let ms = rs.with(|r| r.interval_ms);
        if prev != Some(ms) && ms > 0.0 {
            secs_text.set(((ms / 1000.0).round() as i64).to_string());
        }
        ms
    });

    let run =
        move |f: std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>>>>| {
            err.set(None);
            spawn_local(async move {
                if let Err(e) = f.await {
                    let _ = err.try_set(Some(error_text(&e, &[])));
                }
                let _ = bus.draft.try_update(|n| *n += 1);
            });
        };
    let call = move |path: &'static str, body: Option<Value>| {
        run(Box::pin(async move {
            api::draft_post(&format!("/replay{path}"), body).await
        }))
    };

    let upload = move |files: Vec<web_sys::File>| {
        busy.set(true);
        err.set(None);
        spawn_local(async move {
            for f in files {
                if let Err(e) = api::draft_replay_load(&f).await {
                    let _ = err.try_set(Some(load_error_line(&f.name(), &e)));
                }
            }
            let _ = busy.try_set(false);
            let _ = bus.draft.try_update(|n| *n += 1);
        });
    };
    let files_of = |l: Option<web_sys::FileList>| -> Vec<web_sys::File> {
        l.map(|l| (0..l.length()).filter_map(|i| l.get(i)).collect())
            .unwrap_or_default()
    };

    let cur = move || rs.with(|r| r.current);
    let is_ready = move || ready.get() && cur().is_some();
    let complete = move || ready.get() && d.with(|x| x.cursor >= x.steps.len());
    let playing = move || rs.with(|r| r.playing);

    // shortcuts: Space = Next, Backspace = Back (outside input fields). Removed with the panel: a window listener
    // outlives its component, and reading the panel's disposed signals from a later key press would panic.
    let keys = window_event_listener(ev::keydown, move |e: ev::KeyboardEvent| {
        use leptos::wasm_bindgen::JsCast;
        if let Some(t) = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
        {
            // i18n-ignore
            if matches!(t.tag_name().as_str(), "INPUT" | "SELECT" | "TEXTAREA") {
                return;
            }
        }
        if !is_ready() {
            return;
        }
        match e.code().as_str() {
            // i18n-ignore
            "Space" => {
                e.prevent_default();
                if !complete() {
                    call("/next", None)
                }
            }
            // i18n-ignore
            "Backspace" => {
                e.prevent_default();
                call("/back", None)
            }
            _ => {}
        }
    });
    on_cleanup(move || keys.remove());

    let file_input = NodeRef::<leptos::html::Input>::new();
    view! {
        <div class="drp ds-page">
            <header class="ds-cover">
                <div class="ds-kicker">{i18n::t("cast.replay_kicker")}</div>
                <h1 class="ds-title" style="cursor: default; font-size: clamp(34px, 5vw, 60px)">{i18n::t("cast.draft_from_replay_title")}</h1>
                <div class="ds-subtitle" style="cursor: default">
                    {i18n::t("cast.draft_from_replay_sub")}{" "}
                    // i18n-ignore
                    <a href=storm_web_core::route::app_href("/draft/overlay") target="_blank" rel="noopener noreferrer" class="olink">"/draft/overlay ↗"</a>
                </div>
            </header>

            {move || err.get().map(|e| view! { <div class="err">{e}</div> })}

            <div class="grid2">
                <section class="card">
                    <div class="lab">{i18n::t("cast.replays_custom_only")}</div>
                    <div class="drop" on:dragover=move |e: ev::DragEvent| e.prevent_default()
                        on:drop=move |e: ev::DragEvent| { e.prevent_default(); let f = files_of(e.data_transfer().and_then(|t| t.files())); if !f.is_empty() { upload(f) } }
                        on:click=move |_| if let Some(i) = file_input.get() { i.click() }>
                        <b>{move || if busy.get() { i18n::t("cast.reading_lower") } else { i18n::t("cast.drop_replays_draft") }}</b>
                        <small>{i18n::t("cast.drop_replays_draft_sub")}</small>
                        <input node_ref=file_input type="file" accept=".StormReplay" multiple hidden
                            on:change=move |e| { let i = event_target::<web_sys::HtmlInputElement>(&e); let f = files_of(i.files()); i.set_value(""); if !f.is_empty() { upload(f) } } />
                    </div>
                </section>

                <section class="card">
                    <div class="lab">{move || {
                        let cs = rs.with(|r| r.queue.len()).to_string();
                        i18n::t_args("cast.queue_series", &[("count", cs.as_str())])
                    }}</div>
                    {move || rs.with(|r| r.queue.is_empty()).then(|| view! { <div class="hint">{i18n::t("cast.no_replay_loaded")}</div> })}
                    {move || {
                        let r = rs.get();
                        let n = r.queue.len();
                        r.queue.into_iter().enumerate().map(|(i, g)| {
                            let is_cur = r.current == Some(i);
                            let prog = if is_cur {
                                let p = progress(&d.get());
                                i18n::t_args("cast.phase_progress", &[("progress", p.as_str())])
                            } else {
                                String::new()
                            };
                            view! {
                                <div class=format!("q {}", if is_cur { "cur" } else { "" })>
                                    // i18n-ignore
                                    <button class="n" title=i18n::t("cast.prepare_game_title") on:click=move |_| call("/select", Some(json!({ "index": i })))>{i + 1}</button>
                                    <div class="t"><b>{if g.map.is_empty() { "—".to_string() } else { map_labels.with(|ml| ml.label(&g.map)) }}</b><span>{format!("{}{prog}", g.source)}</span></div>
                                    // i18n-ignore
                                    <button class="x" disabled=i == 0 title=i18n::t("cast.move_up") on:click=move |_| call("/queue/move", Some(json!({ "from": i, "to": i.saturating_sub(1) })))>"↑"</button>
                                    // i18n-ignore
                                    <button class="x" disabled=i + 1 == n title=i18n::t("cast.move_down") on:click=move |_| call("/queue/move", Some(json!({ "from": i, "to": i + 1 })))>"↓"</button>
                                    <button class="x" title=i18n::t("cast.remove_lower") on:click=move |_| run(Box::pin(api::draft_replay_remove(i)))>"✕"</button>
                                </div>
                            }
                        }).collect_view()
                    }}
                    <label class="tog">
                        // i18n-ignore
                        <input type="checkbox" prop:checked=move || rs.with(|r| r.fearless) on:change=move |e| call("/fearless", Some(json!({ "value": event_target_checked(&e) }))) />
                        {i18n::t("cast.fearless_toggle")}
                        {move || {
                            let n = d.with(|x| x.series_bans.len());
                            (ready.get() && n > 0).then(|| {
                                let ns = n.to_string();
                                view! { <span class="hint">{i18n::t_plural("cast.fearless_heroes", n as i64, &[("count", ns.as_str())])}</span> }
                            })
                        }}
                    </label>
                </section>
            </div>

            {move || is_ready().then(|| {
                let x = d.get();
                let phases = phases_of(&x.steps);
                let cur_ph = current_phase(&phases, x.cursor);
                let cols = format!("grid-template-columns: repeat({}, minmax(0, 1fr))", phases.len());
                let ph_s = phases.len().to_string();
                let title = i18n::t_plural("cast.draft_phases", phases.len() as i64, &[("count", ph_s.as_str())]);
                view! {
                    <section class="card">
                        <div class="lab">{title}</div>
                        <div class="rail" style=cols>
                            {phases.iter().enumerate().map(|(i, p)| {
                                let side = x.steps.get(p.start).map(|st| side_of_step(&x, st)).unwrap_or_default();
                                let done = x.cursor >= p.start + p.len;
                                let heroes: Vec<Option<String>> = x.assignments.iter().skip(p.start).take(p.len).cloned().collect();
                                view! {
                                    <div class=format!("ph {} {} {}", side_id(side), if done { "done" } else { "" }, if cur_ph == Some(i) { "cur" } else { "" })>
                                        <b>{format!("{} · {}", i + 1, phase_label(p))}</b>
                                        {if done {
                                            heroes.into_iter().map(|h| view! { <span class="hh">{h.map(|k| dim.with(|x| x.label(&k))).unwrap_or_else(|| i18n::t("cast.no_ban"))}</span> }).collect_view().into_any()
                                        } else {
                                            view! { <span class="hh hid">"••••"</span> }.into_any()
                                        }}
                                    </div>
                                }
                            }).collect_view()}
                        </div>
                    </section>
                }
            })}

            <section class="card ctl">
                <button class="ds-btn" disabled=move || !is_ready() || d.with(|x| x.cursor == 0) on:click=move |_| call("/back", None)>{i18n::t("cast.back_btn")}<kbd>"⌫"</kbd></button>
                <button class="ds-btn primary big" disabled=move || !is_ready() || complete() on:click=move |_| call("/next", None)>{i18n::t("cast.next_btn")}<kbd>{i18n::t("cast.key_space")}</kbd></button>
                <button class="ds-btn" disabled=move || !is_ready() on:click=move |_| call("/reset", None)>{i18n::t("cast.reset_icon")}</button>
                <span class="sep"></span>
                {move || if playing() {
                    // i18n-ignore
                    view! { <button class="ds-btn big" on:click=move |_| call("/play", Some(json!({ "playing": false })))>{i18n::t("cast.pause_btn")}</button> }.into_any()
                } else {
                    view! { <button class="ds-btn big go" disabled=move || !is_ready() || complete()
                        on:click=move |_| {
                            let secs = secs_text.get_untracked().trim().parse::<i64>().unwrap_or(30).clamp(1, 3600);
                            secs_text.set(secs.to_string());
                            // i18n-ignore
                            call("/play", Some(json!({ "playing": true, "interval_ms": secs * 1000 })));
                        }>{i18n::t("cast.auto_btn")}</button> }.into_any()
                }}
                <span class="hint">{i18n::t("cast.every_lower")}</span>
                <input class="dur" type="number" min="1" max="3600" prop:value=move || secs_text.get() disabled=playing
                    on:input=move |e| secs_text.set(event_target_value(&e))
                    on:blur=move |_| {
                        let raw = secs_text.get_untracked();
                        let secs = raw.trim().parse::<i64>().unwrap_or(30).clamp(1, 3600);
                        secs_text.set(secs.to_string());
                    } />
                <span class="hint">{i18n::t("cast.sec_per_phase")}</span>
                {move || playing().then(|| {
                    let s_left = seconds_left(rs.with(|r| r.next_at_ms), now.get()).to_string();
                    view! { <span class="cd">{i18n::t_args("cast.next_phase_in", &[("seconds", s_left.as_str())])}</span> }
                })}
                {move || (is_ready() && complete()).then(|| view! { <span class="cd done">{i18n::t("cast.draft_complete_lower")}</span> })}
            </section>
        </div>
    }
}
