mod canvas;
mod inspector;

use leptos::{ev, prelude::*, web_sys};
use serde_json::Value as J;
use storm_web_app::overlay_builder_model::Draft;
use storm_web_core::{
    i18n, net,
    overlay_layout::{
        parse_layout, parse_summaries, save_layout_json, simulation::Simulations, valid_text,
        OverlayLayoutSummary, SaveOverlayLayout,
    },
    route::app_href,
};
use wasm_bindgen_futures::spawn_local;

const API: &str = "/api/admin/overlay-layouts";
const CUSTOM: &str = "/overlay/custom";

async fn request(
    method: &str,
    path: &str,
    body: Option<SaveOverlayLayout>,
) -> Result<String, String> {
    let body = body.map(|data| save_layout_json(&data));
    let (status, text) = net::write(method, path, body, None)
        .await
        .map_err(|_| i18n::t("builder.err_unreachable"))?;
    match status {
        200..=299 => Ok(text),
        401 => Err(i18n::t("builder.err_unauthorized")),
        404 => Err(i18n::t("builder.err_not_found")),
        _ => {
            let st = status.to_string();
            Err(i18n::t_args("builder.err_http", &[("status", st.as_str())]))
        }
    }
}

async fn read<T>(
    method: &str,
    path: &str,
    body: Option<SaveOverlayLayout>,
    parse: fn(&J) -> Option<T>,
) -> Result<T, String> {
    let v: J = serde_json::from_str(&request(method, path, body).await?)
        .map_err(|_| i18n::t("builder.err_unreadable"))?;
    parse(&v).ok_or_else(|| i18n::t("builder.err_unreadable"))
}

#[derive(Clone, Copy)]
struct Editor {
    draft: RwSignal<Draft>,
    selected: RwSignal<Option<String>>,
    simulate: RwSignal<Simulations>,
    serial: RwSignal<u64>,
    saved: RwSignal<SaveOverlayLayout>,
    layouts: RwSignal<Vec<OverlayLayoutSummary>>,
    available: RwSignal<bool>,
    busy: RwSignal<bool>,
    error: RwSignal<Option<String>>,
    notice: RwSignal<String>,
}

impl Editor {
    fn new() -> Self {
        let draft = Draft::default();
        Self {
            saved: RwSignal::new(draft.payload()),
            draft: RwSignal::new(draft),
            selected: RwSignal::new(None),
            simulate: RwSignal::new(Simulations::default()),
            serial: RwSignal::new(0),
            layouts: RwSignal::new(Vec::new()),
            available: RwSignal::new(false),
            busy: RwSignal::new(false),
            error: RwSignal::new(None),
            notice: RwSignal::new(String::new()),
        }
    }

    fn fresh_key(self) -> String {
        self.serial.update(|n| *n += 1);
        // i18n-ignore
        format!("draft-{}", self.serial.get_untracked())
    }

    fn dirty(self) -> bool {
        self.draft
            .with(|draft| self.saved.with(|saved| draft.payload() != *saved))
    }

    fn can_discard(self) -> bool {
        !untrack(|| self.dirty()) || net::confirm(&i18n::t("builder.discard_confirm"))
    }

    fn set_draft(self, draft: Draft) {
        self.selected.set(None);
        self.simulate.set(Simulations::default());
        self.saved.set(draft.payload());
        self.draft.set(draft);
    }

    /// Removes the selected widget, if any (used by both the inspector's "Remove widget" button
    /// and the canvas handle's Backspace/Delete key). Clears that widget kind's simulate flag so
    /// a later re-added widget of the same kind starts with Simulate off, regardless of which
    /// removal path was used.
    fn remove_selected(self) {
        let Some(id) = self.selected.get_untracked() else {
            return;
        };
        self.selected.set(None);
        self.draft.update(|draft| {
            let removed_kind = draft
                .widgets
                .iter()
                .find(|w| w.id == id)
                .map(|w| canvas::kind(&w.placement.settings))
                .and_then(storm_web_core::overlay_layout::simulation::Kind::from_widget);
            draft.widgets.retain(|widget| widget.id != id);
            draft.normalize_layers();
            if let Some(kind) = removed_kind {
                let still_present = draft.widgets.iter().any(|w| {
                    storm_web_core::overlay_layout::simulation::Kind::from_widget(canvas::kind(
                        &w.placement.settings,
                    )) == Some(kind)
                });
                if !still_present {
                    self.simulate.update(|state| state.set(kind, false));
                }
            }
        });
    }

