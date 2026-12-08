//! Workspaces of the Series and Lineups scenes. Port of `SeriesWorkspace.tsx` and `LineupsWorkspace.tsx`.

use leptos::{prelude::*, task::spawn_local};
use serde_json::{json, Value};
use storm_web_core::{
    api_error::error_text,
    castctl::{
        interval_seconds, mode_a_hint, replay_note, slide_label, INTERVAL_MAX, INTERVAL_MIN,
        SLIDE_NAMES,
    },
    i18n::{self, t_key, Key},
    logic::{display_name, shown_game, slide_count, slide_index, slide_tick},
    model::{CastLineup, CastSeries, HeroCount, LineupMode, Side},
    net,
    scenes::{effective_lineup_mode, lineup_query, series_player_heroes, Mode},
};

use super::{
    api::{self, Runner},
    HeroPortrait,
};
use crate::ui::{use_dim, use_interval, use_maps};

#[component]
fn GameRow(n: u32, s: Memo<CastSeries>, run: Runner) -> impl IntoView {
    let map_labels = use_maps();
    let busy = RwSignal::new(false);
    let swap = RwSignal::new(false);
    let note = RwSignal::new(None::<String>);
    let game = move || s.with(|x| x.games.iter().find(|g| g.number == n).cloned());
    let load = move |file: leptos::web_sys::File| {
        busy.set(true);
        note.set(None);
        let sw = swap.get_untracked();
        spawn_local(async move {
            let res = run
                .exec(async {
                    api::game_replay(n, &file, sw)
                        .await
                        .map_err(|e| error_text(&e, &[]))
                })
                .await;
            let _ = note.try_set(res.and_then(|v| {
                // i18n-ignore
                replay_note(v.get("forced_against_evidence").and_then(Value::as_bool) == Some(true))
            }));
            let _ = busy.try_set(false);
            let _ = swap.try_set(false); // "Swap sides" is for ONE upload: unticked after each attempt
        });
    };
    let line = move || {
        let Some(g) = game() else {
            return String::new();
        };
        match (&g.summary, g.winner) {
            (Some(sm), _) => {
                let winner = if sm.winner == Side::Blue {
                    i18n::t("match.chat_side_blue_lower")
                } else {
                    i18n::t("match.chat_side_red_lower")
                };
                let b_s = sm.takedowns.0.to_string();
                let r_s = sm.takedowns.1.to_string();
                let dur = storm_web_core::scenes::fmt_clock(sm.duration_secs);
                i18n::t_args(
                    "cast.replay_loaded_line",
                    &[
                        ("winner", winner.as_str()),
                        ("blue", b_s.as_str()),
                        ("red", r_s.as_str()),
                        ("dur", dur.as_str()),
                    ],
                )
            }
            (None, Some(w)) => {
                let winner = if w == Side::Blue {
                    i18n::t("match.chat_side_blue_lower")
                } else {
                    i18n::t("match.chat_side_red_lower")
                };
                i18n::t_args("cast.won_no_replay", &[("winner", winner.as_str())])
            }
            (None, None) => i18n::t("cast.no_replay"),
        }
    };
    let has_summary = move || game().is_some_and(|g| g.summary.is_some());
    let num_s = n.to_string();
    let game_lbl = i18n::t_args("cast.game_title", &[("num", num_s.as_str())]);
    let swap_aria = i18n::t_args("cast.game_swap_aria", &[("num", num_s.as_str())]);
    let file_aria = i18n::t_args("cast.game_replay_file_aria", &[("num", num_s.as_str())]);
    view! {
        <div class="cr-game">
            <b>{game_lbl}</b>" "<span>{move || game().map(|g| map_labels.with(|ml| ml.label(&g.map))).unwrap_or_default()}</span>" "
            <span class="cr-note">{line}</span>
            <label class="cr-note" title=i18n::t("cast.swap_sides_title")>
                <input type="checkbox" prop:checked=move || swap.get() aria-label=swap_aria
                    on:change=move |e| swap.set(event_target_checked(&e)) />{i18n::t("cast.swap_sides")}
            </label>
            <label class="ds-btn small">
                {move || if busy.get() { i18n::t("cast.decoding") } else if has_summary() { i18n::t("cast.replace_replay") } else { i18n::t("cast.load_replay") }}
                <input type="file" accept=".StormReplay" hidden disabled=move || busy.get() aria-label=file_aria
                    on:change=move |e| {
                        let input = event_target::<leptos::web_sys::HtmlInputElement>(&e);
                        let f = input.files().and_then(|l| l.get(0));
                        input.set_value("");
                        if let Some(f) = f { load(f) }
                    } />
            </label>
            {move || note.get().map(|t| view! { <div class="cr-note cr-warn" role="status">{t}</div> })}
        </div>
    }
}

