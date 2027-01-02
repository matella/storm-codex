//! Shared talent icon, build-strip, copy-code, and left-to-right 7-column `TalentTreePanel`
//! components. Uses plain safe `web_sys` DOM builders (`create_element` + `set_text_content`,
//! zero `inner_html`) and event delegation to stay lean under the `1.35 MB br` app cap.

use std::collections::{BTreeMap, HashMap};

use leptos::{prelude::*, task::spawn_local, wasm_bindgen::JsCast, web_sys};
use storm_web_core::{
    aggregates::{bar_class, tone, AggFilter},
    herodetail::{
        decamelize, decode_hots_build, default_or_top_build, encode_hots_build,
        encode_picks_hots_build, highest_wr_selection, most_picked_selection, selection_from_picks,
        selection_to_build_picks, talent_icon_src, talent_selection_query, DimTalent, HeroTalents,
        SavedBuild, TalentStat, TALENT_TIER_LEVELS,
    },
    heroes::Dim,
    i18n, net,
    players::{pct, wr_tone},
    route::{app_href, uri_component},
};

use crate::ui::{fetch_operator_stats_json, use_dim, use_talents};

#[allow(clippy::expect_used)]
#[inline(never)]
pub(crate) fn el(tag: &str, cls: &str) -> web_sys::Element {
    let e = document().create_element(tag).expect("create_element");
    if !cls.is_empty() {
        let _ = e.set_attribute("class", cls);
    }
    e
}

#[allow(clippy::expect_used)]
#[inline(never)]
pub(crate) fn svg_el(tag: &str, attrs: &[(&str, &str)]) -> web_sys::Element {
    // i18n-ignore
    let e = document()
        // i18n-ignore
        .create_element_ns(Some("http://www.w3.org/2000/svg"), tag)
        .expect("create_element_ns");
    for (k, v) in attrs {
        let _ = e.set_attribute(k, v);
    }
    e
}

#[inline(never)]
pub(crate) fn attr(e: &web_sys::Element, k: &str, v: &str) {
    let _ = e.set_attribute(k, v);
}

#[inline(never)]
pub(crate) fn kid(p: &web_sys::Element, c: &web_sys::Element) {
    let _ = p.append_child(c);
}

#[inline(never)]
pub(crate) fn txt(tag: &str, cls: &str, text: &str) -> web_sys::Element {
    let e = el(tag, cls);
    e.set_text_content(Some(text));
    e
}

#[inline(never)]
pub(crate) fn el_attr(tag: &str, cls: &str, k: &str, v: &str) -> web_sys::Element {
    let e = el(tag, cls);
    attr(&e, k, v);
    e
}

#[inline(never)]
pub(crate) fn btn(cls: &str, text: &str, action: &str) -> web_sys::Element {
    // i18n-ignore
    let e = txt("button", cls, text);
    // i18n-ignore
    attr(&e, "type", "button");
    // i18n-ignore
    attr(&e, "data-act", action);
    e
}

#[inline(never)]
pub(crate) fn closest_el(ev: &web_sys::MouseEvent, sel: &str) -> Option<web_sys::Element> {
    ev.target()
        .and_then(|x| x.dyn_into::<web_sys::Element>().ok())
        .and_then(|e| e.closest(sel).ok().flatten())
}

#[inline(never)]
pub(crate) fn set_input_val(e: &web_sys::Element, v: &str) {
    if let Ok(hi) = e.clone().dyn_into::<web_sys::HtmlInputElement>() {
        hi.set_value(v);
    }
}

#[inline(never)]
pub(crate) fn fmt_f1(v: f64) -> String {
    format!("{v:.1}")
}

#[inline(never)]
pub(crate) fn fmt_pct1(v: f64) -> String {
    format!("{v:.1}%")
}

#[inline(never)]
pub(crate) fn fmt_pct0(v: f64) -> String {
    format!("{v:.0}%")
}

#[inline(never)]
fn host_input(host: &web_sys::Element, role: &str) -> Option<web_sys::HtmlInputElement> {
    // i18n-ignore
    host.query_selector(&format!("[data-role='{role}']"))
        .ok()
        .flatten()
        .and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok())
}

#[inline(never)]
fn fmt_lvl(pref: &str, lvl: i64) -> String {
    format!("{pref}{lvl}")
}

#[inline(never)]
fn fmt_title_pair(a: &str, b: &str) -> String {
    format!("{a} · {b}")
}

#[inline(never)]
fn handle_copy_click(ev: web_sys::MouseEvent) {
    // i18n-ignore
    if let Some(t) = closest_el(&ev, "[data-act='copy']") {
        copy_target(&t);
    }
}

#[inline(never)]
fn copy_target(t: &web_sys::Element) {
    // i18n-ignore
    if let Some(val) = t.get_attribute("data-val") {
        spawn_local(async move {
            let _ = net::copy_text(&val).await;
        });
        flash_copied(t);
    }
}

fn fallback_glyph(ability_type: Option<&str>, label: &str) -> String {
    ability_type
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(1).collect::<String>().to_uppercase())
        .or_else(|| {
            label
                .chars()
                .find(|c| c.is_alphanumeric())
                .map(|c| c.to_uppercase().to_string())
        })
        .unwrap_or_else(|| "?".to_string())
}

