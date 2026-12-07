use super::{Editor, CUSTOM};
use leptos::{
    ev, html,
    prelude::*,
    wasm_bindgen::{closure::Closure, JsCast, JsValue},
    web_sys,
};
use serde::{Deserialize, Serialize};
use storm_web_app::overlay_builder_model::{snap_delta, Rect};
use storm_web_core::{
    i18n, net,
    overlay_layout::{
        simulation::{Kind, Simulations, MESSAGE},
        WidgetInstance, WidgetSettings, WidgetType, GRID_COLS, GRID_ROWS, MAX_WIDGETS,
    },
    route::app_href,
};

// i18n-ignore
const DRAG_TYPE: &str = "application/x-storm-widget";

pub(super) fn label(kind: WidgetType) -> String {
    match kind {
        WidgetType::Ticker => i18n::t("builder.widget_ticker"),
        WidgetType::Widget => i18n::t("builder.widget_scorecard"),
        WidgetType::Queue => i18n::t("builder.widget_queue"),
        WidgetType::Recap => i18n::t("builder.widget_recap"),
        WidgetType::StreamPool => i18n::t("builder.widget_stream_pool"),
        WidgetType::PatchBanner => i18n::t("builder.widget_patch_banner"),
        WidgetType::RecordFlash => i18n::t("builder.widget_record_flash"),
        WidgetType::Nemesis => i18n::t("builder.widget_nemesis"),
        WidgetType::Goal => i18n::t("admin.goal_title"),
    }
}

pub(super) fn kind(settings: &WidgetSettings) -> WidgetType {
    match settings {
        WidgetSettings::Ticker {} => WidgetType::Ticker,
        WidgetSettings::Widget(_) => WidgetType::Widget,
        WidgetSettings::Queue {} => WidgetType::Queue,
        WidgetSettings::Recap {} => WidgetType::Recap,
        WidgetSettings::StreamPool {} => WidgetType::StreamPool,
        WidgetSettings::PatchBanner {} => WidgetType::PatchBanner,
        WidgetSettings::RecordFlash {} => WidgetType::RecordFlash,
        WidgetSettings::Nemesis {} => WidgetType::Nemesis,
        WidgetSettings::Goal {} => WidgetType::Goal,
    }
}

#[derive(Deserialize)]
struct Ready {
    #[serde(rename = "type")]
    kind: String,
    version: u8,
}

#[derive(Serialize)]
struct Preview<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    version: u8,
    widgets: &'a [WidgetInstance],
}

#[component]
fn PreviewFrame(
    widgets: Memo<Vec<WidgetInstance>>,
    simulate: ReadSignal<Simulations>,
) -> impl IntoView {
    let frame = NodeRef::<html::Iframe>::new();
    let origin = StoredValue::new(net::origin());
    let ready = RwSignal::new(0_u32);
    let error = RwSignal::new(false);
    let listener = window_event_listener(ev::message, move |event: web_sys::MessageEvent| {
        if !origin.with_value(|expected| !expected.is_empty() && event.origin() == *expected) {
            return;
        }
        let Some(window) = frame
            .get_untracked()
            .and_then(|frame| frame.content_window())
        else {
            return;
        };
        if !event
            .source()
            .is_some_and(|source| js_sys::Object::is(source.as_ref(), window.as_ref()))
        {
            return;
        }
        let message = js_sys::JSON::stringify(&event.data())
            .ok()
            .and_then(|s| s.as_string());
        let ready_event = message.and_then(|s| serde_json::from_str::<Ready>(&s).ok());
        // i18n-ignore
        if ready_event.is_some_and(|r| r.kind == "storm-overlay-preview-ready" && r.version == 1) {
            ready.update(|n| *n = n.saturating_add(1));
        }
    });
    on_cleanup(move || listener.remove());
    Effect::new(move |_| {
        if ready.get() == 0 {
            return;
        }
        let Some(window) = frame
            .get_untracked()
            .and_then(|frame| frame.content_window())
        else {
            return;
        };
        let sent = widgets.with(|items| {
            let json = serde_json::to_string(&Preview {
                // i18n-ignore
                kind: "storm-overlay-preview",
                version: 1,
                widgets: items,
            })
            .ok()?;
            let msg: JsValue = js_sys::JSON::parse(&json).ok()?;
            origin
                .with_value(|target| window.post_message(&msg, target))
                .ok()
        });
        error.set(sent.is_none());
    });
    // Re-send the editor's current toggles on a fresh ready handshake, independently of geometry.
    let simulate_error = RwSignal::new(false);
    Effect::new(move |_| {
        if ready.get() == 0 {
            return;
        }
        let Some(window) = frame
            .get_untracked()
            .and_then(|frame| frame.content_window())
        else {
            return;
        };
        let state = simulate.get();
        let sent = Kind::ALL.into_iter().all(|kind| {
            // i18n-ignore
            let message = serde_json::json!({"type": MESSAGE, "kind": kind.wire(), "active": state.active(kind)});
            js_sys::JSON::parse(&message.to_string()).is_ok_and(|msg| {
                origin.with_value(|target| window.post_message(&msg, target)).is_ok()
            })
        });
        simulate_error.set(!sent);
    });
    let failed = move || error.get() || simulate_error.get();
    let settled = move || ready.get() > 0 && !failed();
    view! {
        <iframe node_ref=frame src=format!("{}?preview=1", app_href(CUSTOM))
            title=i18n::t("builder.preview_title") aria-hidden="true" tabindex="-1" />
        <span class="ob-preview-status" role="status" hidden=settled>
            {move || if failed() {
                i18n::t("builder.preview_failed").into_any()
            } else {
                view! { <crate::loading::ActivityText label=i18n::t("loading.preview") /> }.into_any()
            }}
        </span>
    }
}