/// Series scene: game whose data is shown, current slide (‹ k / n ›), auto/manual scrolling, replays.
#[component]
pub fn SeriesWorkspace(s: Memo<CastSeries>, run: Runner) -> impl IntoView {
    let map_labels = use_maps();
    // tick of the auto rotation, computed from the server anchor: OBS and the preview share the same slide
    let now = RwSignal::new(net::now_ms());
    use_interval(250, move || now.set(net::now_ms()));
    let tick = Memo::new(move |_| slide_tick(&s.get(), now.get()));
    let idx = move || slide_index(&s.get(), tick.get());
    let n = move || slide_count(&s.get());
    let label = move || slide_label(&s.get(), tick.get());
    let game_nums =
        Memo::new(move |_| s.with(|x| x.games.iter().map(|g| g.number).collect::<Vec<_>>()));
    let sl_game = move || s.with(|x| x.slide.game);
    let interval_s = move || (s.with(|x| x.slide.interval_ms) as f64 / 1000.0).round() as i64;
    view! {
        <section class="cr-box">
            <div class="cr-k">{i18n::t("cast.series_slides")}</div>
            <div class="cr-steppers">
                <label class="cr-note">{i18n::t("cast.game_shown")}{" "}
                    <select class="ds-input" aria-label=i18n::t("cast.game_shown") disabled=move || s.with(|x| x.games.is_empty())
                        prop:value=move || sl_game().unwrap_or(0).to_string()
                        // i18n-ignore
                        on:change=move |e| { let v: u32 = event_target_value(&e).parse().unwrap_or(0); run.run(api::slide(json!({ "game": v }))) }>
                        <option value="0" selected=move || sl_game().is_none()>
                            {move || {
                                let suffix = match (sl_game(), s.with(|x| shown_game(x).map(|g| g.number))) {
                                    (None, Some(num)) => {
                                        let num_s = num.to_string();
                                        i18n::t_args("cast.latest_auto_game", &[("num", num_s.as_str())])
                                    }
                                    _ => String::new(),
                                };
                                i18n::t_args("cast.latest_auto", &[("suffix", suffix.as_str())])
                            }}
                        </option>
                        {move || s.with(|x| x.games.clone()).into_iter().map(|g| {
                            let num = g.number;
                            let num_s = num.to_string();
                            let map = map_labels.with(|ml| ml.label(&g.map));
                            let opt = i18n::t_args("cast.game_map_option", &[("num", num_s.as_str()), ("map", map.as_str())]);
                            view! { <option value=num_s selected=move || sl_game() == Some(num)>{opt}</option> }
                        }).collect_view()}
                    </select>
                </label>
                <div class="cr-stepper">
                    <button type="button" class="ds-btn small" aria-label=i18n::t("cast.prev_slide_aria") disabled=move || n() <= 1
                        // i18n-ignore
                        on:click=move |_| run.run(api::slide(json!({ "index": (idx() + n() - 1) % n() })))>"‹"</button>
                    <b title=move || label().1>{move || label().0}</b>
                    <button type="button" class="ds-btn small" aria-label=i18n::t("cast.next_slide_aria") disabled=move || n() <= 1
                        // i18n-ignore
                        on:click=move |_| run.run(api::slide(json!({ "index": (idx() + 1) % n() })))>"›"</button>
                </div>
                <span class="cr-note" title=move || label().1>
                    {move || if s.with(|x| x.slide.auto) && n() > 1 {
                        let c = n();
                        let cs = c.to_string();
                        i18n::t_plural("cast.rotating_slides", c as i64, &[("count", cs.as_str())])
                    } else {
                        SLIDE_NAMES.get(idx()).copied().map(i18n::tk).unwrap_or_default()
                    }}
                </span>
                <button type="button" class=move || format!("ds-btn small{}", if s.with(|x| x.slide.auto) { " on" } else { "" })
                    aria-pressed=move || s.with(|x| x.slide.auto).to_string()
                    // i18n-ignore
                    on:click=move |_| { let auto = !s.get_untracked().slide.auto; run.run(api::slide(json!({ "auto": auto, "index": idx() }))) }>
                    {move || if s.with(|x| x.slide.auto) { i18n::t("cast.auto") } else { i18n::t("cast.manual") }}
                </button>
                <label class="cr-note">{i18n::t("cast.every")}{" "}
                    <input class="ds-input" type="number" min=INTERVAL_MIN.to_string() max=INTERVAL_MAX.to_string() step="1"
                        aria-label=i18n::t("cast.slide_interval_aria") style="width: 70px" prop:value=move || interval_s().to_string()
                        on:change=move |e| {
                            match interval_seconds(&event_target_value(&e)) {
                                None => {
                                    // not a number: back to the server value
                                    let input = event_target::<leptos::web_sys::HtmlInputElement>(&e);
                                    input.set_value(&interval_s().to_string());
                                }
                                Some(v) if v * 1000 != s.get_untracked().slide.interval_ms as i64 => {
                                    // i18n-ignore
                                    run.run(api::slide(json!({ "interval_ms": v * 1000, "index": idx() })))
                                }
                                Some(_) => {}
                            }
                        } />{i18n::t("cast.seconds_suffix")}
                </label>
            </div>
            <div class="cr-note">
                {move || if n() > 1 { i18n::t("cast.slides_full_note") } else { i18n::t("cast.slides_strip_only_note") }}
            </div>
            {move || (!game_nums.with(Vec::is_empty)).then(|| view! {
                <div class="cr-games">
                    <For each=move || game_nums.get() key=|n| *n children=move |num| view! { <GameRow n=num s=s run=run /> } />
                </div>
            })}
        </section>
    }
}

