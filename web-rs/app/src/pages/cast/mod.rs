//! Cast control room (`/cast`): series rail on the left, scene bar, OBS preview, workspace. Port of `Cast.tsx`
//! and `web/src/cast/*`; spec: docs/specs/2026-10-25-cast-control-room-design.md. Server errors (409:
//! `not_in_pool`, `series_inactive`, `map_already_played`...) are shown to the operator as they come.

mod api;
mod draft;
mod pool;
mod rail;
mod workspace;

use crate::loading::{LoadingBlock, Shape};
use leptos::{ev, prelude::*, wasm_bindgen::JsCast, web_sys};
use leptos_router::hooks::use_location;
use storm_web_core::{
    api_error::{error_text, is_known_code},
    castctl::{
        obs_overlay_url, scene_from_search, scene_id, scene_label, tab_key_target, OBS_SKINS,
        SCENES,
    },
    i18n,
    logic::{badge_game_number, series_score},
    matchdetail::fmt_clock,
    model::{CastSeries, Scene},
    net,
    route::{query_value, replay_moment},
    scenes::team_initials,
};

use crate::{
    layout::LiveBus,
    ui::{fetch_json, use_dim, Link},
};
use api::Runner;

/// Hero portrait of the console (`HeroPortrait`): initials when the reference data does not know the hero.
#[component]
pub fn HeroPortrait(
    #[prop(into)] hero: String,
    #[prop(optional, into)] title: Option<String>,
) -> impl IntoView {
    let dim = use_dim();
    let h = hero.clone();
    move || {
        let (icon, label) = dim.with(|d| (d.icon(&h).map(str::to_string), d.label(&h)));
        let t = title.clone().unwrap_or_else(|| label.clone());
        match icon {
            Some(src) => view! { <img class="hp-i " src=src alt=label title=t /> }.into_any(),
            None => {
                let ini = team_initials(&label);
                view! { <i class="hp-i ph " title=t>{ini}</i> }.into_any()
            }
        }
    }
}