#[component]
pub(super) fn Canvas(editor: Editor) -> impl IntoView {
    let canvas = NodeRef::<html::Div>::new();
    Effect::new(move |_| {
        let Some(canvas) = canvas.get() else { return };
        // The iframe keeps its OBS viewport. Measure the editor canvas independently from
        // the preview handshake and from the browser's container-unit calculation.
        let measure = {
            let canvas = canvas.clone();
            move || {
                let scale = f64::from(canvas.client_width()) / 1920.0;
                let _ = web_sys::HtmlElement::style(&canvas)
                    // i18n-ignore
                    .set_property("--ob-scale", &scale.to_string());
            }
        };
        measure();
        let callback = Closure::<dyn FnMut()>::new(measure);
        if let Ok(observer) = web_sys::ResizeObserver::new(callback.as_ref().unchecked_ref()) {
            observer.observe(&canvas);
            let observer = StoredValue::new_local((observer, callback));
            on_cleanup(move || observer.with_value(|(observer, _)| observer.disconnect()));
        }
    });
    let widgets = Memo::new(move |_| editor.draft.with(|draft| draft.widgets.clone()));
    let full = move || widgets.with(|ws| ws.len() >= MAX_WIDGETS);
    let add = move |kind, x, y| {
        if editor.busy.get_untracked() {
            return;
        }
        let id = editor.fresh_key();
        let added = editor
            .draft
            .try_update(|draft| draft.add(id.clone(), kind, x, y))
            .unwrap_or_default();
        if added {
            editor.selected.set(Some(id));
            editor.notice.set(String::new());
        } else {
            editor.notice.set(if full() {
                i18n::t("builder.max_widgets")
            } else {
                i18n::t("builder.no_free_room")
            });
        }
    };
    view! {
        <section aria-label=i18n::t("builder.widget_editor_aria")>
            <div class="ob-palette" role="group" aria-label=i18n::t("builder.widget_palette_aria")>
                {WidgetType::ALL.into_iter().enumerate().map(|(index, kind)| {
                    let lbl = label(kind);
                    let aria = i18n::t_args("builder.add_widget_aria", &[("widget", lbl.as_str())]);
                    view! {
                        <button class="btn" type="button" aria-label=aria
                            draggable=move || !editor.busy.get() && !full() disabled=full
                            on:click=move |_| add(kind, 0, 0)
                            on:dragstart=move |event: web_sys::DragEvent| {
                                if let Some(data) = event.data_transfer() {
                                    // i18n-ignore
                                    data.set_effect_allowed("copy");
                                    let _ = data.set_data(DRAG_TYPE, &index.to_string());
                                }
                            }>{lbl}</button>
                    }
                }).collect_view()}
            </div>
            <p class="ob-hint">{i18n::t("builder.canvas_hint")}</p>
            <div class="ob-canvas" node_ref=canvas
                on:click=move |_| editor.selected.set(None)
                on:dragover=move |event: web_sys::DragEvent| {
                    if let Some(data) = event.data_transfer() {
                        if !editor.busy.get_untracked() && data.types().includes(&DRAG_TYPE.into(), 0) {
                            event.prevent_default();
                            // i18n-ignore
                            data.set_drop_effect("copy");
                        }
                    }
                }
                on:drop=move |event: web_sys::DragEvent| {
                    let Some(index) = event.data_transfer().and_then(|data| data.get_data(DRAG_TYPE).ok()).and_then(|s| s.parse::<usize>().ok()) else { return; };
                    let (Some(kind), Some(canvas)) = (WidgetType::ALL.get(index), canvas.get_untracked()) else { return; };
                    event.prevent_default();
                    let bounds = canvas.get_bounding_client_rect();
                    let x = snap_delta(f64::from(event.client_x()) - bounds.x(), bounds.width(), GRID_COLS);
                    let y = snap_delta(f64::from(event.client_y()) - bounds.y(), bounds.height(), GRID_ROWS);
                    add(*kind, x, y);
                }>
                <PreviewFrame widgets=widgets simulate=editor.simulate.read_only() />
                <For each=move || widgets.with(|items| items.iter().map(|item| item.id.clone()).collect::<Vec<_>>())
                    key=String::clone children=move |id| view! { <Handles editor=editor canvas=canvas id=id /> } />
            </div>
        </section>
    }
}

