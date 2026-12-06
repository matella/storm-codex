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
                <span class="who muted">{if before { "before" } else { "after" }}</span>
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
        Some(0) => "who ds-us",
        Some(1) => "who ds-them",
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
        <div class="ds-chat-row" title="Open the match on this message">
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
    view! {
        <div class="ds-panel flush" style="margin-top: 14px">
            <div class="ds-panel-hd">
                <ModeTag mode=g.mode short=true />
                <Link to=format!("/match/{}", g.match_id)><strong>{move || map_key.as_deref().map_or_else(|| "Unknown map".to_string(), |m| map_labels.with(|ml| ml.label(m)))}</strong></Link>
                <span class="ds-label" style="margin: 0">{when}</span>
                <span class="ds-pill on">{format!("{n} hit{}", if n == 1 { "" } else { "s" })}</span>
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
    let search = LocalResource::new(move || {
        let t = q.get();
        let on = t.chars().count() >= MIN_CHARS;
        async move {
            if !on {
                return None;
            }
            Some(
                net::get_json_counted::<Vec<ChatHit>>(&format!(
                    "/api/chat?q={}&limit={PAGE}",
                    uri_component(&t)
                ))
                .await,
            )
        }
    });
    Effect::new(move |_| match search.get().flatten() {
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
            <div class="ds-crumb">"Chat"</div>
            <div class="ds-kicker">{storm_web_core::i18n::t("nexus.search")}</div>
            <h1 class="ds-title" style="cursor: default; font-size: clamp(40px, 6vw, 72px)">"Chat"</h1>
            <div class="ds-subtitle" style="cursor: default">
                "Every word said in your games. A hit opens the match on that message."
            </div>
            <input class="ds-input" style="width: 100%; margin-top: 18px; font-size: 16px" type="search" autofocus
                placeholder="Search the chat of every game…" aria-label="Search the chat of every game"
                prop:value=move || text.get() on:input=move |e| on_input(event_target_value(&e)) />
            </header>
            {move || {
                if !enabled() {
                    return view! { <div class="ds-empty" style="margin-top: 18px">{format!("Type at least {MIN_CHARS} characters.")}</div> }.into_any();
                }
                if let Some(e) = failed.get() {
                    let why = if e == "q_too_short" {
                        error_text(&e, &[])
                    } else {
                        let e = error_text(&e, &[]);
                        format!("Search failed ({e}).")
                    };
                    return view! { <div class="ds-empty" style="margin-top: 18px">{why}</div> }.into_any();
                }
                let Some((hits, total)) = found.get() else {
                    return view! { <LoadingBlock label=storm_web_core::i18n::t("loading.chat") shape=Shape::List /> }.into_any();
                };
                if hits.is_empty() {
                    return view! { <div class="ds-empty" style="margin-top: 18px">"Nobody ever said that in your games."</div> }.into_any();
                }
                let shown = hits.len();
                let groups = group_by_match(hits);
                let games = groups.len();
                let count = match total {
                    // say what is hidden rather than letting the page look complete
                    Some(t) if t as usize > shown => format!("{t} messages · showing the {shown} most recent, in {games} game{}", if games == 1 { "" } else { "s" }),
                    Some(t) => format!("{t} message{} in {games} game{}", if t == 1 { "" } else { "s" }, if games == 1 { "" } else { "s" }),
                    None => format!("{shown} messages in {games} game{}", if games == 1 { "" } else { "s" }),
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
