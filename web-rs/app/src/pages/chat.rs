//! Chat search: one phrase across the whole archive (`GET /api/chat`), grouped by game, each hit
//! linking to the match page anchored on that message. `?q=` lives in the URL so the back button
//! and a shared link both work. Pure logic and wire types in `core/chatsearch.rs`.

use crate::loading::{LoadingBlock, Shape};
use leptos::prelude::*;
use leptos_router::{
    hooks::{use_location, use_navigate},
    NavigateOptions,
};
use storm_web_core::{
    api_error::error_text,
    chatsearch::{group_by_match, highlight, ChatHit, ChatLine, MatchGroup, MIN_CHARS},
    i18n,
    matchdetail::fmt_clock,
    net,
    route::{app_path, query_value, uri_component},
};

use crate::{
    matchui::ModeTag,
    ui::{use_maps, Link},
};

/// One page of results. The server caps `limit` at 200; 100 keeps the page light while still
/// showing every hit of a normal search, and `X-Total-Count` says when there are more.
const PAGE: u32 = 100;

#[component]
fn Marked(text: String, q: String) -> impl IntoView {
    highlight(&text, &q)
        .into_iter()
        .map(|s| {
            if s.hit {
                view! { <mark>{s.text}</mark> }.into_any()
            } else {
                view! { <span>{s.text}</span> }.into_any()
            }
        })
        .collect_view()
}

/// A neighbouring message, shown muted: it is context, not a result.
#[component]
fn Context(line: ChatLine, before: bool) -> impl IntoView {
    let text = line.text.unwrap_or_default();
    (!text.trim().is_empty()).then(|| {
        view! {
            <div class="ds-chat-row" style="opacity: .55">
                <span class="t">{line.time_s.map(fmt_clock).unwrap_or_default()}</span>
                <span class="who muted">{if before { i18n::t("chat.before") } else { i18n::t("chat.after") }}</span>
                <span class="msg">{text}</span>
            </div>
        }
    })
}

#[component]
fn Hit(h: ChatHit, q: String) -> impl IntoView {
    let who = h
        .name
        .clone()
        .or_else(|| h.toon.clone())
        .unwrap_or_else(|| "?".to_string());
    let who_class = match h.team {
        // i18n-ignore
        Some(0) => "who ds-us",
        // i18n-ignore
        Some(1) => "who ds-them",
        // i18n-ignore
        _ => "who muted",
    };
    let (prev, next) = (h.prev.clone(), h.next.clone());
    let (clock, href, toon) = (
        h.time_s.map(fmt_clock).unwrap_or_default(),
        h.href(),
        h.toon.clone().unwrap_or_default(),
    );
    view! {
        {prev.map(|l| view! { <Context line=l before=true /> })}
        <div class="ds-chat-row" title=i18n::t("chat.open_match_title")>
            <Link to=href class="t">{clock}</Link>
            <span class=who_class title=toon>{who}</span>
            <span class="msg"><Marked text=h.text q=q /></span>
        </div>
        {next.map(|l| view! { <Context line=l before=false /> })}
    }
}

#[component]
fn Game(g: MatchGroup, q: String) -> impl IntoView {
    let map_labels = use_maps();
    let map_key = g.map.clone();
    let when = net::fmt_time(g.played_at.as_deref());
    let n = g.hits.len();
    let n_s = n.to_string();
    view! {
        <div class="ds-panel flush" style="margin-top: 14px">
            <div class="ds-panel-hd">
                <ModeTag mode=g.mode short=true />
                <Link to=format!("/match/{}", g.match_id)><strong>{move || map_key.as_deref().map_or_else(|| i18n::t("chat.unknown_map"), |m| map_labels.with(|ml| ml.label(m)))}</strong></Link>
                <span class="ds-label" style="margin: 0">{when}</span>
                <span class="ds-pill on">{i18n::t_plural("chat.hits", i64::try_from(n).unwrap_or(i64::MAX), &[("count", &n_s)])}</span>
            </div>
            {g.hits.into_iter().map(|h| view! { <Hit h=h q=q.clone() /> }).collect_view()}
        </div>
    }
}

