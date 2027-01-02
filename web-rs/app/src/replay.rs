//! "Replay 2D" tab of a match: loads the viewer model once and scrubs/zooms entirely on the client.
//! Canvas rendering lives in `replay_draw.rs`; pure geometry/director/telemetry lives in `storm_web_core::replay2d`.
//! `window.__cal(slug, [bx, by], [rx, ry])` sets core anchors for live eye calibration.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
};

use leptos::{
    ev, html,
    prelude::*,
    task::spawn_local,
    wasm_bindgen::{closure::Closure, JsCast, JsValue},
    web_sys,
};
use serde_json::Value;
use storm_web_core::{
    i18n,
    insights::MatchInsights,
    net,
    replay2d::{
        adjacent_review_stop, advance, baked_anchor, clip_frames, effective_speed, feed_aria_label,
        feed_label, feed_rows, fmt_clock, highlight_idx, objective_aria_label, objective_label,
        review_stops, Anchor, Camera, FeedRow, HeroTrack, PlayerMeta, Replay2D as Model,
        StrokeTool, WorldStroke, MAX_ZOOM, MIN_ZOOM,
    },
    route::app_href,
    session::map_slug,
};

use crate::{
    clip,
    replay_draw::{
        draw_frame, draw_timeline, hit_test_hero, pip_hit_test, pip_rect, Bg, CamMode, DrawState,
        DrawTool, FogMode, HeroStyle, Overlays, RenderCache, RulerLine,
    },
    ui::{
        fetch_reference, fetch_reference_json, portrait_src, use_dim, use_minimap_anchors,
        use_talents, Avatar, JsonResource,
    },
};

const CANVAS_SIZE: f64 = 640.0;
const CANVAS_DISPLAY_MAX: f64 = 560.0;
const THEATER_CANVAS_MAX: f64 = 960.0;
const MAX_DPR: f64 = 1.5;
const SPEEDS: [f64; 6] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0];
const ZOOM_PRESETS: [f64; 5] = [1.0, 2.0, 4.0, 8.0, 12.0];
// i18n-ignore
const DRAW_COLORS: [&str; 4] = ["#ffffff", "#f5c542", "#4dd0e1", "#e5484d"];
const TIER_LEVELS: [i64; 7] = [1, 4, 7, 10, 13, 16, 20];
const TIMELINE_CSS_H: f64 = 44.0;
const DRAG_CLICK_PX: f64 = 4.0;

thread_local! {
    static ICONS: RefCell<HashMap<String, web_sys::HtmlImageElement>> = RefCell::default();
    static COLOR_CACHE: RefCell<HashMap<String, String>> = RefCell::default();
}

fn cached_icon(url: &str) -> Option<web_sys::HtmlImageElement> {
    ICONS.with(|c| {
        c.borrow()
            .get(url)
            .filter(|i| i.complete() && i.natural_width() > 0)
            .cloned()
    })
}

fn load_icon(url: &str, on_load: impl Fn() + 'static) -> Option<web_sys::HtmlImageElement> {
    ICONS.with(|c| {
        if let Some(existing) = c.borrow().get(url).cloned() {
            if !existing.complete() {
                let cb = Closure::<dyn FnMut()>::new(on_load);
                // i18n-ignore
                let _ =
                    existing.add_event_listener_with_callback("load", cb.as_ref().unchecked_ref());
                cb.forget();
            }
            return Some(existing);
        }
        let img = web_sys::HtmlImageElement::new().ok()?;
        let cb = Closure::<dyn FnMut()>::new(on_load);
        // i18n-ignore
        let _ = img.add_event_listener_with_callback("load", cb.as_ref().unchecked_ref());
        cb.forget();
        let failed_url = url.to_string();
        let on_err = Closure::<dyn FnMut()>::new(move || {
            ICONS.with(|cache| {
                cache.borrow_mut().remove(&failed_url);
            });
        });
        img.set_onerror(Some(on_err.as_ref().unchecked_ref()));
        on_err.forget();
        img.set_src(url);
        c.borrow_mut().insert(url.to_string(), img.clone());
        Some(img)
    })
}

fn resolve_color(v: &str) -> String {
    // i18n-ignore
    let Some(name) = v.strip_prefix("var(").and_then(|r| r.strip_suffix(')')) else {
        return v.to_string();
    };
    let key = name.trim();
    if let Some(cached) = COLOR_CACHE.with(|c| c.borrow().get(key).cloned()) {
        return cached;
    }
    let value = web_sys::window()
        .and_then(|w| {
            let root = w.document()?.document_element()?;
            let style = w.get_computed_style(&root).ok()??;
            style.get_property_value(key).ok()
        })
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if value.is_empty() {
        // i18n-ignore
        "#afa9ec".to_string()
    } else {
        COLOR_CACHE.with(|c| {
            c.borrow_mut().insert(key.to_string(), value.clone());
        });
        value
    }
}

type RafClosure = Closure<dyn FnMut()>;

fn raf_loop(mut tick: impl FnMut(f64) -> bool + 'static) {
    let Some(win) = web_sys::window() else { return };
    let cb: Rc<RefCell<Option<RafClosure>>> = Rc::default();
    let cb2 = cb.clone();
    let win2 = win.clone();
    let last = Rc::new(Cell::new(net::now_ms() as f64));
    *cb.borrow_mut() = Some(Closure::new(move || {
        let now = net::now_ms() as f64;
        let dt = ((now - last.get()) / 1000.0).clamp(0.0, 0.25);
        last.set(now);
        if tick(dt) {
            if let Some(c) = cb2.borrow().as_ref() {
                let _ = win2.request_animation_frame(c.as_ref().unchecked_ref());
            }
        } else {
            *cb2.borrow_mut() = None;
        }
    }));
    let first = cb.borrow();
    if let Some(c) = first.as_ref() {
        let _ = win.request_animation_frame(c.as_ref().unchecked_ref());
    }
    drop(first);
}

fn calc_dims(aspect: f64, max_dim: f64) -> (u32, u32) {
    let a = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        1.0
    };
    if a >= 1.0 {
        (max_dim as u32, (max_dim / a).round().max(1.0) as u32)
    } else {
        ((max_dim * a).round().max(1.0) as u32, max_dim as u32)
    }
}

fn event_is_editable(target: Option<web_sys::EventTarget>) -> bool {
    let Some(el) = target.and_then(|t| t.dyn_into::<web_sys::Element>().ok()) else {
        return false;
    };
    let tag = el.tag_name();
    // i18n-ignore
    if matches!(tag.as_str(), "INPUT" | "TEXTAREA" | "SELECT") {
        return true;
    }
    el.dyn_into::<web_sys::HtmlElement>()
        .is_ok_and(|h| h.is_content_editable())
}

fn pill_cls(on: bool) -> &'static str {
    if on {
        // i18n-ignore
        "pill on"
    } else {
        // i18n-ignore
        "pill"
    }
}

fn stroke_tool_of(tool: DrawTool) -> Option<StrokeTool> {
    match tool {
        DrawTool::Pen => Some(StrokeTool::Pen),
        DrawTool::Arrow => Some(StrokeTool::Arrow),
        DrawTool::Circle => Some(StrokeTool::Circle),
        DrawTool::Off | DrawTool::Ruler => None,
    }
}

#[derive(Clone, Copy)]
enum DragMode {
    Pan {
        last_nx: f64,
        last_ny: f64,
        start_x: f64,
        start_y: f64,
        moved: bool,
    },
    Pip,
    Ruler,
    Draw,
}

type TalentInfo = (String, Option<String>, Option<i64>);

