//! "Replay 2D" tab of a match: loads the viewer model (positions normalised to [0, 1]) once, then scrubs entirely on the
//! client (`sample_at(t)` is pure). Port of `web/src/components/Replay2D.tsx` and `TalentStrip2D.tsx`.
//! `window.__cal(slug, [bx, by], [rx, ry])` (dev hook of the React viewer) sets the core anchors of a map and redraws,
//! to calibrate by eye without a rebuild; the Calibrate map mode is the way to persist one.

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
        adjacent_review_stop, advance, baked_anchor, cast_flash, clip_frames, deaths_near,
        feed_aria_label, feed_label, feed_rows, fmt_clock, highlight_idx, minions_near,
        objective_aria_label, objective_label, review_stops, sample_at, solve_similarity, Anchor,
        FeedRow, HeroTrack, PlayerMeta, Replay2D as Model,
    },
    route::app_href,
    session::map_slug,
};

use crate::{
    clip,
    ui::{fetch, fetch_reference, portrait_src, use_dim, use_talents, Avatar},
};

const CANVAS_SIZE: f64 = 640.0;
const HERO_R: f64 = 10.0;
const SPEEDS: [f64; 5] = [0.5, 1.0, 2.0, 4.0, 8.0];
/// A talent pick stays "recent" (badge on the portrait) this long after `t`.
const TALENT_MARKER_WINDOW_SEC: f64 = 3.0;
const TIER_LEVELS: [i64; 7] = [1, 4, 7, 10, 13, 16, 20];

/// Background of the viewer: the in-game minimap, else the painted art, drawn inside the canvas to share the transform.
struct Bg {
    img: web_sys::HtmlImageElement,
    slug: String,
    minimap: bool,
}

thread_local! {
    static ICONS: RefCell<HashMap<String, web_sys::HtmlImageElement>> = RefCell::default();
    static COLOR_CACHE: RefCell<HashMap<String, String>> = RefCell::default();
}

/// Ready portrait from the cache (returns `Some` only once decoded).
fn cached_icon(url: &str) -> Option<web_sys::HtmlImageElement> {
    ICONS.with(|c| {
        c.borrow()
            .get(url)
            .filter(|i| i.complete() && i.natural_width() > 0)
            .cloned()
    })
}

/// Cached portraits (no `Image()` per scrub frame); `on_load` redraws when one arrives.
/// Evicts failed loads so transient errors or reference updates can retry.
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

/// A CSS `var(--x)` as a computed colour (the canvas does not understand custom properties); literal colours pass through.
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
        let dt = (now - last.get()) / 1000.0;
        last.set(now);
        if tick(dt) {
            if let Some(c) = cb2.borrow().as_ref() {
                let _ = win2.request_animation_frame(c.as_ref().unchecked_ref());
            }
        } else {
            // Break the self-referential Rc<RefCell<Option<Closure>>> cycle once stopped.
            *cb2.borrow_mut() = None;
        }
    }));
    let first = cb.borrow();
    if let Some(c) = first.as_ref() {
        let _ = win.request_animation_frame(c.as_ref().unchecked_ref());
    }
    drop(first);
}

fn cross(ctx: &web_sys::CanvasRenderingContext2d, cx: f64, cy: f64, s: f64) {
    ctx.move_to(cx - s, cy - s);
    ctx.line_to(cx + s, cy + s);
    ctx.move_to(cx + s, cy - s);
    ctx.line_to(cx - s, cy + s);
}

fn circle(ctx: &web_sys::CanvasRenderingContext2d, cx: f64, cy: f64, r: f64) {
    ctx.begin_path();
    let _ = ctx.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
}

struct Scene<'a> {
    data: &'a Model,
    t: f64,
    bg: Option<&'a Bg>,
    anchor: Option<Anchor>,
    show_minions: bool,
    team_color: &'a [String; 2],
    players: &'a HashMap<i64, PlayerMeta>,
    icon: &'a dyn Fn(&str) -> Option<String>,
    ring: &'a dyn Fn(Option<&str>) -> String,
}