/// Scene bar (tab pattern, manual activation): `aria-selected` = the local working tab; the scene on air is said in
/// text ("ON AIR"). Click / Enter / Space only select the working tab; going on air is the "Put … on air" button.
/// Arrows, Home and End only move the focus.
#[component]
fn SceneTabs(on_air: Memo<Scene>, local: Memo<Scene>, on_pick: Callback<Scene>) -> impl IntoView {
    view! {
        <div class="cr-scenes" role="tablist" aria-label=i18n::t("cast.scenes_aria")>
            {SCENES.iter().enumerate().map(|(i, (sc, id, label))| {
                let (sc, id, label) = (*sc, *id, *label);
                let class = move || format!(
                    // i18n-ignore
                    "cr-scene{}{}",
                    // i18n-ignore
                    if on_air.get() == sc { " on" } else { "" },
                    // i18n-ignore
                    if local.get() == sc && local.get() != on_air.get() { " ed" } else { "" },
                );
                let onkey = move |e: ev::KeyboardEvent| {
                    let Some(t) = tab_key_target(i, &e.key(), SCENES.len()) else { return };
                    e.prevent_default();
                    if let Some(el) = document()
                        .get_element_by_id(&format!("cr-tab-{}", SCENES[t].1))
                        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
                    {
                        let _ = el.focus();
                    }
                };
                view! {
                    <button type="button" role="tab" id=format!("cr-tab-{id}") aria-controls="cr-workspace"
                        aria-selected=move || (local.get() == sc).to_string()
                        tabindex=move || if local.get() == sc { "0" } else { "-1" }
                        class=class on:keydown=onkey on:click=move |_| on_pick.run(sc)>
                        {i18n::tk(label)}{move || (on_air.get() == sc).then(|| view! { <i class="cr-air">{i18n::t("cast.on_air")}</i> })}
                    </button>
                }
            }).collect_view()}
        </div>
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CopyState {
    Idle,
    Copied,
    Failed,
}

/// "OBS source" block: URL of the cast overlay, always visible, with copy and the skin choice (the skin preference
/// stays local to the browser).
#[component]
fn ObsSource(skin: RwSignal<String>) -> impl IntoView {
    let copy = RwSignal::new(CopyState::Idle);
    let copy_gen = RwSignal::new(0u32);
    let origin = format!("{}{}", net::origin(), storm_web_core::route::app_base());
    let origin2 = origin.clone();
    let url = move || obs_overlay_url(&origin, &skin.get());
    let do_copy = move |_| {
        let u = obs_overlay_url(&origin2, &skin.get_untracked());
        let mine = copy_gen
            .try_update(|g| {
                *g = g.wrapping_add(1);
                *g
            })
            .unwrap_or(0);
        leptos::task::spawn_local(async move {
            let next = if net::copy_text(&u).await.is_ok() {
                CopyState::Copied
            } else {
                CopyState::Failed
            };
            let _ = copy.try_set(next);
            net::after_ms(1800, move || {
                if copy_gen.try_get_untracked() == Some(mine) {
                    let _ = copy.try_set(CopyState::Idle);
                }
            });
        });
    };
    view! {
        <section class="cr-obs" aria-label=i18n::t("cast.obs_source")>
            <div class="cr-obs-row">
                <span class="cr-k">{i18n::t("cast.obs_source")}</span>
                <code class="cr-obs-url" title=url.clone()>{url.clone()}</code>
                <button type="button" class="ds-btn small" on:click=do_copy>
                    {move || match copy.get() {
                        CopyState::Copied => i18n::t("cast.copied"),
                        CopyState::Failed => i18n::t("cast.copy_failed"),
                        CopyState::Idle => i18n::t("cast.copy_url"),
                    }}
                </button>
                <label class="cr-note">{i18n::t("cast.skin")}{" "}
                    <select class="ds-input" aria-label=i18n::t("cast.overlay_skin_aria")
                        prop:value=move || skin.get()
                        on:change=move |e| { let v = event_target_value(&e); net::storage_set("cast.obsSkin", &v); skin.set(v); }>
                        {OBS_SKINS.iter().map(|s| { let s = *s; view! { <option value=s selected=move || skin.get() == s>{s}</option> } }).collect_view()}
                    </select>
                </label>
            </div>
            <div class="cr-note">{i18n::t("cast.obs_source_note")}</div>
        </section>
    }
}

const W: f64 = 1920.0;
const H: f64 = 1080.0;

/// Preview of the OBS output: the real overlay (`/cast/overlay`, 1920×1080 logical) in an iframe scaled to the width of
/// the pane. Until the width is measured the frame keeps the 16:9 ratio and the iframe stays hidden.
#[component]
fn ScenePreview(on_air: Memo<Scene>, skin: RwSignal<String>) -> impl IntoView {
    let scale = RwSignal::new(None::<f64>);
    let box_ref = NodeRef::<leptos::html::Div>::new();
    let observer_slot = StoredValue::new_local(None::<net::WidthObserver>);
    Effect::new(move |_| {
        if box_ref.get().is_none() {
            return;
        }
        // i18n-ignore
        let guard = net::observe_width("cr-prev-box", move |w| {
            let _ = scale.try_set(Some(w / W));
        });
        observer_slot.set_value(guard);
    });
    on_cleanup(move || {
        let _ = observer_slot.try_update_value(Option::take);
    });
    let preview_src = move || obs_overlay_url(storm_web_core::route::app_base(), &skin.get());
    view! {
        <div class="cr-prev">
            <div class="cr-prev-k">{move || {
                let sc = scene_label(on_air.get());
                i18n::t_args("cast.live_preview", &[("scene", sc.as_str())])
            }}</div>
            <div class="cr-prev-box" id="cr-prev-box" node_ref=box_ref
                style=move || match scale.get() { None => format!("aspect-ratio: {W} / {H}"), Some(s) => format!("height: {}px", H * s) }>
                <iframe title=i18n::t("cast.overlay_preview_title") src=preview_src width=W.to_string() height=H.to_string()
                    style=move || match scale.get() { None => "visibility: hidden".to_string(), Some(s) => format!("transform: scale({s})") }></iframe>
            </div>
        </div>
    }
}

/// In-game scene workspace: score steppers and the on-screen badge.
#[component]
fn InGame(s: Memo<CastSeries>, run: Runner) -> impl IntoView {
    let set =
        move |nb: i64, nr: i64| run.run(api::score(Some((nb.max(0) as u32, nr.max(0) as u32))));
    let score = move || series_score(&s.get());
    view! {
        <section class="cr-box">
            <div class="cr-k">{i18n::t("cast.ingame_score")}</div>
            <div class="cr-steppers">
                {[
                    // i18n-ignore
                    ("blue", true),
                    // i18n-ignore
                    ("red", false),
                ].into_iter().map(|(side, is_blue)| {
                    let v = move || { let (b, r) = score(); if is_blue { b } else { r } };
                    let step = move |d: i64| {
                        let (b, r) = score();
                        let (b, r) = (i64::from(b), i64::from(r));
                        if is_blue { set(b + d, r) } else { set(b, r + d) }
                    };
                    let side_lbl = if is_blue { i18n::t("side.blue") } else { i18n::t("side.red") };
                    let minus_aria = i18n::t_args("cast.score_minus_aria", &[("side", side_lbl.as_str())]);
                    let plus_aria = i18n::t_args("cast.score_plus_aria", &[("side", side_lbl.as_str())]);
                    view! {
                        <div class=format!("cr-stepper tone-{side}")>
                            <button type="button" class="ds-btn small" aria-label=minus_aria on:click=move |_| step(-1)>"−"</button>
                            <b>{v}</b>
                            <button type="button" class="ds-btn small" aria-label=plus_aria on:click=move |_| step(1)>"+"</button>
                        </div>
                    }
                }).collect_view()}
                {move || s.get().score_override.is_some().then(|| view! {
                    <button type="button" class="ds-btn small" on:click=move |_| run.run(api::score(None))>{i18n::t("cast.back_to_computed_score")}</button>
                })}
            </div>
            <div class="cr-note">
                {move || {
                    let x = s.get();
                    let bo_s = x.bo.to_string();
                    let gm_s = badge_game_number(&x).to_string();
                    let fmt_s = x.format.to_uppercase();
                    let src_s = if x.score_override.is_some() {
                        i18n::t("cast.badge_manual_suffix")
                    } else {
                        i18n::t("cast.badge_computed_suffix")
                    };
                    i18n::t_args(
                        "cast.on_screen_badge",
                        &[
                            ("bo", bo_s.as_str()),
                            ("game", gm_s.as_str()),
                            ("format", fmt_s.as_str()),
                            ("source", src_s.as_str()),
                        ],
                    )
                }}
            </div>
        </section>
    }
}

#[component]
pub fn Cast() -> impl IntoView {
    let search = use_location().search;
    let bus = expect_context::<LiveBus>();
    let data = fetch_json(
        move || {
            bus.cast.get();
            "/api/cast".to_string()
        },
        CastSeries::from_json,
    );
    // last good state: a failed refresh keeps what is on screen (react-query keeps the previous data)
    let latest = RwSignal::new(None::<CastSeries>);
    Effect::new(move |_| {
        if let Some(Ok(s)) = data.get() {
            if latest.with_untracked(|l| l.as_ref() != Some(&s)) {
                latest.set(Some(s));
            }
        }
    });
    let ready = Memo::new(move |_| latest.with(Option::is_some));
    let s = Memo::new(move |_| latest.get().unwrap_or_default());
    let on_air = Memo::new(move |_| s.get().scene);

    let err = RwSignal::new(None::<String>);
    let skin = RwSignal::new(
        net::storage_get("cast.obsSkin")
            .filter(|v| OBS_SKINS.contains(&v.as_str()))
            // i18n-ignore
            .unwrap_or_else(|| "nexus".to_string()),
    );
    let run = Runner {
        err,
        refresh: bus.cast,
    };
    // local working tab: `?scene=` on arrival (redirect from /draft), without touching the scene on air;
    // None = follows the scene on air
    let local = RwSignal::new(scene_from_search(&net::search()));
    let active = Memo::new(move |_| local.get().unwrap_or_else(|| on_air.get()));

    move || {
        if !ready.get() {
            return match data.get() {
                Some(Err(e)) => {
                    view! { <div class="empty">{i18n::t_args("cast.state_unavailable", &[("error", e.as_str())])}</div> }
                        .into_any()
                }
                _ => view! { <LoadingBlock label=i18n::t("loading.cast") shape=Shape::Cards /> }.into_any(),
            };
        }
        view! {
            <div class="cr">
                <div class="cr-top">
                    <h1 class="cr-br">{i18n::t("cast.brand_cast")}<b>{i18n::t("cast.brand_control_room")}</b></h1>
                    <SceneTabs on_air=on_air local=active
                        on_pick=Callback::new(move |sc| local.set(if sc == on_air.get_untracked() { None } else { Some(sc) })) />
                    {move || local.get().filter(|l| *l != on_air.get()).map(|next| {
                        let sc = scene_label(next);
                        let lbl = i18n::t_args("cast.put_on_air", &[("scene", sc.as_str())]);
                        view! {
                            <button type="button" class="ds-btn primary small"
                                on:click=move |_| run.run(async move { let r = api::scene(next).await?; let _ = local.try_set(None); Ok(r) })>
                                {lbl}
                            </button>
                        }
                    })}
                    {move || (!s.get().active).then(|| view! { <span class="cr-inactive">{i18n::t("cast.no_active_series")}</span> })}
                </div>
                <ObsSource skin=skin />
                {move || {
                    let search = search.get();
                    let id = query_value(&search, "review")?.parse::<i64>().ok().filter(|id| *id > 0)?;
                    let time = replay_moment(&search)?;
                    Some(view! {
                        <aside class="nexus-key-moment nexus-cast-review">
                            <span class="ds-kicker">{i18n::t("nexus.review_context")}</span>
                            <strong>{fmt_clock(time)}</strong>
                            <Link class="ds-btn small" to=format!("/match/{id}?moment={time}")>
                                {i18n::t("nexus.open_replay")}
                            </Link>
                        </aside>
                    })
                }}
                {move || err.get().map(|e| {
                    let friendly = error_text(&e, &[]);
                    let differs = is_known_code(&e);
                    view! {
                        <div class="cr-err" role="alert">
                            {friendly}{differs.then(|| view! { <span class="cr-note">{format!(" ({e})")}</span> })}
                            <button type="button" class="ds-btn small" on:click=move |_| err.set(None)>{i18n::t("cast.dismiss")}</button>
                        </div>
                    }
                })}
                <div class="cr-body">
                    <rail::SeriesRail s=s run=run />
                    <div class="cr-main">
                        <ScenePreview on_air=on_air skin=skin />
                        <div role="tabpanel" id="cr-workspace" aria-labelledby=move || format!("cr-tab-{}", scene_id(active.get()))>
                            {move || match active.get() {
                                Scene::Hide => ().into_any(),
                                Scene::Series => view! { <workspace::SeriesWorkspace s=s run=run /> }.into_any(),
                                Scene::Lineups => view! { <workspace::LineupsWorkspace s=s run=run /> }.into_any(),
                                Scene::Draft => view! { <draft::DraftWorkspace s=s run=run /> }.into_any(),
                                Scene::Ingame => view! { <InGame s=s run=run /> }.into_any(),
                            }}
                        </div>
                        <pool::PoolPanel s=s run=run />
                    </div>
                </div>
            </div>
        }
        .into_any()
    }
}