/// Safe DOM icon square with fallback glyph underneath (revealed by capture-phase `error` handler)
/// and `#1..#5` corner slot number badge.
fn icon_el(
    icon: Option<&str>,
    sort: Option<i64>,
    ability_type: Option<&str>,
    label: &str,
    size: u32,
    rev: Option<&str>,
) -> web_sys::Element {
    // i18n-ignore
    let wrap = el("span", "ds-ticon");
    // i18n-ignore
    attr(&wrap, "style", &format!("--ts:{size}px"));
    // i18n-ignore
    attr(&wrap, "title", label);
    // i18n-ignore
    let fb = txt("span", "ds-ticon-fb", &fallback_glyph(ability_type, label));
    if let Some(url) = icon.and_then(|f| talent_icon_src(f, rev)) {
        // i18n-ignore
        let img = el("img", "");
        // i18n-ignore
        attr(&img, "src", &url);
        // i18n-ignore
        attr(&img, "alt", "");
        // i18n-ignore
        attr(&img, "loading", "lazy");
        // i18n-ignore
        attr(&img, "decoding", "async");
        // i18n-ignore
        attr(&fb, "style", "display:none");
        kid(&wrap, &fb);
        kid(&wrap, &img);
    } else {
        kid(&wrap, &fb);
    }
    if let Some(n) = sort.filter(|&n| (1..=9).contains(&n)) {
        // i18n-ignore
        kid(&wrap, &txt("b", "ds-ticon-num", &n.to_string()));
    }
    wrap
}

/// Reveals the fallback glyph when a talent `<img>` fails to load (capture-phase, 1 listener).
fn on_img_error(ev: web_sys::ErrorEvent) {
    let Some(t) = ev
        .target()
        .and_then(|x| x.dyn_into::<web_sys::Element>().ok())
    else {
        return;
    };
    // i18n-ignore
    if !t.tag_name().eq_ignore_ascii_case("IMG") {
        return;
    }
    // i18n-ignore
    attr(&t, "style", "display:none");
    if let Some(prev) = t.previous_element_sibling() {
        // i18n-ignore
        let _ = prev.remove_attribute("style");
    }
}

fn flash_copied(target: &web_sys::Element) {
    if let Some(orig) = target
        // i18n-ignore
        .get_attribute("data-lbl")
        .or_else(|| target.text_content())
    {
        // i18n-ignore
        attr(target, "data-lbl", &orig);
        target.set_text_content(Some(&i18n::t("talents.copied")));
        let c = target.clone();
        net::after_ms(1600, move || {
            // i18n-ignore
            if let Some(l) = c.get_attribute("data-lbl") {
                c.set_text_content(Some(&l));
            }
        });
    }
}

fn copy_el(code: &str, label: &str, primary: bool) -> web_sys::Element {
    let b = btn(
        if primary {
            // i18n-ignore
            "ds-btn primary ds-tcopy"
        } else {
            // i18n-ignore
            "ds-btn small ds-tcopy"
        },
        label,
        // i18n-ignore
        "copy",
    );
    // i18n-ignore
    attr(&b, "data-val", code);
    // i18n-ignore
    attr(&b, "title", code);
    b
}

/// Compact clipboard copy button for a `[T...,Hero]` code (used by `companion.rs`).
pub fn copy_code_btn(code: String, label: String, primary: bool) -> AnyView {
    let cls = if primary {
        // i18n-ignore
        "ds-btn primary ds-tcopy"
    } else {
        // i18n-ignore
        "ds-btn small ds-tcopy"
    };
    let title = code.clone();
    let on_click = move |ev: web_sys::MouseEvent| {
        let val = code.clone();
        spawn_local(async move {
            let _ = net::copy_text(&val).await;
        });
        if let Some(t) = ev
            .current_target()
            .and_then(|x| x.dyn_into::<web_sys::Element>().ok())
        {
            flash_copied(&t);
        }
    };
    view! { <button type="button" class=cls title=title on:click=on_click>{label}</button> }
        .into_any()
}

fn build_row_el(
    picks: &[(i64, String)],
    hero: &str,
    talents: &HashMap<String, DimTalent>,
    dim: &Dim,
    rev: Option<&str>,
    show_copy: bool,
    compact: bool,
) -> web_sys::Element {
    // i18n-ignore
    let root = el(
        "div", // i18n-ignore
        if compact {
            "ds-brow compact" // i18n-ignore
        } else {
            "ds-brow" // i18n-ignore
        },
    );
    // i18n-ignore
    let items = el("div", "ds-brow-items");
    let lvl_pref = i18n::t("hero.level_prefix");
    let icon_size = if compact { 24 } else { 32 };
    let mut by_tier = BTreeMap::new();
    for (tier, tid) in picks {
        if tid.is_empty() {
            continue;
        }
        by_tier.insert(*tier, tid.clone());
        let info = talents.get(tid);
        let lbl = info
            .map(|d| d.label().to_string())
            .unwrap_or_else(|| decamelize(tid));
        // i18n-ignore
        let item = el("span", "ds-bitem");
        // i18n-ignore
        attr(
            &item,
            "title", // i18n-ignore
            &fmt_title_pair(&fmt_lvl(&lvl_pref, *tier), &lbl),
        );
        kid(
            &item,
            &icon_el(
                info.and_then(|d| d.icon.as_deref()),
                info.and_then(|d| d.sort),
                info.and_then(|d| d.ability_type.as_deref()),
                &lbl,
                icon_size,
                rev,
            ),
        );
        if !compact {
            // i18n-ignore
            let tbox = el("span", "ds-bitem-txt");
            // i18n-ignore
            kid(&tbox, &txt("small", "", &fmt_lvl(&lvl_pref, *tier)));
            // i18n-ignore
            kid(&tbox, &txt("strong", "", &lbl));
            kid(&item, &tbox);
        }
        kid(&items, &item);
    }
    kid(&root, &items);
    if show_copy {
        if let Some(c) = encode_hots_build(&by_tier, &dim.hyperlink_id(hero), talents) {
            kid(&root, &copy_el(&c, &i18n::t("talents.copy_build"), false));
        }
    }
    root
}