fn draw(ctx: &web_sys::CanvasRenderingContext2d, w: f64, h: f64, s: &Scene) {
    ctx.clear_rect(0.0, 0.0, w, h);
    let t = s.t;
    // Projection game → canvas. The map is drawn straight; the overlays are projected through a similarity fitted on
    // the two cores (the game's coordinate frame is rotated/stretched relative to the minimap). Default: identity + flip Y.
    let mut project: Box<dyn Fn(f64, f64) -> (f64, f64)> =
        Box::new(move |gx, gy| (gx * w, (1.0 - gy) * h));
    if let Some(bg) = s.bg {
        let core = |team| {
            s.data
                .structures
                .iter()
                // i18n-ignore
                .find(|st| st.kind == "core" && st.team == team)
        };
        if let (Some(cal), Some(blue), Some(red)) = (&s.anchor, core(0), core(1)) {
            // game (y up) → image (y down) BEFORE the similarity, then `vscale` stretches around the centre
            let vs = cal.vscale.unwrap_or(1.0);
            let vy = move |gy: f64| 0.5 + vs * (1.0 - gy - 0.5);
            let [a, b, c, d, e, f] = solve_similarity(
                (blue.x, vy(blue.y)),
                (red.x, vy(red.y)),
                (cal.blue[0], cal.blue[1]),
                (cal.red[0], cal.red[1]),
            );
            project = Box::new(move |gx, gy| {
                ((a * gx + c * vy(gy) + e) * w, (b * gx + d * vy(gy) + f) * h)
            });
        }
        let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(&bg.img, 0.0, 0.0, w, h);
        // i18n-ignore
        ctx.set_fill_style_str("rgba(12,14,22,0.30)");
        ctx.fill_rect(0.0, 0.0, w, h);
    }

    // minions and camps go below structures and heroes: discreet dots, ±5 s window
    if s.show_minions {
        // i18n-ignore
        let neutral = resolve_color("var(--muted-2)");
        ctx.set_global_alpha(0.55);
        for m in minions_near(&s.data.minions, t) {
            let (cx, cy) = project(m.x, m.y);
            circle(ctx, cx, cy, 3.5);
            let colour = match m.team {
                1 => &s.team_color[1],
                0 => &s.team_color[0],
                _ => &neutral,
            };
            ctx.set_fill_style_str(colour);
            ctx.fill();
        }
        ctx.set_global_alpha(1.0);
    }

    // structures first (under the heroes): team squares, the core larger; destroyed → grey with a cross
    for st in &s.data.structures {
        // i18n-ignore
        if st.kind == "other" {
            continue;
        }
        let (cx, cy) = project(st.x, st.y);
        let destroyed = st.destroyed_at.is_some_and(|d| t >= d);
        // i18n-ignore
        let size = if st.kind == "core" { 9.0 } else { 5.0 };
        ctx.set_fill_style_str(if destroyed {
            // i18n-ignore
            "#5a5d6b"
        } else {
            &s.team_color[usize::from(st.team == 1)]
        });
        ctx.fill_rect(cx - size / 2.0, cy - size / 2.0, size, size);
        if destroyed {
            // i18n-ignore
            ctx.set_stroke_style_str("#e8eaf2");
            ctx.set_line_width(1.0);
            ctx.begin_path();
            cross(ctx, cx, cy, size / 2.0 + 1.0);
            ctx.stroke();
        }
    }

    for track in &s.data.heroes {
        let Some((px, py, alive)) = sample_at(track, t) else {
            continue;
        };
        let meta = s.players.get(&track.player_id);
        let team = usize::from(meta.and_then(|m| m.team) == Some(1));
        let (cx, cy) = project(px, py);
        ctx.set_global_alpha(if alive { 1.0 } else { 0.4 });

        // team ring (outside: the team identity stays visible even with a portrait)
        circle(ctx, cx, cy, HERO_R + 3.0);
        ctx.set_line_width(2.0);
        ctx.set_stroke_style_str(&s.team_color[team]);
        ctx.stroke();

        // fill: portrait clipped to a circle when loaded, otherwise a team dot with initials
        let hero = meta.and_then(|m| m.hero.as_deref());
        let mut drew = false;
        if let Some(url) = hero.and_then(|h| (s.icon)(h)) {
            if let Some(img) = cached_icon(&url) {
                ctx.save();
                circle(ctx, cx, cy, HERO_R);
                ctx.clip();
                let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(
                    &img,
                    cx - HERO_R,
                    cy - HERO_R,
                    HERO_R * 2.0,
                    HERO_R * 2.0,
                );
                ctx.restore();
                drew = true;
            }
        }
        if !drew {
            circle(ctx, cx, cy, HERO_R);
            ctx.set_fill_style_str(&s.team_color[team]);
            ctx.fill();
            if let Some(h) = hero {
                // i18n-ignore
                ctx.set_fill_style_str("#0b0c11");
                // i18n-ignore
                ctx.set_font("bold 8px sans-serif");
                // i18n-ignore
                ctx.set_text_align("center");
                // i18n-ignore
                ctx.set_text_baseline("middle");
                let _ = ctx.fill_text(&crate::ui::initials(h), cx, cy);
            }
        }

        // hero universe ring (on top, like `<Avatar>`)
        circle(ctx, cx, cy, HERO_R);
        ctx.set_line_width(1.5);
        ctx.set_stroke_style_str(&(s.ring)(hero));
        ctx.stroke();

        // ability cast flash: a white ring that pulses and fades, about 0.6 s after each cast
        let flash = cast_flash(&track.casts, t);
        if flash > 0.0 {
            circle(ctx, cx, cy, HERO_R + 5.0);
            ctx.set_line_width(2.0);
            // i18n-ignore
            ctx.set_stroke_style_str(&format!("rgba(255, 255, 255, {flash})"));
            ctx.stroke();
        }
        if !alive {
            // i18n-ignore
            ctx.set_stroke_style_str("#e8eaf2");
            ctx.set_line_width(1.5);
            ctx.begin_path();
            cross(ctx, cx, cy, 5.0);
            ctx.stroke();
        }

        // recent talent pick badge: only AFTER the pick (0 ≤ dt ≤ 3 s)
        if track
            .talents
            .iter()
            .any(|tp| (0.0..=TALENT_MARKER_WINDOW_SEC).contains(&(t - tp.t)))
        {
            let (bx, by) = (cx + HERO_R + 2.0, cy - HERO_R - 2.0);
            circle(ctx, bx, by, 6.0);
            // i18n-ignore
            ctx.set_fill_style_str("#f5c542");
            ctx.fill();
            // i18n-ignore
            ctx.set_stroke_style_str("#1a1500");
            ctx.set_line_width(1.0);
            ctx.stroke();
            // i18n-ignore
            ctx.set_fill_style_str("#1a1500");
            // i18n-ignore
            ctx.set_font("bold 8px sans-serif");
            // i18n-ignore
            ctx.set_text_align("center");
            // i18n-ignore
            ctx.set_text_baseline("middle");
            let _ = ctx.fill_text("↑", bx, by + 0.5);
        }
    }
    ctx.set_global_alpha(1.0);

    for d in deaths_near(&s.data.deaths, t) {
        let (cx, cy) = project(d.x, d.y);
        ctx.set_stroke_style_str(&s.team_color[1]);
        ctx.set_line_width(2.0);
        ctx.begin_path();
        cross(ctx, cx, cy, 6.0);
        ctx.stroke();
    }
}