#[component]
fn TalentStrip2D(
    data: Arc<Model>,
    t: RwSignal<f64>,
    talent_names: Memo<HashMap<(String, i64), TalentInfo>>,
) -> impl IntoView {
    if data.heroes.is_empty() {
        return None;
    }
    let dim = use_dim();
    let rev_sig = crate::reference::use_reference().revision;
    let by_player: HashMap<i64, PlayerMeta> = data
        .players
        .iter()
        .map(|p| (p.player_id, p.clone()))
        .collect();
    let mut rows: Vec<(HeroTrack, Option<PlayerMeta>)> = data
        .heroes
        .iter()
        .map(|h| (h.clone(), by_player.get(&h.player_id).cloned()))
        .collect();
    rows.sort_by_key(|(_, p)| u8::from(p.as_ref().and_then(|p| p.team) == Some(1)));
    let levels = data.levels.clone();
    let team_level = move |team: i64| {
        let now = t.get();
        levels
            .iter()
            .filter(|l| l.team == team && l.t <= now)
            .map(|l| l.level)
            .max()
            .unwrap_or(0)
    };
    let team_level2 = team_level.clone();
    Some(view! {
        <div class="r2d-talent-wrap">
            <div class="r2d-talent-hd">
                <p class="cap" style="margin: 0">{i18n::t("replay.talents")}</p>
                <span style="font-size: 11px">
                    <span class="tm-blue">{move || {
                        let lvl = team_level(0).to_string();
                        i18n::t_args("replay.blue_lvl", &[("level", lvl.as_str())])
                    }}</span>
                    <span class="muted">" · "</span>
                    <span class="tm-red">{move || {
                        let lvl = team_level2(1).to_string();
                        i18n::t_args("replay.red_lvl", &[("level", lvl.as_str())])
                    }}</span>
                </span>
            </div>
            <div class="r2d-talent-grid">
                {rows.into_iter().map(|(h, p)| {
                    let team = usize::from(p.as_ref().and_then(|p| p.team) == Some(1));
                    // i18n-ignore
                    let team_class = if team == 0 { "tm-blue" } else { "tm-red" };
                    // i18n-ignore
                    let team_var = if team == 0 { "var(--tm-blue)" } else { "var(--tm-red)" };
                    let hero = p.as_ref().and_then(|p| p.hero.clone());
                    let name = p.as_ref().and_then(|p| p.name.clone());
                    let hero_key = hero.clone();
                    view! {
                        <div style="display: contents">
                            <div class="r2d-talent-hero">
                                <Avatar hero=hero.clone() size=14 />
                                <span class=team_class>{move || hero_key.as_deref().map_or_else(|| "—".to_string(), |h| dim.with(|d| d.label(h)))}</span>
                            </div>
                            {TIER_LEVELS.iter().enumerate().map(|(i, lvl)| {
                                let tier = i as i64 + 1;
                                let (h2, hero2, name2) = (h.clone(), hero.clone(), name.clone());
                                let taken = Memo::new(move |_| h2.talents.iter().any(|tp| tp.tier == tier && tp.t <= t.get()));
                                let lvl = *lvl;
                                let label = move || {
                                    let tier_s = tier.to_string();
                                    if taken.get() {
                                        name2
                                            .as_ref()
                                            .and_then(|n| talent_names.with(|map| map.get(&(n.clone(), tier)).map(|x| x.0.clone())))
                                            .unwrap_or_else(|| i18n::t_args("match.tier_label", &[("tier", tier_s.as_str())]))
                                    } else {
                                        let lvl_s = lvl.to_string();
                                        i18n::t_args("replay.tier_not_taken", &[("tier", tier_s.as_str()), ("level", lvl_s.as_str())])
                                    }
                                };
                                let label2 = label.clone();
                                let rev_c = rev_sig;
                                let name3 = name.clone();
                                let cell_ref = NodeRef::<leptos::html::Div>::new();
                                Effect::new(move |_| {
                                    let Some(host) = cell_ref.get() else {
                                        return;
                                    };
                                    host.set_text_content(None);
                                    if !taken.get() {
                                        return;
                                    }
                                    let rev = rev_c.get();
                                    let src = name3.as_ref().and_then(|n| {
                                        talent_names.with(|m| {
                                            let info = m.get(&(n.clone(), tier))?;
                                            let url = info.1.as_deref().and_then(|f| {
                                                storm_web_core::herodetail::talent_icon_src(f, rev.as_deref())
                                            });
                                            Some((url, info.2))
                                        })
                                    });
                                    match src {
                                        Some((Some(url), sort)) => {
                                            // i18n-ignore
                                            let wrap = crate::talents_ui::el_attr("span", "ds-ticon", "style", "--ts:20px");
                                            // i18n-ignore
                                            let img = crate::talents_ui::el_attr("img", "", "src", &url);
                                            // i18n-ignore
                                            crate::talents_ui::attr(&img, "alt", "");
                                            // i18n-ignore
                                            crate::talents_ui::attr(&img, "loading", "lazy");
                                            // i18n-ignore
                                            crate::talents_ui::attr(&img, "decoding", "async");
                                            crate::talents_ui::kid(&wrap, &img);
                                            if let Some(n) = sort.filter(|&n| (1..=9).contains(&n)) {
                                                // i18n-ignore
                                                crate::talents_ui::kid(&wrap, &crate::talents_ui::txt("b", "ds-ticon-num", &n.to_string()));
                                            }
                                            crate::talents_ui::kid(&host, &wrap);
                                        }
                                        _ => {
                                            // i18n-ignore
                                            crate::talents_ui::kid(&host, &crate::talents_ui::el_attr("span", "r2d-talent-dot", "style", &format!("background:{team_var}")));
                                        }
                                    }
                                });
                                view! {
                                    <div role="img" node_ref=cell_ref class="r2d-talent-cell" aria-label=move || {
                                        let hero_txt = hero2.as_deref().map_or_else(|| i18n::t("replay.hero_fallback"), |h| dim.with(|d| d.label(h)));
                                        let tier_s = tier.to_string();
                                        let lbl = label();
                                        i18n::t_args("replay.talent_aria", &[("hero", hero_txt.as_str()), ("tier", tier_s.as_str()), ("label", lbl.as_str())])
                                    } title=label2
                                        style=move || format!("border-color:{};opacity:{}", if taken.get() { team_var } else { "var(--hairline-strong)" }, if taken.get() { "1" } else { "0.35" })></div>
                                }
                            }).collect_view()}
                        </div>
                    }
                }).collect_view()}
            </div>
        </div>
    })
}

/// Match-owned playhead and one-shot seek from a deep link or a chat clock.
#[derive(Clone, Copy)]
pub(crate) struct ReplayClock {
    pub position: RwSignal<f64>,
    pub seek: RwSignal<Option<f64>>,
}

#[component]
pub(crate) fn Replay2D(
    #[prop(into)] id: String,
    clock: ReplayClock,
    #[prop(optional)] match_data: Option<MatchRes>,
    #[prop(optional)] insights: Option<JsonResource<MatchInsights>>,
) -> impl IntoView {
    let model = {
        let url = format!("/api/matches/{id}/replay2d");
        fetch_reference_json(move || url.clone(), Model::from_json)
    };
    let match_data = match_data.unwrap_or_else(|| {
        let url = format!("/api/matches/{id}");
        fetch_reference(move || url.clone())
    });
    let insights = insights.unwrap_or_else(|| {
        let url = format!("/api/matches/{id}/insights");
        fetch_reference_json(move || url.clone(), MatchInsights::from_json)
    });
    let minimap_anchors = use_minimap_anchors();
    let talents = use_talents();
    let dim = use_dim();

    move || {
        match model.get() {
        None => view! { <crate::loading::LoadingBlock label=i18n::t("loading.replay") shape=crate::loading::Shape::Replay /> }.into_any(),
        Some(Err(_)) => view! { <div class="empty">{i18n::t("replay.unavailable")}</div> }.into_any(),
        Some(Ok(data)) => {
            view! { <Viewer id=id.clone() data=Arc::new(data) match_data=match_data insights=insights minimap_anchors=minimap_anchors talents=talents dim=dim clock=clock /> }.into_any()
        }
    }
    }
}

type MatchRes = LocalResource<Result<Value, String>>;
type AnchorsMap = serde_json::Map<String, Value>;