    fn begin(self) -> bool {
        if self.busy.get_untracked() {
            return false;
        }
        self.busy.set(true);
        self.error.set(None);
        self.notice.set(String::new());
        true
    }

    fn finish<T>(self, result: Result<T, String>, accept: impl FnOnce(T)) {
        // Don't apply a response once the route (and its signals) has been disposed.
        if self.busy.try_set(false).is_some() {
            return;
        }
        match result {
            Ok(value) => accept(value),
            Err(error) => self.error.set(Some(error)),
        }
    }

    fn reload(self) {
        if !self.begin() {
            return;
        }
        spawn_local(async move {
            // i18n-ignore
            let result = read("GET", API, None, parse_summaries).await;
            self.finish(result, |layouts| {
                self.layouts.set(layouts);
                self.available.set(true);
            });
        });
    }

    fn open(self, id: String) {
        if !self.can_discard() || !self.begin() {
            return;
        }
        spawn_local(async move {
            // i18n-ignore
            let result = read("GET", &format!("{API}/{id}"), None, parse_layout).await;
            self.finish(result, |layout| {
                let mut draft = Draft {
                    id: Some(layout.summary.id),
                    name: layout.summary.name,
                    widgets: layout.widgets,
                };
                for instance in &mut draft.widgets {
                    instance.id = self.fresh_key();
                }
                draft.normalize_layers();
                self.set_draft(draft);
            });
        });
    }

    fn save(self) {
        let (id, payload) = self
            .draft
            .with_untracked(|draft| (draft.id.clone(), draft.payload()));
        if payload.name.is_empty() || !valid_text(&payload.name) || !self.begin() {
            return;
        }
        let (method, url) = match id {
            // i18n-ignore
            Some(id) => ("PUT", format!("{API}/{id}")),
            // i18n-ignore
            None => ("POST", API.into()),
        };
        spawn_local(async move {
            let result = read(method, &url, Some(payload), parse_layout).await;
            self.finish(result, |layout| {
                self.draft.update(|draft| draft.apply_save(&layout));
                self.saved.set(self.draft.with_untracked(Draft::payload));
                self.layouts.update(|layouts| {
                    layouts.retain(|old| old.id != layout.summary.id);
                    layouts.insert(0, layout.summary);
                });
            });
        });
    }

    fn delete(self) {
        let Some(id) = self.draft.with_untracked(|draft| draft.id.clone()) else {
            return;
        };
        if !net::confirm(&i18n::t("builder.delete_confirm")) || !self.begin() {
            return;
        }
        spawn_local(async move {
            // i18n-ignore
            let result = request("DELETE", &format!("{API}/{id}"), None).await;
            self.finish(result, |_| {
                self.layouts
                    .update(|layouts| layouts.retain(|old| old.id != id));
                self.set_draft(Draft::default());
                self.notice.set(i18n::t("builder.layout_deleted"));
            });
        });
    }

    fn obs_url(self) -> Option<String> {
        self.draft.with(|draft| {
            draft.id.as_ref().map(|id| {
                // i18n-ignore
                format!("{}{}?id={id}", net::origin(), app_href(CUSTOM))
            })
        })
    }
}