/// Talent progression strip (10 hero rows × 7 tiers) under the scrubber. A cell is filled once the pick of its tier is at
/// or before `t`. The talent name is best-effort (falls back to "Tier N").
#[component]
fn TalentStrip2D(
    data: Arc<Model>,
    t: RwSignal<f64>,
    talent_names: Memo<HashMap<(String, i64), String>>,
) -> impl IntoView {
    if data.heroes.is_empty() {
        return None;
    }
    let dim = use_dim();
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
        <div style="margin-top: 10px">
            <div style="display: flex; justify-content: space-between; align-items: baseline; margin-bottom: 4px">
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
            <div style="display: grid; grid-template-columns: 110px repeat(7, 1fr); gap: 3px; font-size: 10px; align-items: center">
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
                            <div style="display: flex; align-items: center; gap: 4px; overflow: hidden; min-width: 0">
                                <Avatar hero=hero.clone() size=14 />
                                <span class=team_class style="white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{move || hero_key.as_deref().map_or_else(|| "—".to_string(), |h| dim.with(|d| d.label(h)))}</span>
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
                                            .and_then(|n| {
                                                talent_names.with(|map| map.get(&(n.clone(), tier)).cloned())
                                            })
                                            .unwrap_or_else(|| i18n::t_args("match.tier_label", &[("tier", tier_s.as_str())]))
                                    } else {
                                        let lvl_s = lvl.to_string();
                                        i18n::t_args("replay.tier_not_taken", &[("tier", tier_s.as_str()), ("level", lvl_s.as_str())])
                                    }
                                };
                                let label2 = label.clone();
                                view! {
                                    <div role="img" aria-label=move || {
                                        let hero_txt = hero2.as_deref().map_or_else(|| i18n::t("replay.hero_fallback"), |h| dim.with(|d| d.label(h)));
                                        let tier_s = tier.to_string();
                                        let lbl = label();
                                        i18n::t_args("replay.talent_aria", &[("hero", hero_txt.as_str()), ("tier", tier_s.as_str()), ("label", lbl.as_str())])
                                    } title=label2
                                        style=move || format!("height: 14px; border-radius: 3px; background: {}; opacity: {}", if taken.get() { team_var } else { "var(--hairline-strong)" }, if taken.get() { "1" } else { "0.35" })></div>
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
pub(crate) fn Replay2D(#[prop(into)] id: String, clock: ReplayClock) -> impl IntoView {
    let model = {
        let url = format!("/api/matches/{id}/replay2d");
        fetch_reference::<Model>(move || url.clone())
    };
    let match_data = {
        let url = format!("/api/matches/{id}");
        fetch_reference::<Value>(move || url.clone())
    };
    let settings = fetch::<Value>(|| "/api/settings".to_string());
    let talents = use_talents();
    let dim = use_dim();

    move || {
        match model.get() {
        None => view! { <crate::loading::LoadingBlock label=i18n::t("loading.replay") shape=crate::loading::Shape::Replay /> }.into_any(),
        Some(Err(_)) => view! { <div class="empty">{i18n::t("replay.unavailable")}</div> }.into_any(),
        Some(Ok(data)) => {
            view! { <Viewer id=id.clone() data=Arc::new(data) match_data=match_data settings=settings talents=talents dim=dim clock=clock /> }.into_any()
        }
    }
    }
}

type MatchRes = LocalResource<Result<Value, String>>;

#[component]
fn Viewer(
    id: String,
    data: Arc<Model>,
    match_data: MatchRes,
    settings: MatchRes,
    talents: RwSignal<HashMap<String, storm_web_core::herodetail::DimTalent>>,
    dim: RwSignal<storm_web_core::heroes::Dim>,
    clock: ReplayClock,
) -> impl IntoView {
    let duration = data.meta.duration_sec;
    let map = data.meta.map_name.clone();
    let slug = map_slug(&map);

    // saved calibrations (settings) override the baked defaults
    let saved_anchor = {
        let slug = slug.clone();
        Memo::new(move |_| -> Option<Anchor> {
            settings.with(|res| {
                res.as_ref()
                    .and_then(|r| r.as_ref().ok())
                    // i18n-ignore
                    .and_then(|s| s.get("minimap_anchors").and_then(|a| a.get(&slug)))
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
            })
        })
    };
    // `window.__cal` override: (slug, anchors); below the saved calibration, above the baked defaults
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
    let dragging = RwSignal::new(None::<&'static str>);
    let cal_saved = RwSignal::new(String::new());
    let cal_saving = RwSignal::new(false);
    let cal_ref = NodeRef::<html::Div>::new();
    let revision = crate::reference::use_reference().revision;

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
        }
    };
    let on_cal_move = move |e: ev::PointerEvent| {
        let (Some(color), Some(el)) = (dragging.get_untracked(), cal_ref.get_untracked()) else {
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
            let Some(Ok(current_settings)) = settings.get_untracked() else {
                cal_saved.set(i18n::t("replay.cal_save_failed"));
                return;
            };
            let mut all: serde_json::Map<String, Value> = current_settings
                // i18n-ignore
                .get("minimap_anchors")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            all.insert(
                slug.clone(),
                serde_json::to_value(&edit).unwrap_or(Value::Null),
            );
            let body = Value::Object(all).to_string();
            cal_saving.set(true);
            spawn_local(async move {
                // i18n-ignore
                match net::write("PUT", "/api/admin/minimap-anchors", Some(body), None).await {
                    Ok((s, _)) if (200..300).contains(&s) => {
                        settings.refetch();
                        let _ = calibrating.try_set(false);
                        let _ = dragging.try_set(None);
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

    // talent names are keyed by PLAYER NAME (unique per match), not by hero: an ARAM mirror has the same hero twice
    let talent_names = Memo::new(move |_| -> HashMap<(String, i64), String> {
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
                                out.insert((name.to_string(), tier), dt.label().to_string());
                            }
                        }
                    }
                }
            });
        });
        out
    });

    let t = clock.position;
    let show_minions = RwSignal::new(false);
    let canvas_ref = NodeRef::<html::Canvas>::new();
    let redraw = RwSignal::new(0u32); // bumped when a portrait or the background finishes loading
    let playing = RwSignal::new(false);
    // A seek asked for elsewhere on the page: pause and show that moment. The request is cleared
    // once honoured, so the same timestamp can be pressed again and a later mount does not re-seek.
    let seek = clock.seek;
    Effect::new(move |_| {
        if let Some(at) = seek.get() {
            playing.set(false);
            t.set(at.clamp(0.0, duration.max(0.0)));
            seek.set(None);
        }
    });
    let speed = RwSignal::new(1.0_f64);
    let clip_start = RwSignal::new(None::<f64>);
    let clip_end = RwSignal::new(None::<f64>);
    let recording = RwSignal::new(false);

    let team_color: [String; 2] = [
        // i18n-ignore
        resolve_color("var(--tm-blue)"),
        // i18n-ignore
        resolve_color("var(--tm-red)"),
    ];
    let players: HashMap<i64, PlayerMeta> = data
        .players
        .iter()
        .map(|p| (p.player_id, p.clone()))
        .collect();
    let players = Arc::new(players);

    // background: in-game minimap first, painted art second, the container's gradient last
    let bg_aspect = RwSignal::new(1.0_f64);
    let bg: StoredValue<Option<Bg>, LocalStorage> = StoredValue::new_local(None);
    {
        let (map, slug) = (map.clone(), slug.clone());
        let img = web_sys::HtmlImageElement::new().ok();
        if let Some(img) = img {
            let stage = Rc::new(Cell::new(0u8));
            let urls = [
                format!("/images/minimaps/{slug}.jpg"),
                format!("/images/battlegrounds/{slug}.png"),
            ];
            let (img2, stage2) = (img.clone(), stage.clone());
            let slug2 = slug.clone();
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
                let _ = redraw.try_update(|n| *n += 1);
            });
            let (img3, stage3, urls3) = (img.clone(), stage.clone(), urls.clone());
            let on_error = Closure::<dyn FnMut()>::new(move || {
                if stage3.get() == 0 {
                    stage3.set(1);
                    img3.set_src(&urls3[1]);
                } else {
                    let _ = bg.try_set_value(None);
                    let _ = redraw.try_update(|n| *n += 1);
                }
            });
            img.set_onload(Some(on_load.as_ref().unchecked_ref()));
            img.set_onerror(Some(on_error.as_ref().unchecked_ref()));
            let _ = map;
            img.set_src(&urls[0]);
            let handle = StoredValue::new_local((img, on_load, on_error));
            on_cleanup(move || {
                handle.with_value(|(img, _, _)| {
                    img.set_onload(None);
                    img.set_onerror(None);
                });
            });
        }
    }

    let match_id = id.clone();
    let insights =
        fetch_reference::<MatchInsights>(move || format!("/api/matches/{match_id}/insights"));
    let review_data = data.clone();
    let stops = Memo::new(move |_| {
        let insights = insights.get().and_then(Result::ok);
        review_stops(&review_data, insights.as_ref())
    });
    let marker = move |next| stops.with(|times| adjacent_review_stop(times, t.get(), next));
    let jump = move |next| {
        if let Some(time) = marker(next) {
            playing.set(false);
            t.set(time);
        }
    };
    let cast_href = app_href(&format!("/cast?review={id}&moment="));
    let moment_base = format!("{}{}", net::origin(), app_href(&format!("/match/{id}")));
    let moment_base = StoredValue::new(moment_base);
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
    let feed_ref = NodeRef::<html::Div>::new();
    {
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
            // scroll confined to the list container (never scrollIntoView, which would move the page during playback)
            let (top, bottom) = (row.offset_top(), row.offset_top() + row.offset_height());
            if top < container.scroll_top() {
                container.set_scroll_top(top);
            } else if bottom > container.scroll_top() + container.client_height() {
                container.set_scroll_top(bottom - container.client_height());
            }
        });
    }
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

    // playback: an rAF loop while `playing`, advancing `t` by real dt × speed
    let play_gen = Arc::new(AtomicU32::new(0));
    {
        let play_gen = play_gen.clone();
        Effect::new(move |_| {
            if !playing.get() {
                return;
            }
            let my = play_gen.load(Ordering::Relaxed).wrapping_add(1);
            play_gen.store(my, Ordering::Relaxed);
            let gen = play_gen.clone();
            raf_loop(move |dt| {
                if gen.load(Ordering::Relaxed) != my || !playing.get_untracked() {
                    return false;
                }
                let (nt, going) = advance(t.get_untracked(), dt, speed.get_untracked(), duration);
                t.set(nt);
                if !going {
                    playing.set(false);
                }
                going
            });
        });
    }
    let export_gen = Arc::new(AtomicU32::new(0));
    let rec_slot: StoredValue<Option<clip::Recording>, LocalStorage> = StoredValue::new_local(None);
    {
        let (play_gen, export_gen) = (play_gen.clone(), export_gen.clone());
        on_cleanup(move || {
            play_gen.fetch_add(1, Ordering::Relaxed);
            export_gen.fetch_add(1, Ordering::Relaxed);
        });
    }
    let clip_err = RwSignal::new(None::<String>);
    let can_export = move || {
        clip::supported()
            && matches!((clip_start.get(), clip_end.get()), (Some(a), Some(b)) if a < b)
            && !recording.get()
    };
    let export_clip = {
        let export_gen = export_gen.clone();
        let id = id.clone();
        move |_| {
            let (Some(cs), Some(ce)) = (clip_start.get_untracked(), clip_end.get_untracked())
            else {
                return;
            };
            if recording.get_untracked() || cs >= ce || !clip::supported() {
                return;
            }
            let Some(canvas) = canvas_ref.get_untracked() else {
                return;
            };
            clip_err.set(None);
            playing.set(false); // stop any playback before taking over `t`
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
            let gen = export_gen.clone();
            let id = id.clone();
            raf_loop(move |dt| {
                if gen.load(Ordering::Relaxed) != my {
                    return false;
                }
                let next = t.get_untracked() + dt * speed.get_untracked();
                if next >= ce {
                    t.set(ce);
                    let rec = rec_slot.try_update_value(Option::take).flatten();
                    let id = id.clone();
                    spawn_local(async move {
                        if let Some(rec) = rec {
                            match rec.stop().await {
                                Ok(blob) => {
                                    if let Err(e) = clip::download_blob(
                                        &blob,
                                        &format!(
                                            // i18n-ignore
                                            "replay-{id}-{}-{}.webm",
                                            cs.round() as i64,
                                            ce.round() as i64
                                        ),
                                    ) {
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

    // preload hero portraits before the draw effect so cold-cache loads trigger a redraw via onload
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

    // drawing
    {
        let (data, players, slug) = (data.clone(), players.clone(), slug.clone());
        let team_color = team_color.clone();
        Effect::new(move |_| {
            let now = t.get();
            let (_, _) = (redraw.get(), show_minions.get());
            let (cal_on, edit) = (calibrating.get(), edit_anchors.get());
            let saved_a = saved_anchor.get();
            let live = live_cal.get();
            dim.track();
            let rev = revision.get();
            let Some(canvas) = canvas_ref.get() else {
                return;
            };
            let Some(ctx) = canvas
                // i18n-ignore
                .get_context("2d")
                .ok()
                .flatten()
                .and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok())
            else {
                return;
            };
            let icon = |h: &str| {
                dim.with_untracked(|d| d.icon(h).map(|p| portrait_src(p, rev.as_deref())))
            };
            let ring = |h: Option<&str>| resolve_color(dim.with_untracked(|d| d.ring_var(h)));
            bg.with_value(|bg| {
                let anchor = bg.as_ref().filter(|b| b.minimap).and_then(|b| {
                    if cal_on && edit.is_some() {
                        edit.clone()
                    } else {
                        saved_a
                            .clone()
                            .or_else(|| live.clone().filter(|(s, _)| *s == b.slug).map(|(_, a)| a))
                            .or_else(|| baked_anchor(&b.slug))
                    }
                });
                let _ = &slug;
                draw(
                    &ctx,
                    f64::from(canvas.width()),
                    f64::from(canvas.height()),
                    &Scene {
                        data: &data,
                        t: now,
                        bg: bg.as_ref(),
                        anchor,
                        show_minions: show_minions.get_untracked(),
                        team_color: &team_color,
                        players: &players,
                        icon: &icon,
                        ring: &ring,
                    },
                );
            });
        });
    }

    let canvas_dims = move || {
        let a = bg_aspect.get();
        if a >= 1.0 {
            (CANVAS_SIZE as u32, (CANVAS_SIZE / a).round() as u32)
        } else {
            ((CANVAS_SIZE * a).round() as u32, CANVAS_SIZE as u32)
        }
    };
    let warnings = data.warnings.clone();
    let player_rows = |team: i64| {
        data.players
            .iter()
            .filter(|p| p.team == Some(team))
            .map(|p| {
                let hero_key = p.hero.clone();
                view! {
                    <div style="display: flex; align-items: center; gap: 6px; padding: 3px 0">
                        <Avatar hero=p.hero.clone() size=18 />
                        <span style="font-size: 11px">{p.name.clone().unwrap_or_else(|| "—".to_string())}</span>
                        <span class="muted" style="font-size: 10px">{move || hero_key.as_deref().map(|h| dim.with(|d| d.label(h)))}</span>
                    </div>
                }
            })
            .collect_view()
    };
    let (blue_rows, red_rows) = (player_rows(0), player_rows(1));
    let feed_buttons = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let row_aria = row.clone();
            let row_lbl = row.clone();
            let hf_aria = hero_for.clone();
            let hf_lbl = hero_for.clone();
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
            let style = move || {
                let on = hl.get() == Some(i);
                format!(
                    "display: flex; justify-content: space-between; align-items: center; gap: 8px; text-align: left; font-family: inherit; font-size: 11px; padding: 4px 6px; border-radius: 6px; border: 1px solid transparent; border-color: {}; background: {}; color: inherit; cursor: pointer",
                    // i18n-ignore
                    if on { c2.as_str() } else { "transparent" },
                    // i18n-ignore
                    if on { "var(--hairline-strong)" } else { "transparent" }
                )
            };
            view! {
                <button type="button" aria-label=aria style=style on:click=move |_| { playing.set(false); t.set(tt); }>
                    <span style=format!("color: {color}")>{label}</span>
                    <span class="mono muted" style="font-size: 10px; flex-shrink: 0">{fmt_clock(tt)}</span>
                </button>
            }
        })
        .collect_view();

    view! {
        <div class="card" style="padding: 14px">
            {(!warnings.is_empty()).then(|| view! {
                <div style="margin-bottom: 10px">
                    {warnings.iter().map(|w| view! {
                        <div style="font-size: 11px; color: var(--muted-2); background: var(--hairline-strong); border-radius: 6px; padding: 5px 8px; margin-bottom: 4px">{format!("⚠️ {}", w)}</div>
                    }).collect_view()}
                </div>
            })}
            <div style="display: flex; gap: 18px; flex-wrap: wrap">
                <div style="flex: 1 1 360px; min-width: 0">
                    <div node_ref=cal_ref on:pointermove=on_cal_move on:pointerup=move |_| dragging.set(None) on:pointerleave=move |_| dragging.set(None)
                        style=move || { let (w, h) = canvas_dims(); format!("position: relative; width: min(100%, 560px); aspect-ratio: {w} / {h}; border-radius: 8px; overflow: hidden; background: linear-gradient(135deg, #1a1d2a, #232636)") }>
                        <canvas node_ref=canvas_ref width=move || canvas_dims().0 height=move || canvas_dims().1 style="position: absolute; inset: 0; width: 100%; height: 100%"></canvas>
                        // i18n-ignore
                        {move || (calibrating.get() && edit_anchors.get().is_some()).then(|| ["blue", "red"].into_iter().map(|color| {
                            // i18n-ignore
                            let is_blue = color == "blue";
                            let title = if is_blue { i18n::t("replay.cal_core_blue") } else { i18n::t("replay.cal_core_red") };
                            let pos = move || edit_anchors.get().map(|a| if is_blue { a.blue } else { a.red }).unwrap_or([0.0, 0.0]);
                            view! {
                                <div title=title on:pointerdown=move |e: ev::PointerEvent| { e.prevent_default(); dragging.set(Some(color)); }
                                    style=move || format!("position: absolute; left: {}%; top: {}%; transform: translate(-50%, -50%); width: 20px; height: 20px; border-radius: 50%; border: 2px solid #fff; background: {}; box-shadow: 0 0 0 2px rgba(0,0,0,.55); cursor: {}; z-index: 5; touch-action: none",
                                        pos()[0] * 100.0, pos()[1] * 100.0, if is_blue { "var(--tm-blue)" } else { "var(--tm-red)" },
                                        if dragging.get() == Some(color) { "grabbing" } else { "grab" })></div>
                            }
                        }).collect_view())}
                    </div>
                    <div style="margin-top: 6px; display: flex; gap: 8px; align-items: center; font-size: 11px; flex-wrap: wrap">
                        {move || if !calibrating.get() {
                            view! { <button type="button" class="pill" aria-label=i18n::t("replay.cal_aria") on:click=enter_calibration.clone()>{i18n::t("replay.cal_button")}</button> }.into_any()
                        } else {
                            let save = save_calibration.clone();
                            view! {
                                <span class="muted">{i18n::t("replay.cal_hint")}</span>
                                <label style="display: flex; align-items: center; gap: 5px">
                                    {i18n::t("replay.cal_vertical")}
                                    <input type="range" min="0.5" max="1.6" step="0.02" aria-label=i18n::t("replay.cal_vertical_aria") style="width: 100px"
                                        prop:value=move || edit_anchors.get().and_then(|a| a.vscale).unwrap_or(1.0).to_string()
                                        on:input=move |e| { let v = event_target_value(&e).parse::<f64>().unwrap_or(1.0); edit_anchors.update(|a| if let Some(a) = a { a.vscale = Some(v) }); } />
                                    <span class="mono">{move || format!("{:.2}", edit_anchors.get().and_then(|a| a.vscale).unwrap_or(1.0))}</span>
                                </label>
                                <button type="button" class="pill on" aria-label=i18n::t("replay.cal_save_aria")
                                    disabled=move || cal_saving.get() || !matches!(settings.get(), Some(Ok(_)))
                                    on:click=save>{i18n::t("common.save")}</button>
                                <button type="button" class="pill" aria-label=i18n::t("replay.cal_cancel_aria") on:click=move |_| { calibrating.set(false); dragging.set(None); }>{i18n::t("replay.cancel")}</button>
                            }.into_any()
                        }}
                        {move || { let s = cal_saved.get(); (!s.is_empty()).then(|| view! { <span class="muted">{s}</span> }) }}
                    </div>
                </div>
                <div style="min-width: 180px; flex: 0 0 200px">
                    <p class="cap" style="margin: 0 0 8px">{i18n::t("nav.players")}</p>
                    <div style="margin-bottom: 10px"><span class="tm-blue" style="font-size: 10px">{i18n::t("card.blue_team")}</span>{blue_rows}</div>
                    <div style="margin-bottom: 10px"><span class="tm-red" style="font-size: 10px">{i18n::t("card.red_team")}</span>{red_rows}</div>
                </div>
                <div style="min-width: 200px; flex: 1 1 220px; max-width: 280px">
                    <p class="cap" style="margin: 0 0 8px">{i18n::t("replay.kill_feed")}</p>
                    <div node_ref=feed_ref style="max-height: 260px; overflow-y: auto; display: flex; flex-direction: column; gap: 2px">{feed_buttons}</div>
                </div>
            </div>
            <div style="display: flex; align-items: center; gap: 10px; margin-top: 10px; flex-wrap: wrap">
                <button type="button" class="pill on" aria-label=move || if playing.get() { i18n::t("replay.pause") } else { i18n::t("replay.play") } disabled=move || recording.get()
                    on:click=move |_| playing.update(|p| *p = !*p)
                    style="min-width: 28px; text-align: center; font-family: inherit; line-height: inherit">{move || if playing.get() { "⏸" } else { "▶" }}</button>
                <select aria-label=i18n::t("replay.speed_aria") disabled=move || recording.get()
                    prop:value=move || speed.get().to_string()
                    style="font-size: 11px; background: transparent; color: var(--muted-2); border: 1px solid var(--hairline-strong); border-radius: 12px; padding: 3px 6px"
                    on:change=move |e| speed.set(event_target_value(&e).parse().unwrap_or(1.0))>
                    {SPEEDS.iter().map(|s| { let s = *s; view! { <option value=s.to_string() selected=move || speed.get() == s>{format!("{s}×")}</option> } }).collect_view()}
                </select>
                <input type="range" min="0" max=duration.to_string() step="0.1" aria-label=i18n::t("replay.time_aria") style="flex: 1 1 100px; min-width: 0" disabled=move || recording.get()
                    aria-valuetext=move || fmt_clock(t.get())
                    prop:value=move || t.get().to_string()
                    on:input=move |e| { playing.set(false); t.set(event_target_value(&e).parse().unwrap_or(0.0)); } />
                <span class="mono muted" style="font-size: 11px; min-width: 90px; text-align: right">{move || format!("{} / {}", fmt_clock(t.get()), fmt_clock(duration))}</span>
                <label style="display: flex; align-items: center; gap: 5px; font-size: 11px; color: var(--muted-2); cursor: pointer">
                    <input type="checkbox" aria-label=i18n::t("replay.minions_camps") disabled=move || recording.get() prop:checked=move || show_minions.get()
                        on:change=move |e| show_minions.set(event_target_checked(&e)) />
                    {i18n::t("replay.minions_camps")}
                </label>
            </div>
            <div style="display: flex; align-items: center; gap: 10px; margin-top: 8px; flex-wrap: wrap">
                <button type="button" class="pill" disabled=move || recording.get() || marker(false).is_none()
                    on:click=move |_| jump(false)>{i18n::t("replay.previous_event")}</button>
                <button type="button" class="pill" disabled=move || recording.get() || marker(true).is_none()
                    on:click=move |_| jump(true)>{i18n::t("replay.next_event")}</button>
                <button type="button" class="pill" on:click=copy_moment>{i18n::t("replay.copy_moment")}</button>
                <a class="pill" href=move || format!("{cast_href}{}", t.get())>{i18n::t("nexus.cast_review")}</a>
                <span role="status" class="muted">{move || copy_state.with(|copy| copy.as_ref().map(|copied| {
                    if copied.is_ok() {
                        i18n::t("replay.copied_moment")
                    } else {
                        i18n::t("replay.copy_failed")
                    }
                }))}</span>
                {move || copy_state.get().and_then(Result::err).map(|url| view! {
                    <input readonly class="ds-input" aria-label=i18n::t("replay.moment_url") value=url />
                })}
            </div>
            <div style="display: flex; align-items: center; gap: 10px; margin-top: 8px; flex-wrap: wrap">
                <span class="cap" style="font-size: 10px">{i18n::t("replay.clip_export")}</span>
                <button type="button" class="pill" aria-label=i18n::t("replay.clip_in_aria") disabled=move || recording.get() on:click=move |_| clip_start.set(Some(t.get_untracked()))>{i18n::t("replay.clip_in")}</button>
                <button type="button" class="pill" aria-label=i18n::t("replay.clip_out_aria") disabled=move || recording.get() on:click=move |_| clip_end.set(Some(t.get_untracked()))>{i18n::t("replay.clip_out")}</button>
                <span class="mono muted" style="font-size: 11px">
                    {move || match (clip_start.get(), clip_end.get()) { (Some(a), Some(b)) => format!("{}–{}", fmt_clock(a), fmt_clock(b)), _ => i18n::t("replay.clip_no_range") }}
                </span>
                {move || match (clip_start.get(), clip_end.get()) {
                    (Some(a), Some(b)) if a < b => {
                        let fs = clip_frames(a, b, 30.0).to_string();
                        Some(view! { <span class="muted" style="font-size: 10px">{i18n::t_args("replay.clip_frames", &[("count", fs.as_str())])}</span> })
                    }
                    _ => None,
                }}
                <button type="button" class="pill on" aria-label=i18n::t("replay.clip_export_aria") disabled=move || !can_export() on:click=export_clip
                    title=if clip::supported() { None } else { Some(i18n::t("replay.clip_unsupported")) }>{i18n::t("replay.clip_export_btn")}</button>
                {move || recording.get().then(|| view! {
                    <span role="status" aria-label=i18n::t("replay.clip_recording_aria") style="display: flex; align-items: center; gap: 4px; font-size: 11px; color: #e5484d">
                        <crate::loading::ActivityText label=i18n::t("loading.clip") />
                    </span>
                })}
                {move || clip_err.get().map(|e| view! {
                    <span role="alert" style="font-size: 11px; color: #e5484d">{e}</span>
                })}
            </div>
            <TalentStrip2D data=data.clone() t=t talent_names=talent_names />
        </div>
    }
}