#[component]
fn Viewer(
    id: String,
    data: Arc<Model>,
    match_data: MatchRes,
    insights: JsonResource<MatchInsights>,
    minimap_anchors: RwSignal<Option<AnchorsMap>>,
    talents: RwSignal<HashMap<String, storm_web_core::herodetail::DimTalent>>,
    dim: RwSignal<storm_web_core::heroes::Dim>,
    clock: ReplayClock,
) -> impl IntoView {
    let duration = data.meta.duration_sec;
    let map = data.meta.map_name.clone();
    let slug = map_slug(&map);
    let fights = Arc::new(data.detect_fights());
    let xp_pts = Arc::new(data.xp_timeline_points(96));

    // Anchor calibration state
    let saved_anchor = {
        let slug = slug.clone();
        Memo::new(move |_| -> Option<Anchor> {
            minimap_anchors.with(|opt| {
                opt.as_ref()
                    .and_then(|a| a.get(&slug))
                    .and_then(Anchor::from_json)
            })
        })
    };
    let live_cal = RwSignal::new(None::<(String, Anchor)>);
    {
        let hook = StoredValue::new_local(Closure::<dyn FnMut(String, JsValue, JsValue)>::new(
            move |slug: String, blue: JsValue, red: JsValue| {
                let pair = |v: &JsValue| -> Option<[f64; 2]> {
                    let a = js_sys::Array::from(v);
                    Some([a.get(0).as_f64()?, a.get(1).as_f64()?])
                };
                if let (Some(blue), Some(red)) = (pair(&blue), pair(&red)) {
                    live_cal.set(Some((
                        slug,
                        Anchor {
                            blue,
                            red,
                            vscale: None,
                        },
                    )));
                }
            },
        ));
        let win = js_sys::global();
        hook.with_value(|c| {
            // i18n-ignore
            let _ = js_sys::Reflect::set(&win, &"__cal".into(), c.as_ref());
        });
        on_cleanup(move || {
            // i18n-ignore
            let _ = js_sys::Reflect::delete_property(&js_sys::global(), &"__cal".into());
            let _ = hook;
        });
    }
    let calibrating = RwSignal::new(false);
    let edit_anchors = RwSignal::new(None::<Anchor>);
    let cal_dragging = RwSignal::new(None::<&'static str>);
    let cal_saved = RwSignal::new(String::new());
    let cal_saving = RwSignal::new(false);
    let cal_ref = NodeRef::<html::Div>::new();
    let revision = crate::reference::use_reference().revision;

    // Pro camera, playback, overlays, telestrator & loop state
    let t = clock.position;
    let playing = RwSignal::new(false);
    let speed = RwSignal::new(1.0_f64);
    let camera = RwSignal::new(Camera::default());
    let cam_mode = RwSignal::new(CamMode::Free);
    let followed = RwSignal::new(None::<i64>);
    let theater = RwSignal::new(false);
    let overlays = RwSignal::new(Overlays::default());
    let draw_tool = RwSignal::new(DrawTool::Off);
    let draw_color = RwSignal::new(DRAW_COLORS[0]);
    let ab_a = RwSignal::new(None::<f64>);
    let ab_b = RwSignal::new(None::<f64>);
    let ab_loop = RwSignal::new(false);
    let clip_start = RwSignal::new(None::<f64>);
    let clip_end = RwSignal::new(None::<f64>);
    let recording = RwSignal::new(false);
    let clip_err = RwSignal::new(None::<String>);
    let redraw = RwSignal::new(0u32);

    let canvas_ref = NodeRef::<html::Canvas>::new();
    let tl_ref = NodeRef::<html::Canvas>::new();
    let feed_ref = NodeRef::<html::Div>::new();

    let strokes: StoredValue<Vec<WorldStroke>, LocalStorage> = StoredValue::new_local(Vec::new());
    let active_stroke: StoredValue<Option<WorldStroke>, LocalStorage> =
        StoredValue::new_local(None);
    let ruler: StoredValue<Option<RulerLine>, LocalStorage> = StoredValue::new_local(None);
    let drag_mode: StoredValue<Option<DragMode>, LocalStorage> = StoredValue::new_local(None);
    let tl_scrubbing = Rc::new(Cell::new(false));
    let render_cache = StoredValue::new_local(RenderCache::default());

    let seek = clock.seek;
    Effect::new(move |_| {
        if let Some(at) = seek.get() {
            playing.set(false);
            t.set(at.clamp(0.0, duration.max(0.0)));
            seek.set(None);
        }
    });

    // Colors & player metadata
    let team_color: [String; 2] = [
        // i18n-ignore
        resolve_color("var(--tm-blue)"),
        // i18n-ignore
        resolve_color("var(--tm-red)"),
    ];
    // i18n-ignore
    let neutral_color = resolve_color("var(--muted-2)");
    let players: Arc<HashMap<i64, PlayerMeta>> = Arc::new(
        data.players
            .iter()
            .map(|p| (p.player_id, p.clone()))
            .collect(),
    );
    let hero_styles = {
        let (data, players) = (data.clone(), players.clone());
        Memo::new(move |_| {
            dim.track();
            let rev = revision.get();
            dim.with_untracked(|d| {
                data.heroes
                    .iter()
                    .map(|track| {
                        let meta = players.get(&track.player_id);
                        let team = usize::from(meta.and_then(|m| m.team) == Some(1));
                        let hero = meta.and_then(|m| m.hero.as_deref());
                        HeroStyle {
                            team,
                            initials: hero.map(crate::ui::initials),
                            icon_url: hero
                                .and_then(|h| d.icon(h).map(|p| portrait_src(p, rev.as_deref()))),
                            ring_color: resolve_color(d.ring_var(hero)),
                        }
                    })
                    .collect::<Vec<_>>()
            })
        })
    };

    // Background image loading
    let bg_aspect = RwSignal::new(1.0_f64);
    let bg_gen = RwSignal::new(0u32);
    let bg: StoredValue<Option<Bg>, LocalStorage> = StoredValue::new_local(None);
    {
        let (map, slug) = (map.clone(), slug.clone());
        if let Ok(img) = web_sys::HtmlImageElement::new() {
            let start_stage = u8::from(!storm_web_core::aggregates::has_map_art(&map));
            let stage = Rc::new(Cell::new(start_stage));
            let urls = [
                format!("/images/minimaps/{slug}.jpg"),
                format!("/images/battlegrounds/{slug}.png"),
            ];
            let (img2, stage2, slug2) = (img.clone(), stage.clone(), slug.clone());
            let on_load = Closure::<dyn FnMut()>::new(move || {
                let _ = bg.try_set_value(Some(Bg {
                    img: img2.clone(),
                    slug: slug2.clone(),
                    minimap: stage2.get() == 0,
                }));
                if img2.natural_width() > 0 && img2.natural_height() > 0 {
                    let _ = bg_aspect.try_set(
                        f64::from(img2.natural_width()) / f64::from(img2.natural_height()),
                    );
                }
                let _ = bg_gen.try_update(|n| *n = n.wrapping_add(1));
                let _ = redraw.try_update(|n| *n += 1);
            });
            let (img3, stage3, urls3) = (img.clone(), stage.clone(), urls.clone());
            let on_error = Closure::<dyn FnMut()>::new(move || {
                if stage3.get() == 0 {
                    stage3.set(1);
                    img3.set_src(&urls3[1]);
                } else {
                    let _ = bg.try_set_value(None);
                    let _ = bg_gen.try_update(|n| *n = n.wrapping_add(1));
                    let _ = redraw.try_update(|n| *n += 1);
                }
            });
            img.set_onload(Some(on_load.as_ref().unchecked_ref()));
            img.set_onerror(Some(on_error.as_ref().unchecked_ref()));
            img.set_src(&urls[start_stage as usize]);
            let handle = StoredValue::new_local((img, on_load, on_error));
            on_cleanup(move || {
                handle.with_value(|(img, _, _)| {
                    img.set_onload(None);
                    img.set_onerror(None);
                });
            });
        }
    }

    // Active anchor helper
    let current_anchor = move || -> Option<Anchor> {
        let cal_on = calibrating.get_untracked();
        let edit = edit_anchors.get_untracked();
        let saved_a = saved_anchor.get_untracked();
        let live = live_cal.get_untracked();
        bg.with_value(|bg| {
            bg.as_ref().filter(|b| b.minimap).and_then(|b| {
                if cal_on && edit.is_some() {
                    edit
                } else {
                    saved_a
                        .or_else(|| live.filter(|(s, _)| *s == b.slug).map(|(_, a)| a))
                        .or_else(|| baked_anchor(&b.slug))
                }
            })
        })
    };

    // Projection & Director target helper
    let director_proj_target = {
        let (data, fights) = (data.clone(), fights.clone());
        move |now: f64, fpid: Option<i64>| -> (f64, f64, f64) {
            let (gx, gy, zoom) = data.director_target(now, &fights, fpid);
            let anchor = current_anchor();
            let proj = render_cache.try_update_value(|cache| {
                bg.with_value(|b| cache.get_projection(&data, b.as_ref(), anchor.as_ref()))
            });
            let (fx, fy) = proj.map(|p| p.map_norm(gx, gy)).unwrap_or((gx, 1.0 - gy));
            (fx, fy, zoom)
        }
    };

    let ease_gen = Arc::new(AtomicU32::new(0));
    let start_cam_ease = {
        let (ease_gen, dpt) = (ease_gen.clone(), director_proj_target.clone());
        move || {
            let my = ease_gen.load(Ordering::Relaxed).wrapping_add(1);
            ease_gen.store(my, Ordering::Relaxed);
            let gen = ease_gen.clone();
            let dpt = dpt.clone();
            raf_loop(move |dt| {
                if gen.load(Ordering::Relaxed) != my || playing.get_untracked() {
                    return false;
                }
                let mode = cam_mode.get_untracked();
                if mode == CamMode::Free {
                    return false;
                }
                let fpid = if mode == CamMode::Follow {
                    followed.get_untracked()
                } else {
                    None
                };
                let (tx, ty, tz) = dpt(t.get_untracked(), fpid);
                let mut target = Camera::new(tx, ty, tz);
                target.clamp();
                let mut cam = camera.get_untracked();
                cam.ease_toward(target.cx, target.cy, target.zoom, dt, 6.0);
                camera.set(cam);
                (cam.cx - target.cx).abs() > 5e-4
                    || (cam.cy - target.cy).abs() > 5e-4
                    || (cam.zoom - target.zoom).abs() > 5e-3
            });
        }
    };

    // Calibration handlers
    let enter_calibration = {
        let slug = slug.clone();
        move |_| {
            let cur = saved_anchor.get_untracked().or_else(|| baked_anchor(&slug));
            edit_anchors.set(Some(match cur {
                Some(c) => Anchor {
                    blue: c.blue,
                    red: c.red,
                    vscale: Some(c.vscale.unwrap_or(1.0)),
                },
                None => Anchor {
                    blue: [0.1, 0.5],
                    red: [0.9, 0.5],
                    vscale: Some(1.0),
                },
            }));
            calibrating.set(true);
            cal_saved.set(String::new());
            camera.set(Camera::default());
            cam_mode.set(CamMode::Free);
        }
    };
    let on_cal_move = move |e: ev::PointerEvent| {
        let (Some(color), Some(el)) = (cal_dragging.get_untracked(), cal_ref.get_untracked())
        else {
            return;
        };
        if !calibrating.get_untracked() {
            return;
        }
        let rect = el.get_bounding_client_rect();
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return;
        }
        let r3 = |n: f64| (n.clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
        let pos = [
            r3((f64::from(e.client_x()) - rect.left()) / rect.width()),
            r3((f64::from(e.client_y()) - rect.top()) / rect.height()),
        ];
        edit_anchors.update(|a| {
            if let Some(a) = a {
                // i18n-ignore
                if color == "blue" {
                    a.blue = pos
                } else {
                    a.red = pos
                }
            }
        });
    };
    let save_calibration = {
        let slug = slug.clone();
        move |_| {
            if cal_saving.get_untracked() {
                return;
            }
            let Some(edit) = edit_anchors.get_untracked() else {
                return;
            };
            let Some(mut all) = minimap_anchors.get_untracked() else {
                cal_saved.set(i18n::t("replay.cal_save_failed"));
                return;
            };
            let mut anchor = serde_json::Map::new();
            // i18n-ignore
            anchor.insert("blue".into(), serde_json::json!(edit.blue));
            // i18n-ignore
            anchor.insert("red".into(), serde_json::json!(edit.red));
            if let Some(vs) = edit.vscale {
                // i18n-ignore
                anchor.insert("vscale".into(), serde_json::json!(vs));
            }
            all.insert(slug.clone(), Value::Object(anchor));
            let body = Value::Object(all.clone()).to_string();
            cal_saving.set(true);
            spawn_local(async move {
                // i18n-ignore
                match net::write("PUT", "/api/admin/minimap-anchors", Some(body), None).await {
                    Ok((s, _)) if (200..300).contains(&s) => {
                        let _ = minimap_anchors.try_set(Some(all));
                        let _ = calibrating.try_set(false);
                        let _ = cal_dragging.try_set(None);
                        let _ = cal_saved.try_set(i18n::t("replay.cal_saved"));
                    }
                    _ => {
                        let _ = cal_saved.try_set(i18n::t("replay.cal_save_failed"));
                    }
                }
                let _ = cal_saving.try_set(false);
            });
        }
    };

    // Talent metadata keyed by player name (handles ARAM mirrors)
    let talent_names = Memo::new(move |_| -> HashMap<(String, i64), TalentInfo> {
        let mut out = HashMap::new();
        match_data.with(|res| {
            let Some(Ok(m)) = res.as_ref() else {
                return;
            };
            // i18n-ignore
            let Some(players) = m.get("players").and_then(Value::as_object) else {
                return;
            };
            talents.with(|dim_talents| {
                for p in players.values() {
                    let (Some(name), Some(picked)) = (
                        // i18n-ignore
                        p.get("name").and_then(Value::as_str),
                        // i18n-ignore
                        p.get("talents").and_then(Value::as_object),
                    ) else {
                        continue;
                    };
                    for tier in 1..=7 {
                        // i18n-ignore
                        let key = format!("Tier{tier}Choice");
                        if let Some(tree) = picked.get(&key).and_then(Value::as_str) {
                            if let Some(dt) = dim_talents.get(tree) {
                                out.insert(
                                    (name.to_string(), tier),
                                    (dt.label().to_string(), dt.icon.clone(), dt.sort),
                                );
                            }
                        }
                    }
                }
            });
        });
        out
    });

    // Review stops, copy moment & kill feed
    let review_data = data.clone();
    let stops = Memo::new(move |_| {
        let insights = insights.get().and_then(Result::ok);
        review_stops(&review_data, insights.as_ref())
    });
    let marker = move |next| stops.with(|times| adjacent_review_stop(times, t.get(), next));
    let jump_stop = move |next| {
        if let Some(time) = marker(next) {
            playing.set(false);
            t.set(time);
        }
    };
    let cast_href = app_href(&format!("/cast?review={id}&moment="));
    let moment_base = StoredValue::new(format!(
        "{}{}",
        net::origin(),
        app_href(&format!("/match/{id}"))
    ));
    let copy_state = RwSignal::new(None::<Result<(), String>>);
    let copy_moment = move |_| {
        let moment = format!(
            // i18n-ignore
            "{}?moment={:.2}",
            moment_base.get_value(),
            t.get_untracked()
        );
        spawn_local(async move {
            let copy = net::copy_text(&moment).await.map_err(|_| moment);
            let _ = copy_state.try_set(Some(copy));
        });
    };
    let rows = Arc::new(feed_rows(&data));
    let hl = {
        let rows = rows.clone();
        Memo::new(move |_| highlight_idx(&rows, t.get()))
    };
    Effect::new(move |_| {
        let idx = hl.get();
        let (Some(container), Some(idx)) = (feed_ref.get(), idx) else {
            return;
        };
        let Some(row) = container
            .children()
            .item(idx as u32)
            .and_then(|r| r.dyn_into::<web_sys::HtmlElement>().ok())
        else {
            return;
        };
        let (top, bottom) = (row.offset_top(), row.offset_top() + row.offset_height());
        if top < container.scroll_top() {
            container.set_scroll_top(top);
        } else if bottom > container.scroll_top() + container.client_height() {
            container.set_scroll_top(bottom - container.client_height());
        }
    });
    let hero_for = {
        let players = players.clone();
        move |pid: Option<i64>| {
            pid.and_then(|p| {
                players
                    .get(&p)
                    .and_then(|m| m.hero.as_deref())
                    .map(|h| dim.with(|d| d.label(h)))
            })
        }
    };
    let row_color = {
        let (players, tc) = (players.clone(), team_color.clone());
        move |row: &FeedRow| -> String {
            let by_team = |team: Option<i64>| match team {
                Some(1) => tc[1].clone(),
                Some(0) => tc[0].clone(),
                // i18n-ignore
                _ => "var(--muted-2)".to_string(),
            };
            match row {
                FeedRow::Objective(o) => by_team(o.team),
                // i18n-ignore
                FeedRow::Event(e) if e.kind == "takedown" => by_team(
                    players
                        .get(&e.victim_player_id.unwrap_or(-1))
                        .and_then(|p| p.team),
                ),
                // i18n-ignore
                FeedRow::Event(e) if e.kind == "structure" => by_team(e.team),
                // i18n-ignore
                FeedRow::Event(_) => "var(--muted-2)".to_string(),
            }
        }
    };

    // Canvas backing dimensions
    let dpr = web_sys::window().map_or(1.0, |w| w.device_pixel_ratio().clamp(1.0, MAX_DPR));
    let logical_dims = move || -> (f64, f64) {
        let (w, h) = calc_dims(bg_aspect.get(), CANVAS_SIZE);
        (f64::from(w), f64::from(h))
    };
    let canvas_dims = move || -> (u32, u32) {
        let max_css = if theater.get() {
            THEATER_CANVAS_MAX
        } else {
            CANVAS_DISPLAY_MAX
        };
        let cap = if theater.get() {
            THEATER_CANVAS_MAX
        } else {
            CANVAS_SIZE
        };
        let backing_max = (max_css * dpr).round().min(cap);
        calc_dims(bg_aspect.get(), backing_max)
    };

    // Playback loop (with auto slow-mo, A-B loop & smooth Director/Follow camera easing)
    let play_gen = Arc::new(AtomicU32::new(0));
    {
        let (play_gen, data, dpt) = (play_gen.clone(), data.clone(), director_proj_target.clone());
        Effect::new(move |_| {
            if !playing.get() {
                return;
            }
            let my = play_gen.load(Ordering::Relaxed).wrapping_add(1);
            play_gen.store(my, Ordering::Relaxed);
            let (gen, data, dpt) = (play_gen.clone(), data.clone(), dpt.clone());
            raf_loop(move |dt| {
                if gen.load(Ordering::Relaxed) != my || !playing.get_untracked() {
                    return false;
                }
                let prev_t = t.get_untracked();
                let eff_spd = effective_speed(
                    speed.get_untracked(),
                    prev_t,
                    &data.deaths,
                    overlays.get_untracked().auto_slowmo,
                );
                let (mut nt, mut going) = advance(prev_t, dt, eff_spd, duration);
                if ab_loop.get_untracked() {
                    if let (Some(a), Some(b)) = (ab_a.get_untracked(), ab_b.get_untracked()) {
                        if a < b && nt >= b {
                            nt = a;
                            going = true;
                        }
                    }
                }
                if (nt - prev_t).abs() > f64::EPSILON {
                    t.set(nt);
                }
                let mode = cam_mode.get_untracked();
                if mode != CamMode::Free {
                    let fpid = if mode == CamMode::Follow {
                        followed.get_untracked()
                    } else {
                        None
                    };
                    let (tx, ty, tz) = dpt(nt, fpid);
                    let mut cam = camera.get_untracked();
                    cam.ease_toward(tx, ty, tz, dt, 4.5);
                    camera.set(cam);
                }
                if !going {
                    playing.set(false);
                }
                going
            });
        });
    }

    // WebM clip / fight export
    let export_gen = Arc::new(AtomicU32::new(0));
    let rec_slot: StoredValue<Option<clip::Recording>, LocalStorage> = StoredValue::new_local(None);
    {
        let (play_gen, export_gen, ease_gen) =
            (play_gen.clone(), export_gen.clone(), ease_gen.clone());
        on_cleanup(move || {
            play_gen.fetch_add(1, Ordering::Relaxed);
            export_gen.fetch_add(1, Ordering::Relaxed);
            ease_gen.fetch_add(1, Ordering::Relaxed);
        });
    }
    let start_export = {
        let (export_gen, data, dpt) = (
            export_gen.clone(),
            data.clone(),
            director_proj_target.clone(),
        );
        let id = id.clone();
        move |cs: f64, ce: f64| {
            if recording.get_untracked() || cs >= ce || !clip::supported() {
                return;
            }
            let Some(canvas) = canvas_ref.get_untracked() else {
                return;
            };
            clip_err.set(None);
            playing.set(false);
            recording.set(true);
            let rec = match clip::Recording::start(&canvas, 30.0) {
                Ok(r) => r,
                Err(e) => {
                    clip_err.set(Some(e));
                    recording.set(false);
                    return;
                }
            };
            rec_slot.set_value(Some(rec));
            t.set(cs);
            let my = export_gen.load(Ordering::Relaxed).wrapping_add(1);
            export_gen.store(my, Ordering::Relaxed);
            let (gen, data, dpt, id) = (export_gen.clone(), data.clone(), dpt.clone(), id.clone());
            raf_loop(move |dt| {
                if gen.load(Ordering::Relaxed) != my {
                    return false;
                }
                let prev = t.get_untracked();
                let eff_spd = effective_speed(
                    speed.get_untracked(),
                    prev,
                    &data.deaths,
                    overlays.get_untracked().auto_slowmo,
                );
                let next = prev + dt * eff_spd;
                let mode = cam_mode.get_untracked();
                if mode != CamMode::Free {
                    let fpid = if mode == CamMode::Follow {
                        followed.get_untracked()
                    } else {
                        None
                    };
                    let (tx, ty, tz) = dpt(next.min(ce), fpid);
                    let mut cam = camera.get_untracked();
                    cam.ease_toward(tx, ty, tz, dt, 4.5);
                    camera.set(cam);
                }
                if next >= ce {
                    t.set(ce);
                    let rec = rec_slot.try_update_value(Option::take).flatten();
                    let id = id.clone();
                    spawn_local(async move {
                        if let Some(rec) = rec {
                            match rec.stop().await {
                                Ok(blob) => {
                                    let fname = format!(
                                        // i18n-ignore
                                        "replay-{id}-{}-{}.webm",
                                        cs.round() as i64,
                                        ce.round() as i64
                                    );
                                    if let Err(e) = clip::download_blob(&blob, &fname) {
                                        let _ = clip_err.try_set(Some(e));
                                    }
                                }
                                Err(e) => {
                                    let _ = clip_err.try_set(Some(e));
                                }
                            }
                        }
                        let _ = recording.try_set(false);
                    });
                    return false;
                }
                t.set(next);
                true
            });
        }
    };
    let can_export = move || {
        clip::supported()
            && matches!((clip_start.get(), clip_end.get()), (Some(a), Some(b)) if a < b)
            && !recording.get()
    };

    // Preload hero portraits
    {
        let data = data.clone();
        Effect::new(move |_| {
            dim.track();
            let rev = revision.get();
            for p in &data.players {
                if let Some(url) = p.hero.as_deref().and_then(|h| {
                    dim.with_untracked(|d| d.icon(h).map(|p| portrait_src(p, rev.as_deref())))
                }) {
                    let _ = load_icon(&url, move || {
                        let _ = redraw.try_update(|n| *n += 1);
                    });
                }
            }
        });
    }

    // Main canvas draw effect
    {
        let (data, fights) = (data.clone(), fights.clone());
        let team_color = team_color.clone();
        let neutral_color = neutral_color.clone();
        Effect::new(move |_| {
            let now = t.get();
            let _ = redraw.get();
            let bgen = bg_gen.get();
            let ov = overlays.get();
            let cam = camera.get();
            let fpid = followed.get();
            let (cal_on, edit) = (calibrating.get(), edit_anchors.get());
            let saved_a = saved_anchor.get();
            let live = live_cal.get();
            hero_styles.track();
            let _ = revision.get();
            let (lw, lh) = logical_dims();
            let _ = canvas_dims();
            let Some(canvas) = canvas_ref.get() else {
                return;
            };
            let in_fight = fights.iter().any(|f| f.is_active(now));
            render_cache.update_value(|cache| {
                let Some(ctx) = cache.main_context(&canvas) else {
                    return;
                };
                let (cw, ch) = (canvas.width(), canvas.height());
                hero_styles.with_untracked(|styles| {
                    bg.with_value(|bg| {
                        let anchor = bg.as_ref().filter(|b| b.minimap).and_then(|b| {
                            if cal_on && edit.is_some() {
                                edit.clone()
                            } else {
                                saved_a
                                    .clone()
                                    .or_else(|| {
                                        live.clone().filter(|(s, _)| *s == b.slug).map(|(_, a)| a)
                                    })
                                    .or_else(|| baked_anchor(&b.slug))
                            }
                        });
                        strokes.with_value(|st| {
                            active_stroke.with_value(|ast| {
                                ruler.with_value(|rul| {
                                    draw_frame(
                                        &ctx,
                                        cache,
                                        cw,
                                        ch,
                                        lw,
                                        lh,
                                        &DrawState {
                                            data: &data,
                                            t: now,
                                            bg: bg.as_ref(),
                                            bg_gen: bgen,
                                            anchor,
                                            camera: cam,
                                            followed_player: fpid,
                                            overlays: ov,
                                            in_fight,
                                            team_color: &team_color,
                                            neutral_color: &neutral_color,
                                            hero_styles: styles,
                                            strokes: st,
                                            active_stroke: ast.as_ref(),
                                            ruler: *rul,
                                            icon_lookup: cached_icon,
                                        },
                                    );
                                });
                            });
                        });
                    });
                });
            });
        });
    }

    // Pro timeline draw effect
    {
        let (data, fights, xp_pts) = (data.clone(), fights.clone(), xp_pts.clone());
        Effect::new(move |_| {
            let now = t.get();
            let loop_rng = if ab_loop.get() {
                match (ab_a.get(), ab_b.get()) {
                    (Some(a), Some(b)) if a < b => Some((a, b)),
                    _ => None,
                }
            } else {
                None
            };
            let Some(canvas) = tl_ref.get() else {
                return;
            };
            let css_w = canvas.get_bounding_client_rect().width().max(260.0);
            let bw = (css_w * dpr).round() as u32;
            let bh = (TIMELINE_CSS_H * dpr).round() as u32;
            if canvas.width() != bw {
                canvas.set_width(bw);
            }
            if canvas.height() != bh {
                canvas.set_height(bh);
            }
            // i18n-ignore
            if let Ok(Some(obj)) = canvas.get_context("2d") {
                if let Ok(ctx) = obj.dyn_into::<web_sys::CanvasRenderingContext2d>() {
                    draw_timeline(&ctx, &data, &fights, &xp_pts, loop_rng, now, (bw, bh));
                }
            }
        });
    }

    // Pointer coordinate helper on main canvas (normalized viewport fractions & logical px)
    let canvas_pt = move |e: &ev::PointerEvent| -> Option<(f64, f64, f64, f64)> {
        let el = canvas_ref.get_untracked()?;
        let rect = el.get_bounding_client_rect();
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return None;
        }
        let nx = ((f64::from(e.client_x()) - rect.left()) / rect.width()).clamp(0.0, 1.0);
        let ny = ((f64::from(e.client_y()) - rect.top()) / rect.height()).clamp(0.0, 1.0);
        let (lw, lh) = logical_dims();
        Some((nx, ny, nx * lw, ny * lh))
    };

    // Wheel zoom-to-cursor
    let on_wheel = move |e: ev::WheelEvent| {
        if calibrating.get_untracked() {
            return;
        }
        let Some(el) = canvas_ref.get_untracked() else {
            return;
        };
        let rect = el.get_bounding_client_rect();
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return;
        }
        e.prevent_default();
        let nx = ((f64::from(e.client_x()) - rect.left()) / rect.width()).clamp(0.0, 1.0);
        let ny = ((f64::from(e.client_y()) - rect.top()) / rect.height()).clamp(0.0, 1.0);
        let factor = if e.delta_y() < 0.0 { 1.25 } else { 0.8 };
        let mut cam = camera.get_untracked();
        cam.zoom_at(cam.zoom * factor, nx, ny);
        cam_mode.set(CamMode::Free);
        camera.set(cam);
    };

    let on_pointer_down = move |e: ev::PointerEvent| {
        if calibrating.get_untracked() || e.button() != 0 {
            return;
        }
        let Some((nx, ny, lx, ly)) = canvas_pt(&e) else {
            return;
        };
        let (lw, lh) = logical_dims();
        let cam = camera.get_untracked();
        if let Some(el) = canvas_ref.get_untracked() {
            let _ = el.set_pointer_capture(e.pointer_id());
        }
        // Minimap PiP click/drag jump
        if let Some(pr) = pip_rect(lw, lh, cam.zoom, overlays.get_untracked().pip) {
            if let Some((fx, fy)) = pip_hit_test(pr, lx, ly) {
                let mut next = cam;
                next.cx = fx;
                next.cy = fy;
                next.clamp();
                cam_mode.set(CamMode::Free);
                camera.set(next);
                drag_mode.set_value(Some(DragMode::Pip));
                return;
            }
        }
        let tool = draw_tool.get_untracked();
        let (mx, my) = cam.screen_to_map(lx, ly, lw, lh);
        if e.shift_key() || tool == DrawTool::Ruler {
            ruler.set_value(Some(((mx, my), (mx, my))));
            drag_mode.set_value(Some(DragMode::Ruler));
            redraw.update(|n| *n += 1);
            return;
        }
        if let Some(st_tool) = stroke_tool_of(tool) {
            active_stroke.set_value(Some(WorldStroke::new(
                st_tool,
                draw_color.get_untracked(),
                (mx, my),
            )));
            drag_mode.set_value(Some(DragMode::Draw));
            redraw.update(|n| *n += 1);
            return;
        }
        drag_mode.set_value(Some(DragMode::Pan {
            last_nx: nx,
            last_ny: ny,
            start_x: f64::from(e.client_x()),
            start_y: f64::from(e.client_y()),
            moved: false,
        }));
    };

    let on_pointer_move = move |e: ev::PointerEvent| {
        let Some(mode) = drag_mode.get_value() else {
            return;
        };
        let Some((nx, ny, lx, ly)) = canvas_pt(&e) else {
            return;
        };
        let (lw, lh) = logical_dims();
        let cam = camera.get_untracked();
        match mode {
            DragMode::Pip => {
                if let Some(pr) = pip_rect(lw, lh, cam.zoom, overlays.get_untracked().pip) {
                    if let Some((fx, fy)) = pip_hit_test(pr, lx, ly) {
                        let mut next = cam;
                        next.cx = fx;
                        next.cy = fy;
                        next.clamp();
                        camera.set(next);
                    }
                }
            }
            DragMode::Ruler => {
                let (mx, my) = cam.screen_to_map(lx, ly, lw, lh);
                ruler.update_value(|r| {
                    if let Some((_, p1)) = r {
                        *p1 = (mx, my);
                    }
                });
                redraw.update(|n| *n += 1);
            }
            DragMode::Draw => {
                let (mx, my) = cam.screen_to_map(lx, ly, lw, lh);
                active_stroke.update_value(|s| {
                    if let Some(st) = s {
                        st.push_point((mx, my));
                    }
                });
                redraw.update(|n| *n += 1);
            }
            DragMode::Pan {
                last_nx,
                last_ny,
                start_x,
                start_y,
                mut moved,
            } => {
                let dist =
                    (f64::from(e.client_x()) - start_x).hypot(f64::from(e.client_y()) - start_y);
                if dist > DRAG_CLICK_PX {
                    moved = true;
                }
                if moved && cam.zoom > 1.01 {
                    let mut next = cam;
                    next.pan_by(last_nx - nx, last_ny - ny);
                    cam_mode.set(CamMode::Free);
                    camera.set(next);
                }
                drag_mode.set_value(Some(DragMode::Pan {
                    last_nx: nx,
                    last_ny: ny,
                    start_x,
                    start_y,
                    moved,
                }));
            }
        }
    };

    let on_pointer_up = {
        let data = data.clone();
        let start_ease = start_cam_ease.clone();
        move |e: ev::PointerEvent| {
            let Some(mode) = drag_mode.try_update_value(Option::take).flatten() else {
                return;
            };
            match mode {
                DragMode::Draw => {
                    if let Some(st) = active_stroke.try_update_value(Option::take).flatten() {
                        if st.is_valid() {
                            strokes.update_value(|list| list.push(st));
                        }
                    }
                    redraw.update(|n| *n += 1);
                }
                DragMode::Pan { moved: false, .. } => {
                    if let Some((_, _, lx, ly)) = canvas_pt(&e) {
                        let (lw, lh) = logical_dims();
                        let anchor = current_anchor();
                        let Some(proj) = render_cache.try_update_value(|cache| {
                            bg.with_value(|b| {
                                cache.get_projection(&data, b.as_ref(), anchor.as_ref())
                            })
                        }) else {
                            return;
                        };
                        if let Some(pid) = hit_test_hero(
                            &data,
                            proj,
                            camera.get_untracked(),
                            t.get_untracked(),
                            (lw, lh),
                            (lx, ly),
                        ) {
                            if followed.get_untracked() == Some(pid) {
                                followed.set(None);
                                if cam_mode.get_untracked() == CamMode::Follow {
                                    cam_mode.set(CamMode::Free);
                                }
                            } else {
                                followed.set(Some(pid));
                                cam_mode.set(CamMode::Follow);
                                start_ease();
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    };

    // Timeline scrub handlers
    let scrub_from_event = move |e: &ev::PointerEvent| {
        if recording.get_untracked() {
            return;
        }
        let Some(el) = tl_ref.get_untracked() else {
            return;
        };
        let rect = el.get_bounding_client_rect();
        if rect.width() <= 0.0 {
            return;
        }
        let frac = ((f64::from(e.client_x()) - rect.left()) / rect.width()).clamp(0.0, 1.0);
        playing.set(false);
        t.set(frac * duration);
    };
    let tl_down = {
        let scrub = tl_scrubbing.clone();
        move |e: ev::PointerEvent| {
            if let Some(el) = tl_ref.get_untracked() {
                let _ = el.set_pointer_capture(e.pointer_id());
            }
            scrub.set(true);
            scrub_from_event(&e);
        }
    };
    let tl_move = {
        let scrub = tl_scrubbing.clone();
        move |e: ev::PointerEvent| {
            if scrub.get() {
                scrub_from_event(&e);
            }
        }
    };
    let tl_up = {
        let scrub = tl_scrubbing.clone();
        move |_: ev::PointerEvent| scrub.set(false)
    };

    // Keyboard shortcuts (strictly guarded against inputs/modifiers)
    let key_handle = window_event_listener(ev::keydown, move |e: web_sys::KeyboardEvent| {
        if e.ctrl_key() || e.meta_key() || e.alt_key() || event_is_editable(e.target()) {
            return;
        }
        let step = if e.shift_key() { 5.0 } else { 1.0 };
        match e.key().as_str() {
            // i18n-ignore
            " " => {
                if !recording.get_untracked() {
                    e.prevent_default();
                    playing.update(|p| *p = !*p);
                }
            }
            // i18n-ignore
            "ArrowLeft" | "," => {
                if !recording.get_untracked() {
                    e.prevent_default();
                    playing.set(false);
                    t.update(|v| *v = (*v - step).max(0.0));
                }
            }
            // i18n-ignore
            "ArrowRight" | "." => {
                if !recording.get_untracked() {
                    e.prevent_default();
                    playing.set(false);
                    t.update(|v| *v = (*v + step).min(duration));
                }
            }
            // i18n-ignore
            "r" | "R" => {
                cam_mode.set(CamMode::Free);
                camera.set(Camera::default());
            }
            // i18n-ignore
            "t" | "T" => theater.update(|on| *on = !*on),
            // i18n-ignore
            "Escape" => {
                if theater.get_untracked() {
                    theater.set(false);
                } else if draw_tool.get_untracked() != DrawTool::Off {
                    draw_tool.set(DrawTool::Off);
                    ruler.set_value(None);
                    redraw.update(|n| *n += 1);
                }
            }
            // i18n-ignore
            "l" | "L" => {
                if matches!((ab_a.get_untracked(), ab_b.get_untracked()), (Some(a), Some(b)) if a < b)
                {
                    ab_loop.update(|on| *on = !*on);
                }
            }
            // i18n-ignore
            "+" | "=" => {
                let mut cam = camera.get_untracked();
                cam.zoom_at((cam.zoom * 1.4).min(MAX_ZOOM), 0.5, 0.5);
                cam_mode.set(CamMode::Free);
                camera.set(cam);
            }
            // i18n-ignore
            "-" | "_" => {
                let mut cam = camera.get_untracked();
                cam.zoom_at((cam.zoom / 1.4).max(MIN_ZOOM), 0.5, 0.5);
                cam_mode.set(CamMode::Free);
                camera.set(cam);
            }
            // i18n-ignore
            "1" | "2" | "4" | "8" => {
                let z = e.key().parse::<f64>().unwrap_or(1.0);
                let mut cam = camera.get_untracked();
                cam.zoom_at(z, 0.5, 0.5);
                cam_mode.set(CamMode::Free);
                camera.set(cam);
            }
            _ => {}
        }
    });
    on_cleanup(move || key_handle.remove());

    // Hero sidebar rows (clickable for Follow + live respawn timer)
    let hero_rows = |team: i64| {
        let data_ref = data.clone();
        data.players
            .iter()
            .filter(|p| p.team == Some(team))
            .map(|p| {
                let pid = p.player_id;
                let hero_key = p.hero.clone();
                let name = p.name.clone().unwrap_or_else(|| "—".to_string());
                let data_r = data_ref.clone();
                let ease = start_cam_ease.clone();
                let on_click = move |_| {
                    if followed.get_untracked() == Some(pid) {
                        followed.set(None);
                        if cam_mode.get_untracked() == CamMode::Follow {
                            cam_mode.set(CamMode::Free);
                        }
                    } else {
                        followed.set(Some(pid));
                        cam_mode.set(CamMode::Follow);
                        ease();
                    }
                };
                view! {
                    <button type="button" class=move || if followed.get() == Some(pid) { "r2d-hero-row on" } else { "r2d-hero-row" }
                        title=i18n::t("replay.cam_follow_hint") on:click=on_click>
                        <Avatar hero=p.hero.clone() size=18 />
                        <span style="font-size:11px;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">{name}</span>
                        <span class="muted" style="font-size:10px">{move || hero_key.as_deref().map(|h| dim.with(|d| d.label(h)))}</span>
                        {move || {
                            let now = t.get();
                            let track = data_r.heroes.iter().find(|h| h.player_id == pid)?;
                            let rem = data_r.respawn_remaining(track, now)?;
                            let sec = rem.ceil().max(0.0).to_string();
                            Some(view! { <span class="r2d-respawn">{i18n::t_args("replay.hud_respawn", &[("sec", sec.as_str())])}</span> })
                        }}
                    </button>
                }
            })
            .collect_view()
    };
    let (blue_rows, red_rows) = (hero_rows(0), hero_rows(1));

    // Kill feed buttons
    let feed_buttons = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let (row_aria, row_lbl) = (row.clone(), row.clone());
            let (hf_aria, hf_lbl) = (hero_for.clone(), hero_for.clone());
            let aria = move || match &row_aria {
                FeedRow::Objective(o) => objective_aria_label(o),
                FeedRow::Event(e) => feed_aria_label(e, &hf_aria),
            };
            let label = move || match &row_lbl {
                FeedRow::Objective(o) => objective_label(o),
                FeedRow::Event(e) => feed_label(e, &hf_lbl),
            };
            let color = row_color(row);
            let (c2, tt) = (color.clone(), row.t());
            view! {
                <button type="button" class=move || if hl.get() == Some(i) { "r2d-feed-btn on" } else { "r2d-feed-btn" }
                    aria-label=aria
                    style=move || if hl.get() == Some(i) { format!("border-color:{c2}") } else { String::new() }
                    on:click=move |_| { playing.set(false); t.set(tt); }>
                    <span style=format!("color:{color}")>{label}</span>
                    <span class="mono muted" style="font-size:10px;flex-shrink:0">{fmt_clock(tt)}</span>
                </button>
            }
        })
        .collect_view();

    // Fights strip pills
    let fight_pills = {
        let fights = fights.clone();
        let (dpt, ease, start_exp) = (
            director_proj_target.clone(),
            start_cam_ease.clone(),
            start_export.clone(),
        );
        fights
            .iter()
            .cloned()
            .enumerate()
            .map(move |(idx, f)| {
                let (dpt, dpt2, ease, start_exp) = (
                    dpt.clone(),
                    dpt.clone(),
                    ease.clone(),
                    start_exp.clone(),
                );
                let (f_jump, f_exp) = (f.clone(), f.clone());
                let label = format!(
                    // i18n-ignore
                    "{} · {}s · {}-{}",
                    fmt_clock(f.start_t),
                    f.duration().round() as i64,
                    f.team_kills(0),
                    f.team_kills(1)
                );
                let aria = format!("{} #{}", i18n::t("replay.fight_title"), idx + 1);
                view! {
                    <div class=move || if f.is_active(t.get()) { "r2d-fight on" } else { "r2d-fight" }>
                        <button type="button" class="r2d-fight-jump" aria-label=aria
                            disabled=move || recording.get()
                            on:click=move |_| {
                                playing.set(false);
                                followed.set(None);
                                cam_mode.set(CamMode::Director);
                                t.set(f_jump.start_t);
                                let (fx, fy, fz) = dpt(f_jump.peak_t, None);
                                camera.set(Camera::new(fx, fy, fz));
                                ease();
                            }>
                            <span class="mono">{label}</span>
                        </button>
                        {clip::supported().then(|| view! {
                            <button type="button" class="r2d-fight-exp"
                                title=i18n::t("replay.fight_export")
                                aria-label=i18n::t("replay.fight_export")
                                disabled=move || recording.get()
                                on:click=move |_| {
                                    followed.set(None);
                                    cam_mode.set(CamMode::Director);
                                    clip_start.set(Some(f_exp.start_t));
                                    clip_end.set(Some(f_exp.end_t));
                                    let (fx, fy, fz) = dpt2(f_exp.peak_t, None);
                                    camera.set(Camera::new(fx, fy, fz));
                                    start_exp(f_exp.start_t, f_exp.end_t);
                                }>{i18n::t("replay.fight_export")}</button>
                        })}
                    </div>
                }
            })
            .collect_view()
    };
    let has_fights = !fights.is_empty();
    let warnings = data.warnings.clone();
    let export_manual = start_export.clone();
    let set_cam_mode_ease = start_cam_ease.clone();

    view! {
        <div class=move || if theater.get() { "card r2d-card r2d-theater" } else { "card r2d-card" }>
            {(!warnings.is_empty()).then(|| view! {
                <div style="margin-bottom:8px">
                    {warnings.iter().map(|w| view! { <div class="r2d-warn">{format!("⚠️ {w}")}</div> }).collect_view()} // i18n-ignore
                </div>
            })}

            <div class="r2d-layout">
                <div class="r2d-main">
                    <div node_ref=cal_ref
                        class=move || {
                            if draw_tool.get() != DrawTool::Off {
                                "r2d-viewport r2d-tool-draw"
                            } else {
                                "r2d-viewport r2d-tool-pan"
                            }
                        }
                        on:pointermove=on_cal_move
                        on:pointerup=move |_| cal_dragging.set(None)
                        on:pointerleave=move |_| cal_dragging.set(None)
                        style=move || {
                            let (w, h) = canvas_dims();
                            let ar = f64::from(w) / f64::from(h.max(1));
                            format!("aspect-ratio:{w}/{h};--r2d-ar:{ar:.3}")
                        }>
                        <canvas node_ref=canvas_ref
                            width=move || canvas_dims().0
                            height=move || canvas_dims().1
                            on:wheel=on_wheel
                            on:pointerdown=on_pointer_down
                            on:pointermove=on_pointer_move
                            on:pointerup=on_pointer_up
                            on:dblclick=move |_| { cam_mode.set(CamMode::Free); camera.set(Camera::default()); }></canvas>
                        {move || theater.get().then(|| view! {
                            <button type="button" class="pill on r2d-theater-exit"
                                aria-label=i18n::t("replay.cam_theater_exit")
                                on:click=move |_| theater.set(false)>{i18n::t("replay.cam_theater_exit")}</button>
                        })}
                        // i18n-ignore
                        {move || (calibrating.get() && edit_anchors.get().is_some()).then(|| ["blue", "red"].into_iter().map(|color| {
                            // i18n-ignore
                            let is_blue = color == "blue";
                            let title = if is_blue { i18n::t("replay.cal_core_blue") } else { i18n::t("replay.cal_core_red") };
                            let pos = move || edit_anchors.get().map(|a| if is_blue { a.blue } else { a.red }).unwrap_or([0.0, 0.0]);
                            let cls = move || {
                                // i18n-ignore
                                if is_blue {
                                    // i18n-ignore
                                    if cal_dragging.get() == Some(color) { "r2d-cal-dot blue grabbing" } else { "r2d-cal-dot blue grab" }
                                } else {
                                    // i18n-ignore
                                    if cal_dragging.get() == Some(color) { "r2d-cal-dot red grabbing" } else { "r2d-cal-dot red grab" }
                                }
                            };
                            view! {
                                <div title=title class=cls
                                    on:pointerdown=move |e: ev::PointerEvent| { e.prevent_default(); cal_dragging.set(Some(color)); }
                                    style=move || format!("left:{}%;top:{}%", pos()[0] * 100.0, pos()[1] * 100.0)></div>
                            }
                        }).collect_view())}
                    </div>

                    // Camera & View Toolbar
                    <div class="r2d-toolbar">
                        <div class="r2d-grp">
                            <button type="button" class=move || pill_cls(cam_mode.get() == CamMode::Free)
                                on:click=move |_| cam_mode.set(CamMode::Free)>{i18n::t("replay.cam_free")}</button>
                            <button type="button" class=move || pill_cls(cam_mode.get() == CamMode::Director)
                                on:click={ let e = set_cam_mode_ease.clone(); move |_| { cam_mode.set(CamMode::Director); e(); } }>{i18n::t("replay.cam_director")}</button>
                            <button type="button" class=move || pill_cls(cam_mode.get() == CamMode::Follow)
                                title=i18n::t("replay.cam_follow_hint")
                                on:click={ let e = set_cam_mode_ease.clone(); move |_| { cam_mode.set(CamMode::Follow); e(); } }>{i18n::t("replay.cam_follow")}</button>
                        </div>
                        <div class="r2d-grp">
                            {ZOOM_PRESETS.into_iter().map(|z| {
                                let lbl = format!("{z:.0}×");
                                view! {
                                    <button type="button"
                                        class=move || pill_cls((camera.get().zoom - z).abs() < 0.08)
                                        on:click=move |_| {
                                            let mut cam = camera.get_untracked();
                                            cam.zoom_at(z, 0.5, 0.5);
                                            cam_mode.set(CamMode::Free);
                                            camera.set(cam);
                                        }>{lbl}</button>
                                }
                            }).collect_view()}
                            <button type="button" class="pill" aria-label=i18n::t("replay.cam_zoom_reset")
                                on:click=move |_| { cam_mode.set(CamMode::Free); camera.set(Camera::default()); }>{i18n::t("replay.cam_zoom_reset")}</button>
                        </div>
                        <div class="r2d-grp">
                            <button type="button" class=move || pill_cls(overlays.get().pip)
                                on:click=move |_| overlays.update(|o| o.pip = !o.pip)>{i18n::t("replay.cam_pip")}</button>
                            <button type="button" class=move || pill_cls(theater.get())
                                on:click=move |_| theater.update(|on| *on = !*on)>
                                {move || if theater.get() { i18n::t("replay.cam_theater_exit") } else { i18n::t("replay.cam_theater") }}
                            </button>
                            {move || if !calibrating.get() {
                                view! { <button type="button" class="pill" aria-label=i18n::t("replay.cal_aria") on:click=enter_calibration.clone()>{i18n::t("replay.cal_button")}</button> }.into_any()
                            } else {
                                let save = save_calibration.clone();
                                view! {
                                    <label class="r2d-row">
                                        {i18n::t("replay.cal_vertical")}
                                        <input type="range" min="0.5" max="1.6" step="0.02" aria-label=i18n::t("replay.cal_vertical_aria") style="width:90px"
                                            prop:value=move || edit_anchors.get().and_then(|a| a.vscale).unwrap_or(1.0).to_string()
                                            on:input=move |e| { let v = event_target_value(&e).parse::<f64>().unwrap_or(1.0); edit_anchors.update(|a| if let Some(a) = a { a.vscale = Some(v) }); } />
                                    </label>
                                    <button type="button" class="pill on" aria-label=i18n::t("replay.cal_save_aria")
                                        disabled=move || cal_saving.get() || minimap_anchors.with(Option::is_none)
                                        on:click=save>{i18n::t("common.save")}</button>
                                    <button type="button" class="pill" aria-label=i18n::t("replay.cal_cancel_aria") on:click=move |_| { calibrating.set(false); cal_dragging.set(None); }>{i18n::t("replay.cancel")}</button>
                                }.into_any()
                            }}
                            {move || { let s = cal_saved.get(); (!s.is_empty()).then(|| view! { <span class="muted">{s}</span> }) }}
                        </div>
                    </div>
                    {move || calibrating.get().then(|| view! { <div class="muted" style="font-size:11px;margin-top:4px">{i18n::t("replay.cal_hint")}</div> })}
                </div>

                <div class="r2d-side">
                    <p class="cap" style="margin:0 0 6px">{i18n::t("nav.players")}</p>
                    <div style="margin-bottom:8px"><span class="tm-blue" style="font-size:10px">{i18n::t("card.blue_team")}</span>{blue_rows}</div>
                    <div><span class="tm-red" style="font-size:10px">{i18n::t("card.red_team")}</span>{red_rows}</div>
                </div>

                <div class="r2d-feed-col">
                    <p class="cap" style="margin:0 0 6px">{i18n::t("replay.kill_feed")}</p>
                    <div node_ref=feed_ref class="r2d-feed">{feed_buttons}</div>
                </div>
            </div>

            // Pro Interactive Timeline Canvas
            <div class="r2d-tl-wrap">
                <canvas node_ref=tl_ref class="r2d-tl"
                    role="slider" tabindex="0"
                    aria-label=i18n::t("replay.time_aria")
                    aria-valuemin="0"
                    aria-valuemax=duration.to_string()
                    aria-valuenow=move || format!("{:.1}", t.get())
                    aria-valuetext=move || fmt_clock(t.get())
                    on:pointerdown=tl_down
                    on:pointermove=tl_move
                    on:pointerup=tl_up.clone()
                    on:pointercancel=tl_up></canvas>
            </div>

            // Transport + A-B loop
            <div class="r2d-transport">
                <button type="button" class="pill on"
                    aria-label=move || if playing.get() { i18n::t("replay.pause") } else { i18n::t("replay.play") }
                    disabled=move || recording.get()
                    on:click=move |_| playing.update(|p| *p = !*p)
                    style="min-width:32px;text-align:center">{move || if playing.get() { "⏸" } else { "▶" }}</button>
                <button type="button" class="pill" aria-label=i18n::t("replay.step_back") disabled=move || recording.get()
                    on:click=move |_| { playing.set(false); t.update(|v| *v = (*v - 1.0).max(0.0)); }>{"<"}</button>
                <button type="button" class="pill" aria-label=i18n::t("replay.step_fwd") disabled=move || recording.get()
                    on:click=move |_| { playing.set(false); t.update(|v| *v = (*v + 1.0).min(duration)); }>{">"}</button>
                <select class="r2d-speed" aria-label=i18n::t("replay.speed_aria") disabled=move || recording.get()
                    prop:value=move || speed.get().to_string()
                    on:change=move |e| speed.set(event_target_value(&e).parse().unwrap_or(1.0))>
                    {SPEEDS.iter().map(|s| { let s = *s; view! { <option value=s.to_string() selected=move || speed.get() == s>{format!("{s}×")}</option> } }).collect_view()}
                </select>
                <button type="button" class=move || pill_cls(overlays.get().auto_slowmo)
                    on:click=move |_| overlays.update(|o| o.auto_slowmo = !o.auto_slowmo)>{i18n::t("replay.ov_slowmo")}</button>
                <span class="mono muted r2d-clock">{move || format!("{} / {}", fmt_clock(t.get()), fmt_clock(duration))}</span>
                <div class="r2d-grp">
                    <button type="button" class="pill" on:click=move |_| ab_a.set(Some(t.get_untracked()))>{i18n::t("replay.fight_ab_set_a")}</button>
                    <button type="button" class="pill" on:click=move |_| ab_b.set(Some(t.get_untracked()))>{i18n::t("replay.fight_ab_set_b")}</button>
                    <button type="button" class=move || pill_cls(ab_loop.get())
                        disabled=move || !matches!((ab_a.get(), ab_b.get()), (Some(a), Some(b)) if a < b)
                        on:click=move |_| ab_loop.update(|on| *on = !*on)>{i18n::t("replay.fight_ab_loop")}</button>
                    <button type="button" class="pill"
                        disabled=move || ab_a.get().is_none() && ab_b.get().is_none()
                        on:click=move |_| { ab_a.set(None); ab_b.set(None); ab_loop.set(false); }>{i18n::t("replay.fight_ab_clear")}</button>
                </div>
            </div>

            // Fights Strip
            <div class="r2d-row" style="margin-top:8px">
                <span class="cap" style="font-size:10px;margin:0">{i18n::t("replay.fight_title")}</span>
                {if has_fights {
                    view! { <div class="r2d-fights">{fight_pills}</div> }.into_any()
                } else {
                    view! { <span class="muted">{i18n::t("replay.fight_none")}</span> }.into_any()
                }}
            </div>

            // Collapsible Overlays & Telestrator Drawer
            <details class="r2d-drawer">
                <summary>{format!("{} · {}", i18n::t("replay.ov_title"), i18n::t("replay.draw_title"))}</summary>
                <div class="r2d-drawer-body">
                    <div class="r2d-row">
                        <span class="cap" style="font-size:10px;margin:0">{i18n::t("replay.ov_title")}</span>
                        <button type="button" class=move || pill_cls(overlays.get().minions)
                            on:click=move |_| overlays.update(|o| o.minions = !o.minions)>{i18n::t("replay.minions_camps")}</button>
                        <button type="button" class=move || pill_cls(overlays.get().ranges)
                            on:click=move |_| overlays.update(|o| o.ranges = !o.ranges)>{i18n::t("replay.ov_ranges")}</button>
                        <button type="button" class=move || pill_cls(overlays.get().spacing)
                            on:click=move |_| overlays.update(|o| o.spacing = !o.spacing)>{i18n::t("replay.ov_spacing")}</button>
                        <button type="button" class=move || pill_cls(overlays.get().pings)
                            on:click=move |_| overlays.update(|o| o.pings = !o.pings)>{i18n::t("replay.ov_pings")}</button>
                        <button type="button" class=move || pill_cls(overlays.get().chat)
                            on:click=move |_| overlays.update(|o| o.chat = !o.chat)>{i18n::t("replay.ov_chat")}</button>
                        <button type="button" class=move || pill_cls(overlays.get().vectors)
                            on:click=move |_| overlays.update(|o| o.vectors = !o.vectors)>{i18n::t("replay.ov_vectors")}</button>
                    </div>
                    <div class="r2d-row">
                        <span class="muted">{i18n::t("replay.ov_trails")}</span>
                        <button type="button" class=move || pill_cls(overlays.get().trails_sec == 0.0)
                            on:click=move |_| overlays.update(|o| o.trails_sec = 0.0)>{i18n::t("replay.ov_trails_off")}</button>
                        <button type="button" class=move || pill_cls(overlays.get().trails_sec == 5.0)
                            on:click=move |_| overlays.update(|o| o.trails_sec = 5.0)>{i18n::t("replay.ov_trails_5s")}</button>
                        <button type="button" class=move || pill_cls(overlays.get().trails_sec == 30.0)
                            on:click=move |_| overlays.update(|o| o.trails_sec = 30.0)>{i18n::t("replay.ov_trails_30s")}</button>
                        <span class="muted" style="margin-left:6px">{i18n::t("replay.ov_fog")}</span>
                        <button type="button" class=move || pill_cls(overlays.get().fog == FogMode::Off)
                            on:click=move |_| overlays.update(|o| o.fog = FogMode::Off)>{i18n::t("replay.ov_fog_off")}</button>
                        <button type="button" class=move || pill_cls(overlays.get().fog == FogMode::Blue)
                            on:click=move |_| overlays.update(|o| o.fog = FogMode::Blue)>{i18n::t("replay.ov_fog_blue")}</button>
                        <button type="button" class=move || pill_cls(overlays.get().fog == FogMode::Red)
                            on:click=move |_| overlays.update(|o| o.fog = FogMode::Red)>{i18n::t("replay.ov_fog_red")}</button>
                    </div>
                    <div class="r2d-row">
                        <span class="cap" style="font-size:10px;margin:0">{i18n::t("replay.draw_title")}</span>
                        <button type="button" class=move || pill_cls(draw_tool.get() == DrawTool::Off)
                            on:click=move |_| { draw_tool.set(DrawTool::Off); ruler.set_value(None); redraw.update(|n| *n += 1); }>{i18n::t("replay.draw_off")}</button>
                        <button type="button" class=move || pill_cls(draw_tool.get() == DrawTool::Pen)
                            on:click=move |_| draw_tool.set(DrawTool::Pen)>{i18n::t("replay.draw_pen")}</button>
                        <button type="button" class=move || pill_cls(draw_tool.get() == DrawTool::Arrow)
                            on:click=move |_| draw_tool.set(DrawTool::Arrow)>{i18n::t("replay.draw_arrow")}</button>
                        <button type="button" class=move || pill_cls(draw_tool.get() == DrawTool::Circle)
                            on:click=move |_| draw_tool.set(DrawTool::Circle)>{i18n::t("replay.draw_circle")}</button>
                        <button type="button" class=move || pill_cls(draw_tool.get() == DrawTool::Ruler)
                            title=i18n::t("replay.ov_ruler_hint")
                            on:click=move |_| draw_tool.set(DrawTool::Ruler)>{i18n::t("replay.ov_ruler")}</button>
                        {DRAW_COLORS.into_iter().map(|col| view! {
                            <button type="button" aria-label=col
                                class=move || if draw_color.get() == col { "r2d-swatch on" } else { "r2d-swatch" }
                                style=format!("background:{col}")
                                on:click=move |_| draw_color.set(col)></button>
                        }).collect_view()}
                        <button type="button" class="pill" on:click=move |_| {
                            strokes.update_value(|s| { s.pop(); });
                            redraw.update(|n| *n += 1);
                        }>{i18n::t("replay.draw_undo")}</button>
                        <button type="button" class="pill" on:click=move |_| {
                            strokes.update_value(Vec::clear);
                            ruler.set_value(None);
                            redraw.update(|n| *n += 1);
                        }>{i18n::t("replay.draw_clear")}</button>
                    </div>
                </div>
            </details>

            // Review / Share / Clip Export
            <div class="r2d-row" style="margin-top:8px">
                <button type="button" class="pill" disabled=move || recording.get() || marker(false).is_none()
                    on:click=move |_| jump_stop(false)>{i18n::t("replay.previous_event")}</button>
                <button type="button" class="pill" disabled=move || recording.get() || marker(true).is_none()
                    on:click=move |_| jump_stop(true)>{i18n::t("replay.next_event")}</button>
                <button type="button" class="pill" on:click=copy_moment>{i18n::t("replay.copy_moment")}</button>
                <a class="pill" href=move || format!("{cast_href}{}", t.get())>{i18n::t("nexus.cast_review")}</a>
                <span role="status" class="muted">{move || copy_state.with(|copy| copy.as_ref().map(|copied| {
                    if copied.is_ok() { i18n::t("replay.copied_moment") } else { i18n::t("replay.copy_failed") }
                }))}</span>
                {move || copy_state.get().and_then(Result::err).map(|url| view! {
                    <input readonly class="ds-input" aria-label=i18n::t("replay.moment_url") value=url />
                })}
            </div>
            <div class="r2d-row" style="margin-top:8px">
                <span class="cap" style="font-size:10px;margin:0">{i18n::t("replay.clip_export")}</span>
                <button type="button" class="pill" aria-label=i18n::t("replay.clip_in_aria") disabled=move || recording.get()
                    on:click=move |_| clip_start.set(Some(t.get_untracked()))>{i18n::t("replay.clip_in")}</button>
                <button type="button" class="pill" aria-label=i18n::t("replay.clip_out_aria") disabled=move || recording.get()
                    on:click=move |_| clip_end.set(Some(t.get_untracked()))>{i18n::t("replay.clip_out")}</button>
                <span class="mono muted" style="font-size:11px">
                    {move || match (clip_start.get(), clip_end.get()) {
                        (Some(a), Some(b)) => format!("{}–{}", fmt_clock(a), fmt_clock(b)),
                        _ => i18n::t("replay.clip_no_range"),
                    }}
                </span>
                {move || match (clip_start.get(), clip_end.get()) {
                    (Some(a), Some(b)) if a < b => {
                        let fs = clip_frames(a, b, 30.0).to_string();
                        Some(view! { <span class="muted" style="font-size:10px">{i18n::t_args("replay.clip_frames", &[("count", fs.as_str())])}</span> })
                    }
                    _ => None,
                }}
                <button type="button" class="pill on" aria-label=i18n::t("replay.clip_export_aria")
                    disabled=move || !can_export()
                    title=if clip::supported() { None } else { Some(i18n::t("replay.clip_unsupported")) }
                    on:click=move |_| {
                        if let (Some(a), Some(b)) = (clip_start.get_untracked(), clip_end.get_untracked()) {
                            export_manual(a, b);
                        }
                    }>{i18n::t("replay.clip_export_btn")}</button>
                {move || recording.get().then(|| view! {
                    <span role="status" aria-label=i18n::t("replay.clip_recording_aria") class="r2d-rec">
                        <crate::loading::ActivityText label=i18n::t("loading.clip") />
                    </span>
                })}
                {move || clip_err.get().map(|e| view! { <span role="alert" class="r2d-err">{e}</span> })}
            </div>

            <div class="r2d-shortcuts">{i18n::t("replay.hud_shortcuts")}</div>
            <TalentStrip2D data=data.clone() t=t talent_names=talent_names />
        </div>
    }
}
