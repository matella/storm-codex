//! Patch: cover, sticky table of contents (from `tableOfContents`, anchors scroll, links to hero pages), and the
//! content converted by `patch_headings` then sanitised by `SafeHtml`. Port of `web/src/pages/Patch.tsx`.

use crate::loading::{LoadingBlock, Shape};
use leptos::{prelude::*, web_sys};
use leptos_router::hooks::{use_location, use_params_map};
use storm_web_core::{
    i18n, net,
    patchnotes::{class_label, hero_classes, patch_headings, ptag_class, toc, PatchDetail},
    route::uri_component,
    sanitize::is_web_link,
};

use crate::{
    safehtml::SafeHtml,
    ui::{fetch_reference_json, use_dim, Link},
};

#[component]
pub fn Patch() -> impl IntoView {
    let params = use_params_map();
    let loc = use_location();
    let dim = use_dim();
    let data = fetch_reference_json(
        move || {
            format!(
                "/api/patches/{}",
                // i18n-ignore
                uri_component(&params.read().get("id").unwrap_or_default())
            )
        },
        PatchDetail::opt_from_json,
    );
    // Scroll to the URL `#anchor` once the patch content and SafeHtml headings have rendered.
    Effect::new(move |_| {
        let ready = matches!(data.get(), Some(Ok(Some(_))));
        let hash = loc.hash.get();
        let anchor = hash.trim_start_matches('#').to_string();
        if !ready || anchor.is_empty() {
            return;
        }
        net::after_ms(0, move || {
            if let Some(el) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id(&anchor))
            {
                el.scroll_into_view();
            }
        });
    });
    move || {
        match data.get() {
        None => view! { <div class="ds-page"><LoadingBlock label=i18n::t("loading.patches") shape=Shape::List /></div> }.into_any(),
        Some(Ok(Some(d))) => {
            let classes = hero_classes(&d);
            let entries = toc(&d);
            let has_toc = !entries.is_empty();
            let nav = has_toc.then(|| view! {
                <nav class="ds-toc" aria-label=i18n::t("patch.on_this_page")>
                    <div class="ds-label">{i18n::t("patch.on_this_page")}</div>
                    {entries.iter().map(|t| {
                        // i18n-ignore
                        let is_hero = t.section_type == "Hero";
                        let class = classes.get(t.anchor.as_str()).copied();
                        let hero_slug = t
                            .hero_name
                            .clone()
                            .unwrap_or_else(|| dim.with_untracked(|d| d.canonical_name(&t.title)));
                        view! {
                            <div class=if is_hero { "it" } else { "it sec" } style=format!("padding-left: {}px", (t.heading_level - 2).max(0) * 12)>
                                <a href=format!("#{}", t.anchor)>{t.title.clone()}</a>
                                {class.map(|c| view! { <span class=format!("ds-ptag {}", ptag_class(Some(c))) style="padding: 1px 5px">{class_label(c)}</span> })}
                                {is_hero.then(|| view! {
                                    <Link to=format!("/hero/{}", uri_component(&hero_slug)) class="muted" style="margin-left: auto">"↗"</Link>
                                })}
                            </div>
                        }
                    }).collect_view()}
                </nav>
            });
            let content = match d.content.as_deref().filter(|c| !c.is_empty()) {
                Some(c) => view! { <SafeHtml class="ds-prose patch-content" html=patch_headings(c) keep_ids=true /> }.into_any(),
                None => view! { <div class="ds-empty">{i18n::t("patch.no_content")}</div> }.into_any(),
            };
            view! {
                <div class="ds-page">
                    <crate::ui::AtlasNav />
            <header class="ds-cover" style="margin-top: 18px">
                        <div class="ds-kicker">{format!("{} · {}{}", d.patch_type, net::fmt_time(d.live_date.as_deref()), if d.community_only { i18n::t("patch.community_suffix") } else { String::new() })}</div>
                        <h1 class="ds-title" style="cursor: default; font-size: clamp(40px, 6vw, 80px)">{d.patch_name.clone()}</h1>
                        <div class="ds-cover-foot">
                            <Link to="/patches" class="ds-btn">{i18n::t("patch.back_all")}</Link>
                            <Link to="/hero-changes" class="ds-btn">{i18n::t("patch.changes_by_hero")}</Link>
                            {d.official_link.clone().filter(|l| is_web_link(l)).map(|l| view! {
                                <a href=l target="_blank" rel="noreferrer" class="ds-btn primary">{i18n::t("patch.official_notes")}</a>
                            })}
                        </div>
                    </header>
                    <div class=if has_toc { "ds-patchgrid" } else { "" } style=if has_toc { "" } else { "margin-top: 26px" }>
                        {nav}
                        {content}
                    </div>
                </div>
            }.into_any()
        }
        Some(_) => view! {
            <div class="ds-page"><div class="ds-empty" style="margin-top: 24px">{i18n::t("patch.not_found")}<Link to="/patches">{i18n::t("patch.all_patches")}</Link></div></div>
        }.into_any(),
    }
    }
}