#[component]
pub fn OverlayBuilder() -> impl IntoView {
    let editor = Editor::new();
    editor.reload();
    let unload = window_event_listener(ev::beforeunload, move |event| {
        if untrack(|| editor.dirty()) {
            event.prevent_default();
            event.set_return_value("");
        }
    });
    on_cleanup(move || unload.remove());
    let current_id = Memo::new(move |_| editor.draft.with(|draft| draft.id.clone()));
    let name_valid = move || {
        editor.draft.with(|draft| {
            let name = draft.name.trim();
            !name.is_empty() && valid_text(name)
        })
    };
    view! {
        <section class="ob-page">
            <header>
                <div class="ds-kicker">{i18n::t("builder.kicker")}</div>
                <h1 class="ds-title" tabindex="-1">{i18n::t("nav.overlay_builder")}</h1>
                <p>{i18n::t("builder.subtitle")}</p>
                <p class="ob-waiting-url">
                    <label for="ob-field-waiting-url">{i18n::t("loading.waiting_scene")}</label>
                    <input id="ob-field-waiting-url" class="ds-input" type="url" readonly
                        prop:value=format!("{}{}?scene=waiting", net::origin(), app_href("/overlay/custom")) />
                </p>
            </header>
            <div class="ob-toolbar">
                <label for="ob-field-saved-layouts">{i18n::t("builder.saved_layouts")}</label>
                <select id="ob-field-saved-layouts" disabled=move || editor.busy.get() || !editor.available.get()
                    prop:value=move || current_id.get().unwrap_or_default()
                    on:change=move |ev| {
                    let target = event_target::<web_sys::HtmlSelectElement>(&ev);
                    let id = target.value();
                    target.set_value(current_id.get_untracked().as_deref().unwrap_or_default());
                    if !id.is_empty() { editor.open(id); }
                }>
                    <option value="" selected=move || current_id.get().is_none()>{i18n::t("builder.select_layout")}</option>
                    {move || editor.layouts.get().into_iter().map(|summary| {
                        let id = summary.id;
                        view! { <option value=id.clone() selected=move || current_id.with(|current| current.as_ref() == Some(&id))>{summary.name}</option> }
                    }).collect_view()}
                </select>
                <button type="button" class="ds-btn" disabled=move || editor.busy.get() on:click=move |_| editor.reload()>{i18n::t("builder.reload_layouts")}</button>
                <button type="button" class="ds-btn" disabled=move || editor.busy.get() || !editor.available.get()
                    on:click=move |_| if editor.can_discard() {
                        editor.error.set(None);
                        editor.notice.set(String::new());
                        editor.set_draft(Draft::default());
                    }>{i18n::t("builder.new_layout")}</button>
            </div>
            <Show when=move || editor.error.with(Option::is_some)>
                <div class="ob-error" role="alert">{move || editor.error.get()} " " <a href=app_href("/admin")>{i18n::t("builder.open_admin")}</a></div>
            </Show>
            <div role="status">{move || editor.notice.get()}</div>
            <Show when=move || editor.busy.get() && !editor.available.get()><crate::loading::LoadingBlock label=i18n::t("loading.layouts") shape=crate::loading::Shape::Replay /></Show>
            <Show when=move || editor.available.get()>
                <fieldset class="ob-editor" disabled=move || editor.busy.get()>
                    <legend class="ob-sr">{i18n::t("builder.editor_legend")}</legend>
                    <div class="ob-toolbar">
                        <label for="ob-field-layout-name">{i18n::t("builder.layout_name")}</label>
                        <input id="ob-field-layout-name" type="text" prop:value=move || editor.draft.with(|draft| draft.name.clone())
                            on:input=move |ev| editor.draft.update(|draft| draft.name = event_target_value(&ev)) />
                        <button type="button" class="ds-btn primary" disabled=move || !name_valid() || (current_id.get().is_some() && !editor.dirty())
                            on:click=move |_| editor.save()>{i18n::t("builder.save_layout")}</button>
                        <button type="button" class="ds-btn" disabled=move || current_id.get().is_none()
                            on:click=move |_| editor.delete()>{i18n::t("builder.delete_layout")}</button>
                        <span role="status">
                            {move || editor.busy.get().then(|| view! { <crate::loading::ActivityText label=i18n::t("loading.refresh") /> })}
                            {move || (!editor.busy.get()).then(|| if editor.dirty() { i18n::t("builder.unsaved_changes") } else if current_id.get().is_some() { i18n::t("builder.saved") } else { i18n::t("builder.new_draft") })}
                        </span>
                    </div>
                    <Show when=move || !name_valid()><p class="ob-hint">{i18n::t("builder.name_hint")}</p></Show>
                    <Show when=move || current_id.get().is_some()>
                        <div class="ob-toolbar ob-url">
                            <label for="ob-field-obs-url">{i18n::t("builder.obs_url")}</label>
                            <input id="ob-field-obs-url" type="text" readonly prop:value=move || editor.obs_url().unwrap_or_default() />
                            <button type="button" class="ds-btn" on:click=move |_| {
                                let Some(url) = editor.obs_url() else { return; };
                                spawn_local(async move {
                                    let result = net::copy_text(&url).await;
                                    let _ = editor.notice.try_set(if result.is_ok() {
                                        i18n::t("builder.obs_url_copied")
                                    } else {
                                        i18n::t("builder.clipboard_unavailable")
                                    });
                                });
                            }>{i18n::t("builder.copy_obs_url")}</button>
                        </div>
                    </Show>
                    <canvas::Canvas editor=editor />
                    <inspector::Inspector editor=editor />
                </fieldset>
            </Show>
        </section>
    }
}