/// Horizontal left-to-right build strip of talent icons + `#num` badges + optional `[T...]` copy.
pub fn render_build_row(
    picks: Vec<(i64, String)>,
    hero: &str,
    talents: &HashMap<String, DimTalent>,
    dim: &Dim,
    rev: Option<&str>,
    show_copy: bool,
    compact: bool,
) -> AnyView {
    let built = build_row_el(&picks, hero, talents, dim, rev, show_copy, compact);
    let node_ref = NodeRef::<leptos::html::Div>::new();
    Effect::new(move |_| {
        if let Some(host) = node_ref.get() {
            host.set_text_content(None);
            let _ = host.append_child(&built);
        }
    });
    view! { <div node_ref=node_ref on:click=handle_copy_click on:error:capture=on_img_error></div> }
        .into_any()
}

fn fill_inspector(host: &web_sys::Element, item: Option<&(i64, TalentStat)>, rev: Option<&str>) {
    host.set_text_content(None);
    let Some((tier, t)) = item else {
        return;
    };
    let name = if t.name.is_empty() {
        decamelize(&t.tree_id)
    } else {
        t.name.clone()
    };
    // i18n-ignore
    let box_el = el("div", "tb-insp");
    kid(
        &box_el,
        &icon_el(
            t.icon.as_deref(),
            t.sort,
            t.ability_type.as_deref(),
            &name,
            44,
            rev,
        ),
    );
    // i18n-ignore
    let tx = el("div", "tb-insp-txt");
    // i18n-ignore
    let hd = el("div", "tb-insp-hd");
    // i18n-ignore
    kid(&hd, &txt("strong", "", &name));
    kid(
        &hd,
        &txt(
            // i18n-ignore
            "span",
            // i18n-ignore
            "ds-tag",
            &fmt_lvl(&i18n::t("hero.level_prefix"), *tier),
        ),
    );
    if let Some(ab) = t.ability_type.as_deref().filter(|s| !s.is_empty()) {
        // i18n-ignore
        kid(&hd, &txt("span", "ds-tag", ab));
    }
    if t.is_quest {
        kid(
            &hd,
            &txt("span", "ds-tag award", &i18n::t("talents.quest_badge")), // i18n-ignore
        );
    }
    kid(&tx, &hd);
    if let Some(desc) = t.description.as_deref().filter(|s| !s.is_empty()) {
        // i18n-ignore
        kid(&tx, &txt("p", "tb-insp-desc", desc));
    }
    kid(&box_el, &tx);
    kid(host, &box_el);
}