#[component]
pub fn Chat() -> impl IntoView {
    let loc = use_location();
    let nav = StoredValue::new(use_navigate());
    let q = Memo::new(move |_| {
        query_value(&loc.search.get(), "q")
            .unwrap_or_default()
            .trim()
            .to_string()
    });
    let text = RwSignal::new(q.get_untracked());
    Effect::new(move |_| {
        let next = q.get();
        if text.get_untracked().trim() != next {
            text.set(next);
        }
    });
    // Debounce: the URL (and so the request) follows the typing after a short pause. Same shape as
    // the Players search, including the disposal guard.
    let generation = RwSignal::new(0u32);
    let on_input = move |v: String| {
        text.set(v);
        generation.update(|g| *g += 1);
        let mine = generation.get_untracked();
        net::after_ms(250, move || {
            if generation.try_get_untracked() != Some(mine) {
                return;
            }
            let t = text.get_untracked();
            if t.trim() == q.get_untracked() {
                return;
            }
            let path = app_path(&loc.pathname.get_untracked()).to_string();
            let to = if t.trim().is_empty() {
                path
            } else {
                format!(
                    // i18n-ignore
                    "{path}?q={}",
                    storm_web_core::aggregates::form_encode(t.trim())
                )
            };
            nav.with_value(|nav| {
                nav(
                    &to,
                    NavigateOptions {
                        replace: true,
                        ..Default::default()
                    },
                )
            });
        });
    };
    let enabled = move || q.with(|t| t.chars().count() >= MIN_CHARS);
    // The last answer stays on screen while the next one loads.
    let found = RwSignal::new(None::<(Vec<ChatHit>, Option<u64>)>);
    let failed = RwSignal::new(None::<String>);
    let search = crate::ui::fetch_erased_json::<(Vec<ChatHit>, Option<u64>)>(move || {
        let t = q.get();
        let on = t.chars().count() >= MIN_CHARS;
        Box::pin(async move {
            if !on {
                return Ok(crate::ui::skipped_json());
            }
            net::get_json_counted::<serde_json::Value>(&format!(
                "/api/chat?q={}&limit={PAGE}",
                uri_component(&t)
            ))
            .await
            .map(|(v, total)| {
                std::rc::Rc::new((ChatHit::list_from_json(&v), total)) as crate::ui::AnyJson
            })
        })
    });
    Effect::new(move |_| match search.get() {
        Some(Ok(r)) => {
            failed.set(None);
            found.set(Some(r));
        }
        Some(Err(e)) => failed.set(Some(e)),
        None => {}
    });
    view! {
        <div class="ds-page nexus-search-page">
            <header class="ds-cover">
            <div class="ds-crumb">{i18n::t("nav.chat")}</div>
            <div class="ds-kicker">{i18n::t("nexus.search")}</div>
            <h1 class="ds-title" style="cursor: default; font-size: clamp(40px, 6vw, 72px)">{i18n::t("nav.chat")}</h1>
            <div class="ds-subtitle" style="cursor: default">
                {i18n::t("chat.subtitle")}
            </div>
            <input class="ds-input" style="width: 100%; margin-top: 18px; font-size: 16px" type="search" autofocus
                placeholder=i18n::t("chat.search_placeholder") aria-label=i18n::t("chat.search_aria")
                prop:value=move || text.get() on:input=move |e| on_input(event_target_value(&e)) />
            </header>
            {move || {
                if !enabled() {
                    let count = MIN_CHARS.to_string();
                    return view! { <div class="ds-empty" style="margin-top: 18px">{i18n::t_args("common.min_chars", &[("count", &count)])}</div> }.into_any();
                }
                if let Some(e) = failed.get() {
                    // i18n-ignore
                    let why = if e == "q_too_short" {
                        error_text(&e, &[])
                    } else {
                        let e = error_text(&e, &[]);
                        i18n::t_args("chat.search_failed", &[("error", &e)])
                    };
                    return view! { <div class="ds-empty" style="margin-top: 18px">{why}</div> }.into_any();
                }
                let Some((hits, total)) = found.get() else {
                    return view! { <LoadingBlock label=i18n::t("loading.chat") shape=Shape::List /> }.into_any();
                };
                if hits.is_empty() {
                    return view! { <div class="ds-empty" style="margin-top: 18px">{i18n::t("chat.empty")}</div> }.into_any();
                }
                let shown = hits.len();
                let groups = group_by_match(hits);
                let games = groups.len();
                let games_s = games.to_string();
                let games_label = i18n::t_plural(
                    "common.games_count",
                    i64::try_from(games).unwrap_or(i64::MAX),
                    &[("count", &games_s)],
                );
                let count = match total {
                    // say what is hidden rather than letting the page look complete
                    Some(t) if t as usize > shown => {
                        let total_s = t.to_string();
                        let shown_s = shown.to_string();
                        i18n::t_plural(
                            "chat.truncated_count",
                            i64::try_from(games).unwrap_or(i64::MAX),
                            &[("total", &total_s), ("shown", &shown_s), ("games", &games_s)],
                        )
                    }
                    Some(t) => {
                        let t_s = t.to_string();
                        let msgs = i18n::t_plural(
                            "chat.messages_count",
                            i64::try_from(t).unwrap_or(i64::MAX),
                            &[("count", &t_s)],
                        );
                        i18n::t_args("chat.in_games", &[("messages", &msgs), ("games", &games_label)])
                    }
                    None => {
                        let shown_s = shown.to_string();
                        let msgs = i18n::t_plural(
                            "chat.messages_count",
                            i64::try_from(shown).unwrap_or(i64::MAX),
                            &[("count", &shown_s)],
                        );
                        i18n::t_args("chat.in_games", &[("messages", &msgs), ("games", &games_label)])
                    }
                };
                let term = q.get();
                view! {
                    <div class="ds-pills" style="margin-top: 18px"><span class="ds-pill on">{count}</span></div>
                    {groups.into_iter().map(|g| view! { <Game g=g q=term.clone() /> }).collect_view()}
                }.into_any()
            }}
        </div>
    }
}