#[component]
fn Handles(editor: Editor, canvas: NodeRef<html::Div>, id: String) -> impl IntoView {
    let id = StoredValue::new(id);
    let placement = Memo::new(move |_| {
        editor.draft.with(|draft| {
            id.with_value(|id| {
                draft
                    .widgets
                    .iter()
                    .find(|w| &w.id == id)
                    .map(|w| w.placement.clone())
            })
        })
    });
    let selected =
        Memo::new(move |_| id.with_value(|id| editor.selected.with(|s| s.as_ref() == Some(id))));
    let name = placement.with_untracked(|p| {
        p.as_ref()
            .map(|p| label(kind(&p.settings)))
            .unwrap_or_else(|| i18n::t("builder.widget_fallback"))
    });
    view! {
        <div class="ob-handles" class:ob-selected=selected style=move || placement.with(|p| p.as_ref().map(|p| {
            let pct = |n, extent| f64::from(n) * 100.0 / f64::from(extent);
            format!("left:{}%;top:{}%;width:{}%;height:{}%;z-index:{}", pct(p.grid_x, GRID_COLS), pct(p.grid_y, GRID_ROWS),
                pct(p.grid_w, GRID_COLS), pct(p.grid_h, GRID_ROWS), if selected.get() { 101 } else { p.z_order + 1 })
        }).unwrap_or_default())>
            <Handle editor=editor id=id canvas=canvas name=name.clone() resize=false />
            <Handle editor=editor id=id canvas=canvas name=name resize=true />
        </div>
    }
}

#[derive(Clone, Copy)]
struct Gesture {
    pointer: i32,
    start_x: i32,
    start_y: i32,
    rect: Rect,
}

#[component]
fn Handle(
    editor: Editor,
    id: StoredValue<String>,
    canvas: NodeRef<html::Div>,
    name: String,
    resize: bool,
) -> impl IntoView {
    let button = NodeRef::<html::Button>::new();
    let gesture = RwSignal::new(None::<Gesture>);
    let select = move || editor.selected.set(Some(id.get_value()));
    let rect = move || {
        editor.draft.with_untracked(|draft| {
            id.with_value(|id| {
                draft
                    .widgets
                    .iter()
                    .find(|w| &w.id == id)
                    .map(|w| Rect::from(&w.placement))
            })
        })
    };
    let transform = move |start: Rect, dx, dy| {
        if editor.busy.get_untracked() {
            return;
        }
        let new = start.drag(dx, dy, resize);
        if rect() != Some(new) {
            editor.draft.update(|draft| {
                id.with_value(|id| {
                    if let Some(instance) = draft.widgets.iter_mut().find(|w| &w.id == id) {
                        new.apply(&mut instance.placement);
                    }
                })
            });
        }
    };
    let handle_aria = if resize {
        i18n::t_args("builder.resize_widget_aria", &[("name", name.as_str())])
    } else {
        i18n::t_args("builder.move_widget_aria", &[("name", name.as_str())])
    };
    view! {
        <button node_ref=button type="button" class=if resize { "ob-resize" } else { "ob-move" }
            aria-label=handle_aria
            aria-pressed=move || (!resize).then(|| id.with_value(|id| editor.selected.with(|s| s.as_ref() == Some(id))).to_string())
            on:click=move |event| { event.stop_propagation(); select(); }
            on:pointerdown=move |event: web_sys::PointerEvent| {
                if event.button() != 0 || !event.is_primary() || editor.busy.get_untracked() { return; }
                let (Some(button), Some(rect)) = (button.get_untracked(), rect()) else { return; };
                select();
                let pointer = event.pointer_id();
                if button.set_pointer_capture(pointer).is_ok() {
                    gesture.set(Some(Gesture { pointer, start_x: event.client_x(), start_y: event.client_y(), rect }));
                }
            }
            on:pointermove=move |event: web_sys::PointerEvent| {
                let (Some(g), Some(canvas)) = (gesture.get_untracked(), canvas.get_untracked()) else { return; };
                if event.pointer_id() != g.pointer { return; }
                let bounds = canvas.get_bounding_client_rect();
                transform(g.rect, snap_delta(f64::from(event.client_x() - g.start_x), bounds.width(), GRID_COLS),
                    snap_delta(f64::from(event.client_y() - g.start_y), bounds.height(), GRID_ROWS));
            }
            on:lostpointercapture=move |_| gesture.set(None)
            on:keydown=move |event: web_sys::KeyboardEvent| {
                // i18n-ignore
                if matches!(event.key().as_str(), "Backspace" | "Delete") {
                    event.prevent_default();
                    // Acts on the current selection only (click or the inspector's "Selected
                    // widget" dropdown), never on whichever handle merely has keyboard focus —
                    // Tab-ing through handles must stay non-destructive.
                    editor.remove_selected();
                    return;
                }
                let (dx, dy) = match event.key().as_str() {
                    "ArrowLeft" => (-1, 0), "ArrowRight" => (1, 0), "ArrowUp" => (0, -1), "ArrowDown" => (0, 1), _ => return,
                };
                event.prevent_default();
                select();
                if let Some(rect) = rect() { transform(rect, dx, dy); }
            }>
            {if resize { String::new() } else { name }}
        </button>
    }
}