#[allow(clippy::too_many_arguments)]
fn build_panel_dom(
    hero: &str,
    d: &HeroTalents,
    saved_list: &[SavedBuild],
    sel_now: &BTreeMap<i64, String>,
    only_sel: bool,
    show_saved: bool,
    status_msg: Option<&(bool, String)>,
    import_val: &str,
    import_err: bool,
    save_name_val: &str,
    save_def_val: bool,
    talents_dim: &HashMap<String, DimTalent>,
    dim: &Dim,
    rev: Option<&str>,
) -> web_sys::Element {
    // i18n-ignore
    let wrap = el("div", "tb-inner");
    let lvl_pref = i18n::t("hero.level_prefix");
    let hero_code = dim.hyperlink_id(hero);
    let (def_name, def_sel) = default_or_top_build(saved_list, Some(d), talents_dim);
    let def_code = encode_hots_build(&def_sel, &hero_code, talents_dim);
    let cur_code = encode_hots_build(sel_now, &hero_code, talents_dim);

    // i18n-ignore
    let top = el("div", "tb-top");
    // i18n-ignore
    let sum = el("div", "tb-sum");
    if d.games > 0 {
        let wr = pct(d.wins, d.games);
        let wins = d.wins.to_string();
        let losses = (d.games - d.wins).max(0).to_string();
        let games = d.games.to_string();
        // i18n-ignore
        kid(&sum, &txt("strong", wr_tone(wr), &format!("{wr}%")));
        kid(
            &sum,
            &txt(
                // i18n-ignore
                "span",
                // i18n-ignore
                "muted",
                &i18n::t_args(
                    "common.record_games",
                    &[("wins", &wins), ("losses", &losses), ("games", &games)],
                ),
            ),
        );
    } else {
        kid(&sum, &txt("span", "muted", &i18n::t("talents.no_stats"))); // i18n-ignore
    }
    if !sel_now.is_empty() {
        kid(
            &sum,
            // i18n-ignore
            &txt("span", "ds-tag win", &format!("{}/7", sel_now.len())),
        );
    }
    if let Some((ok, msg)) = status_msg {
        kid(
            &sum,
            // i18n-ignore
            &txt("span", if *ok { "ds-tag win" } else { "ds-tag loss" }, msg),
        );
    }
    kid(&top, &sum);

    // i18n-ignore
    let tools = el("div", "tb-tools");
    kid(
        &tools,
        &btn(
            // i18n-ignore
            if !only_sel { "ds-pill on" } else { "ds-pill" },
            &i18n::t("talents.view_all"),
            // i18n-ignore
            "view_all",
        ),
    );
    let b_sel = btn(
        // i18n-ignore
        if only_sel { "ds-pill on" } else { "ds-pill" },
        &i18n::t("talents.view_selected"),
        // i18n-ignore
        "view_sel",
    );
    if sel_now.is_empty() {
        // i18n-ignore
        attr(&b_sel, "disabled", "");
    }
    kid(&tools, &b_sel);
    if let Some(c) = def_code {
        let cb = copy_el(&c, &i18n::t("talents.copy_default"), true);
        if let Some(n) = def_name {
            // i18n-ignore
            attr(&cb, "title", &fmt_title_pair(&n, &c));
        }
        kid(&tools, &cb);
    }
    if !show_saved {
        let a = txt("a", "ds-btn small", &i18n::t("talents.open_builder")); // i18n-ignore
        attr(
            &a,
            // i18n-ignore
            "href",
            &app_href(&format!("/talents?hero={}", uri_component(hero))),
        );
        kid(&tools, &a);
    }
    kid(&top, &tools);
    kid(&wrap, &top);

    // i18n-ignore
    let strip = el("div", "tb-strip");
    // i18n-ignore
    let slots = el("div", "tb-slots");
    for &lvl in &TALENT_TIER_LEVELS {
        if let Some(tid) = sel_now.get(&lvl) {
            let st = d
                .tiers
                .iter()
                .find(|t| t.tier == lvl)
                .and_then(|tr| tr.talents.iter().find(|x| x.tree_id == *tid));
            let lbl = st
                .filter(|x| !x.name.is_empty())
                .map(|x| x.name.clone())
                .unwrap_or_else(|| decamelize(tid));
            // i18n-ignore
            let slot = btn("tb-slot filled", "", "focus");
            // i18n-ignore
            attr(&slot, "data-tier", &lvl.to_string());
            // i18n-ignore
            attr(&slot, "data-tid", tid);
            // i18n-ignore
            attr(&slot, "title", &lbl);
            kid(
                &slot,
                &icon_el(
                    st.and_then(|x| x.icon.as_deref()),
                    st.and_then(|x| x.sort),
                    st.and_then(|x| x.ability_type.as_deref()),
                    &lbl,
                    34,
                    rev,
                ),
            );
            // i18n-ignore
            kid(
                &slot,
                &txt("span", "tb-slot-lvl", &fmt_lvl(&lvl_pref, lvl)), // i18n-ignore
            );
            kid(&slots, &slot);
        } else {
            // i18n-ignore
            let slot = el("span", "tb-slot empty");
            kid(
                &slot,
                // i18n-ignore
                &txt("span", "tb-slot-dash", &fmt_lvl(&lvl_pref, lvl)),
            );
            kid(&slots, &slot);
        }
    }
    kid(&strip, &slots);

    // i18n-ignore
    let cbar = el("div", "tb-code-bar");
    if let Some(c) = cur_code {
        // i18n-ignore
        kid(&cbar, &txt("code", "mono tb-code", &c));
        kid(&cbar, &copy_el(&c, &i18n::t("talents.copy_build"), false));
        let share = format!(
            // i18n-ignore
            "{}/talents?hero={}&code={}",
            net::origin(),
            uri_component(hero),
            uri_component(&c)
        );
        kid(
            &cbar,
            &copy_el(&share, &i18n::t("talents.copy_link"), false),
        );
    }
    // i18n-ignore
    let presets = el("div", "tb-presets");
    if !def_sel.is_empty() {
        kid(
            &presets,
            &btn("ds-pill", &i18n::t("talents.preset_default"), "preset_def"), // i18n-ignore
        );
    }
    if d.games > 0 {
        kid(
            &presets,
            &btn("ds-pill", &i18n::t("talents.preset_popular"), "preset_pop"), // i18n-ignore
        );
        kid(
            &presets,
            &btn("ds-pill", &i18n::t("talents.preset_winrate"), "preset_wr"), // i18n-ignore
        );
    }
    if !sel_now.is_empty() {
        kid(
            &presets,
            &btn("ds-pill", &i18n::t("hero.talents_clear"), "clear"), // i18n-ignore
        );
    }
    kid(&cbar, &presets);

    // i18n-ignore
    let imp = el("div", "tb-import");
    // i18n-ignore
    let imp_in = el_attr("input", "ds-input tb-imp-in", "type", "text");
    // i18n-ignore
    attr(&imp_in, "data-role", "imp");
    attr(&imp_in, "aria-label", &i18n::t("talents.import_btn")); // i18n-ignore
    attr(
        &imp_in,
        "placeholder", // i18n-ignore
        &i18n::t("talents.import_placeholder"),
    );
    set_input_val(&imp_in, import_val);
    kid(&imp, &imp_in);
    kid(
        &imp,
        &btn("ds-btn small", &i18n::t("talents.import_btn"), "import"), // i18n-ignore
    );
    kid(&cbar, &imp);
    if import_err {
        kid(
            &cbar,
            &txt("span", "ds-tag loss", &i18n::t("talents.import_invalid")), // i18n-ignore
        );
    }
    kid(&strip, &cbar);
    kid(&wrap, &strip);

    if d.tiers.iter().all(|t| t.talents.is_empty()) {
        kid(
            &wrap,
            &txt("div", "ds-empty-row", &i18n::t("hero.talents_empty")), // i18n-ignore
        );
    } else {
        // i18n-ignore
        let sc = el("div", "tb-grid-scroll");
        // i18n-ignore
        let grid = el("div", "tb-grid");
        for tier_row in &d.tiers {
            let lvl = tier_row.tier;
            let picked = sel_now.get(&lvl).map(String::as_str);
            // i18n-ignore
            let col = el("div", "tb-col");
            // i18n-ignore
            kid(&col, &txt("div", "tb-col-hd", &fmt_lvl(&lvl_pref, lvl)));
            for tal in &tier_row.talents {
                if only_sel && picked.is_some() && picked != Some(tal.tree_id.as_str()) {
                    continue;
                }
                let is_on = picked == Some(tal.tree_id.as_str());
                let cls = if is_on {
                    // i18n-ignore
                    "tb-card on"
                } else if picked.is_some() {
                    // i18n-ignore
                    "tb-card dim"
                } else {
                    // i18n-ignore
                    "tb-card"
                };
                let display = if tal.name.is_empty() {
                    decamelize(&tal.tree_id)
                } else {
                    tal.name.clone()
                };
                // i18n-ignore
                let card = btn(cls, "", "pick");
                // i18n-ignore
                attr(&card, "data-tier", &lvl.to_string());
                // i18n-ignore
                attr(&card, "data-tid", &tal.tree_id);
                // i18n-ignore
                attr(&card, "aria-pressed", if is_on { "true" } else { "false" });
                if let Some(desc) = tal.description.as_deref().filter(|s| !s.is_empty()) {
                    // i18n-ignore
                    attr(&card, "title", desc);
                }
                // i18n-ignore
                let top_r = el("div", "tb-card-top");
                kid(
                    &top_r,
                    &icon_el(
                        tal.icon.as_deref(),
                        tal.sort,
                        tal.ability_type.as_deref(),
                        &display,
                        36,
                        rev,
                    ),
                );
                // i18n-ignore
                let tags = el("div", "tb-card-tags");
                if let Some(ab) = tal.ability_type.as_deref().filter(|s| !s.is_empty()) {
                    // i18n-ignore
                    kid(&tags, &txt("span", "tb-abil", ab));
                }
                if tal.is_quest {
                    // i18n-ignore
                    let q = txt("span", "tb-quest", "!");
                    attr(&q, "title", &i18n::t("talents.quest_badge")); // i18n-ignore
                    kid(&tags, &q);
                }
                kid(&top_r, &tags);
                kid(&card, &top_r);
                // i18n-ignore
                kid(&card, &txt("span", "tb-card-nm", &display));
                if tal.picks > 0 {
                    let wt = tone(tal.win_rate.round() as i64);
                    // i18n-ignore
                    let meta = el("span", "tb-card-meta");
                    kid(
                        &meta,
                        // i18n-ignore
                        &txt("em", "muted", &fmt_pct0(tal.pick_rate)),
                    );
                    kid(
                        &meta,
                        // i18n-ignore
                        &txt(
                            "strong",            // i18n-ignore
                            &format!("wr {wt}"), // i18n-ignore
                            &fmt_pct1(tal.win_rate),
                        ),
                    );
                    kid(&card, &meta);
                    // i18n-ignore
                    let bar = el("i", bar_class(wt));
                    let fill = el_attr(
                        "b", // i18n-ignore
                        "",
                        "style", // i18n-ignore
                        &format!("width:{}", fmt_pct1(tal.pick_rate.clamp(0.0, 100.0))), // i18n-ignore
                    );
                    kid(&bar, &fill);
                    kid(&card, &bar);
                } else {
                    // i18n-ignore
                    kid(&card, &txt("span", "tb-card-meta muted", "—"));
                }
                kid(&col, &card);
            }
            kid(&grid, &col);
        }
        kid(&sc, &grid);
        kid(&wrap, &sc);
    }

    // i18n-ignore
    let insp_slot = el_attr("div", "", "data-slot", "insp");
    kid(&wrap, &insp_slot);

    // i18n-ignore
    let srow = el("div", "tb-save-row");
    if show_saved {
        // i18n-ignore
        let sin = el_attr("input", "ds-input tb-save-in", "type", "text");
        // i18n-ignore
        attr(&sin, "data-role", "sname");
        attr(&sin, "aria-label", &i18n::t("talents.save_name")); // i18n-ignore
        attr(&sin, "placeholder", &i18n::t("talents.save_name")); // i18n-ignore
        set_input_val(&sin, save_name_val);
        kid(&srow, &sin);
        // i18n-ignore
        let chk_l = el("label", "tb-check");
        // i18n-ignore
        let chk = el_attr("input", "", "type", "checkbox");
        // i18n-ignore
        attr(&chk, "data-role", "sdef");
        if let Ok(hi) = chk.clone().dyn_into::<web_sys::HtmlInputElement>() {
            hi.set_checked(save_def_val);
        }
        kid(&chk_l, &chk);
        kid(&chk_l, &txt("span", "", &i18n::t("talents.save_default"))); // i18n-ignore
        kid(&srow, &chk_l);
        let sb = btn("ds-btn primary", &i18n::t("talents.save_btn"), "save"); // i18n-ignore
        if sel_now.is_empty() {
            // i18n-ignore
            attr(&sb, "disabled", "");
        }
        kid(&srow, &sb);
    } else {
        let pb = btn("ds-btn primary", &i18n::t("hero.talents_pin"), "pin"); // i18n-ignore
        if sel_now.is_empty() {
            // i18n-ignore
            attr(&pb, "disabled", "");
        }
        kid(&srow, &pb);
    }
    kid(&wrap, &srow);

    if show_saved {
        // i18n-ignore
        let sd = el("div", "tb-saved");
        // i18n-ignore
        let shd = el("div", "ds-panel-hd");
        kid(
            &shd,
            &txt("span", "ds-label", &i18n::t("talents.saved_title")), // i18n-ignore
        );
        kid(&sd, &shd);
        if saved_list.is_empty() {
            kid(
                &sd,
                &txt("div", "ds-empty-row", &i18n::t("talents.saved_empty")), // i18n-ignore
            );
        } else {
            // i18n-ignore
            let sl = el("div", "tb-saved-list");
            for b in saved_list {
                // i18n-ignore
                let row = el("div", "tb-saved-row");
                // i18n-ignore
                let id_c = el("div", "tb-saved-id");
                // i18n-ignore
                kid(&id_c, &txt("strong", "", &b.name));
                if b.is_default {
                    kid(
                        &id_c,
                        &txt("span", "ds-tag win", &i18n::t("talents.default_badge")), // i18n-ignore
                    );
                }
                kid(&row, &id_c);
                let pv: Vec<(i64, String)> = selection_from_picks(&b.picks, talents_dim)
                    .into_iter()
                    .collect();
                kid(
                    &row,
                    &build_row_el(&pv, hero, talents_dim, dim, rev, false, true),
                );
                // i18n-ignore
                let acts = el("div", "tb-saved-acts");
                let lb = btn("ds-btn small", &i18n::t("talents.load_btn"), "load"); // i18n-ignore
                                                                                    // i18n-ignore
                attr(&lb, "data-bid", &b.id.to_string());
                kid(&acts, &lb);
                if let Some(c) = encode_picks_hots_build(&b.picks, &hero_code, talents_dim) {
                    kid(&acts, &copy_el(&c, &i18n::t("talents.copy_build"), false));
                }
                if !b.is_default {
                    let db = btn("ds-btn small", &i18n::t("talents.set_default"), "setdef"); // i18n-ignore
                                                                                             // i18n-ignore
                    attr(&db, "data-bid", &b.id.to_string());
                    kid(&acts, &db);
                }
                let xb = btn(
                    // i18n-ignore
                    "ds-btn small danger",
                    &i18n::t("talents.delete_btn"),
                    // i18n-ignore
                    "del",
                );
                // i18n-ignore
                attr(&xb, "data-bid", &b.id.to_string());
                kid(&acts, &xb);
                kid(&row, &acts);
                kid(&sl, &row);
            }
            kid(&sd, &sl);
        }
        kid(&wrap, &sd);
    }

    wrap
}