const MODES: [(&str, Key, Key); 3] = [
    (
        // i18n-ignore
        "auto",
        t_key("cast.auto"),
        t_key("cast.mode_auto_hint"),
    ),
    (
        // i18n-ignore
        "a",
        t_key("cast.mode_before_series"),
        t_key("cast.mode_a_hint"),
    ),
    (
        // i18n-ignore
        "b",
        t_key("cast.mode_between_games"),
        t_key("cast.mode_b_hint"),
    ),
];

fn mode_id(m: LineupMode) -> &'static str {
    match m {
        // i18n-ignore
        LineupMode::Auto => "auto",
        // i18n-ignore
        LineupMode::A => "a",
        // i18n-ignore
        LineupMode::B => "b",
    }
}

#[component]
fn SideRows(
    s: Memo<CastSeries>,
    side: Side,
    lineup: Memo<Option<Result<CastLineup, String>>>,
    linked_any: Memo<bool>,
) -> impl IntoView {
    let dim = use_dim();
    // i18n-ignore
    let sid = if side == Side::Blue { "blue" } else { "red" };
    let team = move || {
        s.with(|x| {
            if side == Side::Blue {
                x.blue.clone()
            } else {
                x.red.clone()
            }
        })
    };
    view! {
        <div class="cr-lu-side">
            <div class=format!("cr-lu-h tone-{sid}")>{move || display_name(&team().name, side)}</div>
            {move || {
                let x = s.get();
                let t = team();
                let mode = effective_lineup_mode(&x);
                let played = series_player_heroes(&x, side);
                let heroes: Vec<Vec<HeroCount>> = match lineup.get() {
                    Some(Ok(l)) => if side == Side::Blue { l.blue } else { l.red },
                    _ => Vec::new(),
                };
                let (loading, error) = (linked_any.get() && lineup.get().is_none(), matches!(lineup.get(), Some(Err(_))));
                t.players.iter().enumerate().map(|(i, p)| {
                    let hs = heroes.get(i).cloned().unwrap_or_default();
                    let pl = played.get(i).cloned().unwrap_or_default();
                    let linked = p.toon.is_some();
                    let hint = mode_a_hint(linked, hs.len(), loading, error);
                    let inner = match mode {
                        Mode::A => match hint {
                            None => hs.into_iter().map(|h| {
                                let label = dim.with(|d| d.label(&h.hero));
                                let gs = h.games.to_string();
                                let ttl = i18n::t_plural("cast.hero_games", h.games as i64, &[("hero", label.as_str()), ("count", gs.as_str())]);
                                view! { <HeroPortrait hero=h.hero title=ttl /> }
                            }).collect_view().into_any(),
                            Some(h) => view! { <em>{h}</em> }.into_any(),
                        },
                        Mode::B if !pl.is_empty() => pl.into_iter().map(|h| {
                            let label = dim.with(|d| d.label(&h.hero));
                            let gs = h.game.to_string();
                            let ttl = i18n::t_args("cast.game_hero_short", &[("game", gs.as_str()), ("hero", label.as_str())]);
                            view! { <HeroPortrait hero=h.hero title=ttl /> }
                        }).collect_view().into_any(),
                        Mode::B => view! { <em>{i18n::t("cast.awaiting_game_data")}</em> }.into_any(),
                    };
                    let num_s = (i + 1).to_string();
                    let player_name = if p.name.trim().is_empty() {
                        i18n::t_args("cast.player_num", &[("num", num_s.as_str())])
                    } else {
                        p.name.clone()
                    };
                    view! {
                        <div class="cr-lu-row">
                            <span class="cr-lu-n">{player_name}</span>
                            <span class=format!("cr-pk-st{}", if linked { " on" } else { "" })>{if linked { i18n::t("cast.linked") } else { i18n::t("cast.unlinked") }}</span>
                            <span class="cr-lu-h3">{inner}</span>
                        </div>
                    }
                }).collect_view()
            }}
        </div>
    }
}

