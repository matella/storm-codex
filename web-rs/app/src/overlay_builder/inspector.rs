use super::{
    canvas::{kind, label},
    Editor,
};
use leptos::{prelude::*, web_sys};
use storm_web_app::overlay_builder_model::Rect;
use storm_web_core::{
    i18n,
    overlay_layout::{
        simulation::Kind, PlayerName, WidgetPlacement, WidgetSettings, GRID_COLS, GRID_ROWS,
    },
};

#[component]
pub(super) fn Inspector(editor: Editor) -> impl IntoView {
    let items = Memo::new(move |_| {
        editor.draft.with(|draft| {
            draft
                .widgets
                .iter()
                .map(|w| (w.id.clone(), label(kind(&w.placement.settings))))
                .collect::<Vec<_>>()
        })
    });
    view! {
        <section class="ob-inspector" aria-label=i18n::t("builder.widget_settings_aria")>
            <label for="ob-field-selected-widget">{i18n::t("builder.selected_widget")}</label>
            <select id="ob-field-selected-widget"
                prop:value=move || editor.selected.get().unwrap_or_default()
                on:change=move |event| {
                let id = event_target_value(&event);
                editor.selected.set((!id.is_empty()).then_some(id));
            }>
                <option value="" selected=move || editor.selected.with(Option::is_none)>{i18n::t("builder.select_widget")}</option>
                {move || items.get().into_iter().enumerate().rev().map(|(index, (id, label))| {
                    let num_s = (index + 1).to_string();
                    let opt = i18n::t_args("builder.layer_label", &[("num", num_s.as_str()), ("label", label.as_str())]);
                    view! {
                        <option value=id.clone() selected=move || editor.selected.with(|s| s.as_ref() == Some(&id))>
                            {opt}
                        </option>
                    }
                }).collect_view()}
            </select>
            {move || editor.selected.get().map(|id| view! { <Options editor=editor id=id /> })}
        </section>
    }
}

#[component]
fn Options(editor: Editor, id: String) -> impl IntoView {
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
    let update = move |edit: &dyn Fn(&mut WidgetPlacement)| {
        editor.draft.update(|draft| {
            id.with_value(|id| {
                if let Some(w) = draft.widgets.iter_mut().find(|w| &w.id == id) {
                    edit(&mut w.placement);
                }
            })
        })
    };
    let widget = placement.with_untracked(|p| p.as_ref().map(|p| kind(&p.settings)));
    let simulation = widget.and_then(Kind::from_widget);
    let edit_name = move |event| {
        let input = event_target::<web_sys::HtmlInputElement>(&event);
        let text = input.value();
        if let Ok(name) = PlayerName::try_from(text.clone()) {
            update(&|p| {
                if let WidgetSettings::Widget(options) = &mut p.settings {
                    options.me = (!text.is_empty()).then(|| name.clone());
                }
            });
        } else {
            input.set_value(&player_name(placement));
        }
    };
    view! {
        <div class="ob-fields">
            {[
                // i18n-ignore
                (i18n::t("builder.field_x"), "ob-field-x", false),
                // i18n-ignore
                (i18n::t("builder.field_y"), "ob-field-y", false),
                // i18n-ignore
                (i18n::t("builder.field_w"), "ob-field-w", true),
                // i18n-ignore
                (i18n::t("builder.field_h"), "ob-field-h", true),
            ]
                .into_iter().enumerate().map(|(index, (label, field_id, resize))| {
                    let value = move || placement.with(|p| p.as_ref().map(field_values).unwrap_or_default()[index]);
                    let horizontal = index % 2 == 0;
                    view! {
                        <label for=field_id>{label}</label>
                        <input id=field_id type="number" step="1" min=if resize { 1 } else { 0 }
                            max=move || placement.with(|p| p.as_ref().map(|p| match index {
                                0 => GRID_COLS - p.grid_w, 1 => GRID_ROWS - p.grid_h,
                                2 => GRID_COLS - p.grid_x, _ => GRID_ROWS - p.grid_y,
                            }).unwrap_or_default())
                            prop:value=move || value().to_string()
                            on:change=move |event| {
                                let input = event_target::<web_sys::HtmlInputElement>(&event);
                                let proposed = input.value_as_number();
                                if proposed.is_finite() {
                                    update(&|p| {
                                        let delta = (proposed.round() as i32).saturating_sub(field_values(p)[index]);
                                        Rect::from(&*p).drag(if horizontal { delta } else { 0 }, if horizontal { 0 } else { delta }, resize).apply(p);
                                    });
                                }
                                input.set_value(&value().to_string());
                            } />
                    }
                }).collect_view()}
            {(widget == Some(storm_web_core::overlay_layout::WidgetType::Widget)).then(|| view! {
                <label for="ob-field-me">{i18n::t("builder.field_me")}</label>
                <input id="ob-field-me" type="text" maxlength="120" placeholder=i18n::t("builder.configured_operator")
                    prop:value=move || player_name(placement) on:input=edit_name />
            })}
        </div>
        <div class="ob-toolbar">
            {simulation.map(|kind| {
                let active = move || editor.simulate.with(|state| state.active(kind));
                view! {
                    <button type="button" class="ds-btn" class:primary=active
                        aria-pressed=move || active().to_string()
                        on:click=move |_| editor.simulate.update(|state| state.set(kind, !state.active(kind)))>
                        {i18n::t("builder.simulate")}
                    </button>
                }
            })}
            <button type="button" class="ds-btn" disabled=move || placement.with(|p| p.as_ref().is_none_or(|p| p.z_order == 0))
                on:click=move |_| editor.draft.update(|draft| id.with_value(|id| draft.layer(id, -1)))>{i18n::t("builder.move_layer_back")}</button>
            <button type="button" class="ds-btn" disabled=move || placement.with(|p| p.as_ref().is_none_or(|p| editor.draft.with(|draft| p.z_order as usize + 1 >= draft.widgets.len())))
                on:click=move |_| editor.draft.update(|draft| id.with_value(|id| draft.layer(id, 1)))>{i18n::t("builder.move_layer_forward")}</button>
            <button type="button" class="ds-btn danger" on:click=move |_| editor.remove_selected()>{i18n::t("builder.remove_widget")}</button>
        </div>
    }
}

fn field_values(p: &WidgetPlacement) -> [i32; 4] {
    [p.grid_x, p.grid_y, p.grid_w, p.grid_h]
}

fn player_name(placement: Memo<Option<WidgetPlacement>>) -> String {
    placement.with(|p| match p.as_ref().map(|p| &p.settings) {
        Some(WidgetSettings::Widget(options)) => {
            options.me.clone().map(String::from).unwrap_or_default()
        }
        _ => String::new(),
    })
}