#[derive(serde::Serialize)]
struct SaveBuildReq<'a> {
    hero_id: &'a str,
    name: &'a str,
    picks: &'a BTreeMap<String, String>,
    notes: Option<&'a str>,
    is_default: bool,
}

fn save_body(
    hero_id: &str,
    name: &str,
    picks: &BTreeMap<String, String>,
    notes: Option<&str>,
    is_default: bool,
) -> String {
    serde_json::to_string(&SaveBuildReq {
        hero_id,
        name,
        picks,
        notes,
        is_default,
    })
    .unwrap_or_default()
}

async fn write_build(
    method: &'static str,
    url: String,
    body: Option<String>,
) -> Result<(), String> {
    let tok = net::admin_token();
    match net::write(
        method,
        &url,
        body,
        (!tok.is_empty()).then_some(tok.as_str()),
    )
    .await
    {
        Ok((200..=299, _)) => Ok(()),
        Ok((_, msg)) => Err(msg),
        Err(e) => Err(e),
    }
}

/// Interactive left-to-right 7-column talent tree, build code codec, presets, and saved builds.
#[component]
pub fn TalentTreePanel(
    hero: Signal<String>,
    filter: RwSignal<AggFilter>,
    #[prop(default = false)] show_saved: bool,
    #[prop(optional)] initial_code: Option<String>,
) -> impl IntoView {
    let dim = use_dim();
    let talents_dim = use_talents();
    let rev_sig = crate::reference::use_reference().revision;
    let host_ref = NodeRef::<leptos::html::Div>::new();

    let selected = RwSignal::new(BTreeMap::<i64, String>::new());
    let selected_only = RwSignal::new(false);
    let focused = RwSignal::new(None::<(i64, TalentStat)>);
    let saved = RwSignal::new(Vec::<SavedBuild>::new());
    let builds_rev = RwSignal::new(0u32);
    let import_err = RwSignal::new(false);
    let applied_init = RwSignal::new(false);
    let busy = RwSignal::new(false);
    let status_msg = RwSignal::new(None::<(bool, String)>);
    let latest_data = RwSignal::new(None::<HeroTalents>);

    Effect::new(move |prev: Option<String>| {
        let h = hero.get();
        if prev.as_deref().is_some_and(|p| p != h) {
            selected.set(BTreeMap::new());
            focused.set(None);
            status_msg.set(None);
            import_err.set(false);
            applied_init.set(true);
            latest_data.set(None);
        }
        h
    });

    Effect::new(move |_| {
        let h = hero.get();
        let _ = builds_rev.get();
        if h.is_empty() {
            saved.set(Vec::new());
            return;
        }
        let url = format!("/api/builds?hero={}", uri_component(&h));
        spawn_local(async move {
            if let Ok(v) = net::get_value(&url).await {
                if hero.try_with_untracked(|cur| cur == &h) == Some(true) {
                    let _ = saved.try_set(SavedBuild::list_from_json(&v));
                }
            }
        });
    });

    let data = fetch_operator_stats_json(
        move || {
            let h = hero.get();
            if h.is_empty() {
                return String::new();
            }
            let mut q = net::agg_params(&filter.get());
            let lang = i18n::active().code();
            if !q.is_empty() {
                q.push('&');
            }
            // i18n-ignore
            q.push_str(&format!("lang={lang}"));
            let sel_q = talent_selection_query(&selected.get());
            if !sel_q.is_empty() {
                q.push('&');
                q.push_str(&sel_q);
            }
            format!("/api/hero/{}/talents?{q}", uri_component(&h))
        },
        HeroTalents::from_json,
    );
    let init_code = StoredValue::new(initial_code);
    Effect::new(move |_| {
        if let Some(Ok(d)) = data.get() {
            if !applied_init.get_untracked() {
                applied_init.set(true);
                if let Some(code) = init_code.get_value().filter(|c| !c.is_empty()) {
                    if let Some((_, sel)) = decode_hots_build(&code, &d.tiers) {
                        selected.set(sel);
                    }
                }
            }
            latest_data.set(Some(d));
        }
    });

    Effect::new(move |_| {
        let Some(host) = host_ref.get() else {
            return;
        };
        let res = data.get();
        let Some(d) = latest_data.get() else {
            host.set_text_content(None);
            let msg = if matches!(res, Some(Err(_))) {
                i18n::t("error.db")
            } else {
                i18n::t("common.loading")
            };
            // i18n-ignore
            kid(&host, &txt("div", "ds-empty-row", &msg));
            return;
        };
        let h = hero.get();
        let rev = rev_sig.get();
        let saved_list = saved.get();
        let sel_now = selected.get();
        let only_sel = selected_only.get();
        let msg = status_msg.get();
        let imp_e = import_err.get();
        // i18n-ignore
        let imp_v = host_input(&host, "imp")
            .map(|i| i.value())
            .unwrap_or_default();
        // i18n-ignore
        let sn_v = host_input(&host, "sname")
            .map(|i| i.value())
            .unwrap_or_default();
        // i18n-ignore
        let sd_v = host_input(&host, "sdef").is_none_or(|i| i.checked());
        let dom = talents_dim.with(|td| {
            dim.with(|dm| {
                build_panel_dom(
                    &h,
                    &d,
                    &saved_list,
                    &sel_now,
                    only_sel,
                    show_saved,
                    msg.as_ref(),
                    &imp_v,
                    imp_e,
                    &sn_v,
                    sd_v,
                    td,
                    dm,
                    rev.as_deref(),
                )
            })
        });
        host.set_text_content(None);
        kid(&host, &dom);
        // i18n-ignore
        if let Ok(Some(slot)) = host.query_selector("[data-slot='insp']") {
            fill_inspector(&slot, focused.get_untracked().as_ref(), rev.as_deref());
        }
    });

    Effect::new(move |_| {
        let f = focused.get();
        let rev = rev_sig.get();
        if let Some(host) = host_ref.get() {
            if let Ok(Some(slot)) = host.query_selector("[data-slot='insp']") {
                fill_inspector(&slot, f.as_ref(), rev.as_deref());
            }
        }
    });

    let do_save = move |name_opt: Option<String>, as_default: bool| {
        let sel = selected.get_untracked();
        if sel.is_empty() || busy.get_untracked() {
            return;
        }
        let h = hero.get_untracked();
        let picks = selection_to_build_picks(&sel);
        let name = name_opt
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| i18n::t("companion.default_build_name"));
        let body = save_body(&h, &name, &picks, None, as_default);
        busy.set(true);
        status_msg.set(None);
        spawn_local(async move {
            // i18n-ignore
            let res = write_build("POST", "/api/builds".into(), Some(body)).await;
            let _ = busy.try_set(false);
            match res {
                Ok(()) => {
                    if let Some(sin) = host_ref
                        .try_get_untracked()
                        .flatten()
                        // i18n-ignore
                        .and_then(|h| host_input(&h, "sname"))
                    {
                        sin.set_value("");
                    }
                    let _ = status_msg.try_set(Some((true, i18n::t("hero.talents_pinned"))));
                    let _ = builds_rev.try_update(|n| *n += 1);
                }
                Err(e) => {
                    let _ = status_msg.try_set(Some((false, e)));
                }
            }
        });
    };

    let find_stat = move |tier: i64, tid: &str| -> Option<TalentStat> {
        latest_data.with_untracked(|opt| {
            opt.as_ref()?
                .tiers
                .iter()
                .find(|t| t.tier == tier)?
                .talents
                .iter()
                .find(|x| x.tree_id == tid)
                .cloned()
        })
    };

    let on_click = move |ev: web_sys::MouseEvent| {
        // i18n-ignore
        let Some(target) = closest_el(&ev, "[data-act]") else {
            return;
        };
        // i18n-ignore
        let Some(act) = target.get_attribute("data-act") else {
            return;
        };
        match act.as_str() {
            // i18n-ignore
            "copy" => copy_target(&target),
            // i18n-ignore
            "view_all" => selected_only.set(false),
            // i18n-ignore
            "view_sel" => selected_only.set(true),
            // i18n-ignore
            "clear" => {
                selected.set(BTreeMap::new());
                selected_only.set(false);
                status_msg.set(None);
            }
            // i18n-ignore
            "preset_def" => {
                let d_opt = latest_data.get_untracked();
                let def_sel = saved.with_untracked(|sl| {
                    talents_dim.with_untracked(|td| default_or_top_build(sl, d_opt.as_ref(), td).1)
                });
                selected.set(def_sel);
                status_msg.set(None);
            }
            // i18n-ignore
            "preset_pop" => {
                if let Some(d) = latest_data.get_untracked() {
                    selected.set(most_picked_selection(&d));
                    status_msg.set(None);
                }
            }
            // i18n-ignore
            "preset_wr" => {
                if let Some(d) = latest_data.get_untracked() {
                    selected.set(highest_wr_selection(&d));
                    status_msg.set(None);
                }
            }
            // i18n-ignore
            "pick" | "focus" => {
                let (Some(tier), Some(tid)) = (
                    // i18n-ignore
                    target
                        .get_attribute("data-tier")
                        .and_then(|s| s.parse().ok()),
                    // i18n-ignore
                    target.get_attribute("data-tid"),
                ) else {
                    return;
                };
                if let Some(st) = find_stat(tier, &tid) {
                    focused.set(Some((tier, st)));
                }
                // i18n-ignore
                if act == "pick" {
                    status_msg.set(None);
                    selected.update(|m| {
                        if m.get(&tier) == Some(&tid) {
                            m.remove(&tier);
                        } else {
                            m.insert(tier, tid);
                        }
                    });
                }
            }
            // i18n-ignore
            "import" => {
                let imp_el = host_ref
                    .get_untracked()
                    // i18n-ignore
                    .and_then(|h| host_input(&h, "imp"));
                let raw = imp_el.as_ref().map(|i| i.value()).unwrap_or_default();
                if let Some(d) = latest_data.get_untracked() {
                    match decode_hots_build(&raw, &d.tiers) {
                        Some((_, sel)) => {
                            if let Some(i) = imp_el {
                                i.set_value("");
                            }
                            import_err.set(false);
                            selected.set(sel);
                        }
                        None => import_err.set(true),
                    }
                }
            }
            // i18n-ignore
            "save" => {
                let host = host_ref.get_untracked();
                let sn = host
                    .as_ref()
                    // i18n-ignore
                    .and_then(|h| host_input(h, "sname"))
                    .map(|i| i.value())
                    .unwrap_or_default();
                let sd = host
                    .as_ref()
                    // i18n-ignore
                    .and_then(|h| host_input(h, "sdef"))
                    .is_none_or(|i| i.checked());
                do_save(Some(sn), sd);
            }
            // i18n-ignore
            "pin" => do_save(None, true),
            // i18n-ignore
            "load" | "setdef" | "del" => {
                let Some(bid) = target
                    // i18n-ignore
                    .get_attribute("data-bid")
                    .and_then(|s| s.parse::<i64>().ok())
                else {
                    return;
                };
                // i18n-ignore
                if act == "load" {
                    let sel_b = saved.with_untracked(|sl| {
                        sl.iter().find(|b| b.id == bid).map(|b| {
                            talents_dim.with_untracked(|td| selection_from_picks(&b.picks, td))
                        })
                    });
                    if let Some(sel) = sel_b {
                        selected.set(sel);
                    }
                    return;
                }
                if busy.get_untracked() {
                    return;
                }
                // i18n-ignore
                let req = if act == "del" {
                    // i18n-ignore
                    ("DELETE", format!("/api/builds/{bid}"), None)
                } else {
                    let Some(b) =
                        saved.with_untracked(|sl| sl.iter().find(|x| x.id == bid).cloned())
                    else {
                        return;
                    };
                    (
                        // i18n-ignore
                        "PUT",
                        format!("/api/builds/{bid}"),
                        Some(save_body(
                            &b.hero_id,
                            &b.name,
                            &b.picks,
                            b.notes.as_deref(),
                            true,
                        )),
                    )
                };
                busy.set(true);
                spawn_local(async move {
                    let _ = write_build(req.0, req.1, req.2).await;
                    let _ = busy.try_set(false);
                    let _ = builds_rev.try_update(|n| *n += 1);
                });
            }
            _ => {}
        }
    };

    let on_mouseover = move |ev: web_sys::MouseEvent| {
        // i18n-ignore
        if let Some(card) = closest_el(&ev, "[data-act='pick']") {
            if let (Some(tier), Some(tid)) = (
                // i18n-ignore
                card.get_attribute("data-tier").and_then(|s| s.parse().ok()),
                // i18n-ignore
                card.get_attribute("data-tid"),
            ) {
                if let Some(st) = find_stat(tier, &tid) {
                    focused.set(Some((tier, st)));
                }
            }
        }
    };

    view! {
        <div class="ds-panel tb-wrap" node_ref=host_ref on:click=on_click on:mouseover=on_mouseover on:error:capture=on_img_error></div>
    }
}
