//! `ds` pieces for games: result pips, mode and award tags, K/D/A, the game card, the search field.
//! Port of `components/ds/match.tsx`, `Pips` of `ds/index.tsx` and `SearchSelect.tsx`.

use leptos::prelude::*;
use storm_web_core::{
    dashboard::kda,
    i18n,
    maps::{display_option_label, resolve_option_key},
    net,
    session::{award_label, fmt_dur, mode_badge, MatchPlayer, MatchSummary},
};

use crate::ui::{use_dim, use_maps, Link, Portrait, Tone};

/// One pip per game: `w` for a win, `l` for a loss.
#[component]
pub fn Pips(games: Vec<bool>) -> impl IntoView {
    view! {
        <span class="ds-pips">
            {games.into_iter().map(|w| view! { <i class=if w { "w" } else { "l" }></i> }).collect_view()}
        </span>
    }
}

/// Mode label (Storm League, ARAM...) coloured by family; `short` shows the code instead.
#[component]
pub fn ModeTag(mode: Option<i64>, #[prop(optional)] short: bool) -> impl IntoView {
    let (code, cls) = mode_badge(mode);
    // i18n-ignore
    let fam = if cls == "b-sl" {
        // i18n-ignore
        "sl"
    // i18n-ignore
    } else if code == "ARAM" {
        // i18n-ignore
        "aram"
    } else {
        // i18n-ignore
        "qm"
    };
    let long = storm_web_core::card::mode_name(mode);
    let label = if short {
        code.to_string()
    } else {
        long.clone()
    };
    view! { <span class=format!("ds-mode {fam}") title=long>{label}</span> }
}

/// Award tag: MVP in gold, the others outlined.
#[component]
pub fn AwardTag(raw: Option<String>) -> impl IntoView {
    award_label(raw.as_deref()).map(|aw| {
        if aw.mvp {
            view! { <span class="ds-tag mvp">{i18n::t("award.mvp_badge")}</span> }.into_any()
        } else {
            view! { <span class="ds-tag award" title=aw.label.clone()>{format!("{} {}", aw.icon, aw.label)}</span> }.into_any()
        }
    })
}

#[component]
pub fn Kda(p: MatchPlayer) -> impl IntoView {
    let (k, d, a) = kda(&p);
    view! { <span class="ds-kda">{k}<i>"/"</i>{d}<i>"/"</i>{a}</span> }
}

/// Game of the operator (Session): map banner, hero, K/D/A, result, award.
#[component]
pub fn GameCard(m: MatchSummary, me: MatchPlayer, won: bool) -> impl IntoView {
    let dim = use_dim();
    let map_labels = use_maps();
    let map = m.map.clone().unwrap_or_default();
    let art = storm_web_core::aggregates::has_map_art(&map);
    let t = m.played_at.as_deref().map(net::hhmm).unwrap_or_default();
    let aw = award_label(me.award.as_deref());
    let hero = me.hero.clone();
    let map_title = m.map.clone();
    let hero_sub = hero.clone();
    let dur = fmt_dur(m.length);
    view! {
        <Link to=format!("/match/{}", m.id) class=format!("ds-gcard {}", if won { "w" } else { "l" })>
            <div class=if art { "ds-gcard-map" } else { "ds-gcard-map noart" } style=if art { crate::ui::map_art(&map) } else { String::new() }>
                <ModeTag mode=m.mode /><span class="time">{t}</span>
            </div>
            <div class="ds-gcard-body">
                {hero.map(|h| view! { <Portrait hero=h size=56 tone=if won { Tone::Pick } else { Tone::Loss } /> })}
                <div style="min-width: 0">
                    <strong>{move || map_title.as_deref().map_or_else(|| "?".into(), |k| map_labels.with(|ml| ml.label(k)))}</strong>
                    <em>{move || format!("{} · {}", hero_sub.as_deref().map_or_else(|| "?".into(), |h| dim.with(|d| d.label(h))), dur)}</em>
                    <Kda p=me />
                </div>
                <span class="ds-res">{if won { i18n::t("result.win") } else { i18n::t("result.loss") }}</span>
            </div>
            {match aw {
                Some(a) => view! { <div class="ds-gcard-aw">{if a.mvp { i18n::t("award.mvp_badge") } else { format!("◆ {}", a.label) }}</div> }.into_any(),
                None => view! { <div class="ds-gcard-aw none">{i18n::t("match.no_award")}</div> }.into_any(),
            }}
        </Link>
    }
}

/// Filter field with a text search: an input and a native `<datalist>` (typeahead); ✕ clears it.
/// `options` carries `(english_key, display_label)` pairs so the user sees localized names while
/// `value` and `on_change` keep the English keys.
#[component]
pub fn SearchSelect(
    options: Signal<Vec<(String, String)>>,
    value: Signal<String>,
    on_change: impl Fn(String) + Copy + Send + Sync + 'static,
    #[prop(into)] placeholder: String,
    #[prop(optional, into)] aria_label: Option<String>,
    #[prop(into)] style: String,
    id: &'static str,
    #[prop(into)] clear_label: String,
    #[prop(optional)] input_ref: Option<NodeRef<leptos::html::Input>>,
) -> impl IntoView {
    let input_ref = input_ref.unwrap_or_default();
    let aria_label = aria_label.unwrap_or_else(|| placeholder.clone());
    let pad = move || {
        if value.with(String::is_empty) {
            String::new()
        } else {
            "; padding-right: 28px".to_string()
        }
    };
    view! {
        <span style="position: relative; display: inline-flex; align-items: center">
            <input node_ref=input_ref list=id class="ds-input"
                prop:value=move || options.with(|o| display_option_label(&value.get(), o))
                placeholder=placeholder
                aria-label=aria_label
                style=move || format!("{style}{}", pad())
                on:input=move |e| {
                    let typed = event_target_value(&e);
                    on_change(options.with_untracked(|o| resolve_option_key(&typed, o)));
                } />
            <Show when=move || !value.with(String::is_empty)>
                <button type="button" aria-label=clear_label.clone() title=clear_label.clone() on:click=move |_| {
                    if let Some(input) = input_ref.get() { let _ = input.focus(); }
                    on_change(String::new());
                } style="position: absolute; right: 4px; cursor: pointer; background: none; border: 0; padding: 4px; color: var(--text-2); font-size: 11px; line-height: 1">"✕"</button>
            </Show>
            <datalist id=id>
                {move || options.get().into_iter().map(|(_, label)| view! { <option value=label></option> }).collect_view()}
            </datalist>
        </span>
    }
}