/// Lineups scene: Auto / A / B mode (server override) + preview of what the effective mode shows for each player
/// (recent heroes in A, heroes played in the series in B).
#[component]
pub fn LineupsWorkspace(s: Memo<CastSeries>, run: Runner) -> impl IntoView {
    let query = Memo::new(move |_| s.with(lineup_query));
    let linked_any = Memo::new(move |_| query.with(Option::is_some));
    let res = LocalResource::new(move || {
        let q = query.get();
        async move {
            match q {
                Some(q) => net::fetch_lineup(&q).await.map(Some),
                None => Ok(None),
            }
        }
    });
    // None = loading; the disabled query (nobody linked) is "not loading" with no data
    let lineup = Memo::new(move |_| res.get().map(|r| r.map(Option::unwrap_or_default)));
    let eff = move || {
        if effective_lineup_mode(&s.get()) == Mode::A {
            // i18n-ignore
            "A"
        } else {
            // i18n-ignore
            "B"
        }
    };
    view! {
        <section class="cr-box">
            <div class="cr-k">{i18n::t("cast.lineups_mode")}</div>
            <div class="cr-steppers" role="group" aria-label=i18n::t("cast.lineup_mode_aria")>
                {MODES.iter().map(|(id, label, hint)| {
                    let (id, label, hint) = (*id, *label, *hint);
                    let on = move || s.with(|x| mode_id(x.lineup_mode)) == id;
                    view! {
                        <button type="button" class=move || format!("ds-btn small{}", if on() { " on" } else { "" })
                            aria-pressed=move || on().to_string() title=i18n::tk(hint) on:click=move |_| run.run(api::lineup_mode(id))>{i18n::tk(label)}</button>
                    }
                }).collect_view()}
            </div>
            <div class="cr-note">
                {i18n::t("cast.showing_mode")}<b>{eff}</b>{move || if s.with(|x| x.lineup_mode) == LineupMode::Auto { i18n::t("cast.mode_auto_tag") } else { i18n::t("cast.mode_forced_tag") }}" — "
                {move || {
                    // i18n-ignore
                    let id = if eff() == "A" { "a" } else { "b" };
                    MODES.iter().find(|m| m.0 == id).map(|m| i18n::tk(m.2)).unwrap_or_default()
                }}
                {i18n::t("cast.lineup_link_note")}
            </div>
            <div class="cr-lu-prev" aria-label=i18n::t("cast.lineup_preview_aria")>
                <SideRows s=s side=Side::Blue lineup=lineup linked_any=linked_any />
                <SideRows s=s side=Side::Red lineup=lineup linked_any=linked_any />
            </div>
        </section>
    }
}
