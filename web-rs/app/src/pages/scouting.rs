//! Scouting: the list of reports and the creation of one. Port of `web/src/pages/Scouting.tsx`.

use crate::loading::{LoadingBlock, Shape};
use leptos::{prelude::*, task::spawn_local};
use leptos_router::hooks::use_navigate;
use storm_web_core::{
    i18n, net,
    scouting::{day, ScoutingListItem},
};

use crate::ui::{fetch_json, Link, SecHead};

#[component]
fn ReportCard(r: ScoutingListItem) -> impl IntoView {
    let rec = match r.record {
        Some(x) if x.n > 0 => view! { {x.k}<i>"–"</i>{x.n - x.k} }.into_any(),
        _ => "—".into_any(),
    };
    let span = r
        .first_date
        .as_deref()
        .map(|f| format!(" · {} → {}", day(Some(f)), day(r.last_date.as_deref())))
        .unwrap_or_default();
    let id_s = r.id.to_string();
    let created_d = day(Some(&r.created_at));
    let meta = i18n::t_args(
        "scouting.card_meta",
        &[("id", id_s.as_str()), ("date", created_d.as_str())],
    );
    let games_s = r.games.to_string();
    let replays_lbl = i18n::t_plural(
        "scouting.replays_count",
        r.games,
        &[("count", games_s.as_str())],
    );
    view! {
        <Link to=format!("/scouting/{}", r.id) class="ds-rcard">
            <div class="ds-rcard-main">
                <span class="ds-idx">{meta}</span>
                <strong>{r.target_name.clone().unwrap_or_else(|| i18n::t("report_export.unnamed"))}</strong>
                <span class="ds-rcard-title">{r.title.clone()}</span>
            </div>
            <div class="ds-rcard-side">
                <span class="ds-rcard-rec">{rec}</span>
                <span class="ds-meta">{format!("{}{}", replays_lbl, span)}</span>
                <span class=format!("ds-status {}", r.status.class())>{r.status.label()}</span>
            </div>
        </Link>
    }
}

#[component]
pub fn Scouting() -> impl IntoView {
    let reports = fetch_json(
        || "/api/scouting".to_string(),
        ScoutingListItem::list_from_json,
    );
    let nav = use_navigate();
    let title = RwSignal::new(String::new());
    let target = RwSignal::new(String::new());
    let msg = RwSignal::new(None::<String>);
    let creating = RwSignal::new(false);
    let create = move || {
        if creating.get_untracked() {
            return;
        }
        let nav = nav.clone();
        if title.get_untracked().trim().is_empty() {
            msg.set(Some(i18n::t("scouting.title_required")));
            return;
        }
        // i18n-ignore
        let body = serde_json::json!({ "title": title.get_untracked(), "target_name": target.get_untracked() }).to_string();
        creating.set(true);
        spawn_local(async move {
            // i18n-ignore
            let result = net::write("POST", "/api/scouting", Some(body), None).await;
            if creating.try_set(false).is_some() {
                return;
            }
            match result {
                Ok((401, _)) => msg.set(Some(i18n::t("scouting.unauthorized_flash"))),
                Ok((s, _)) if !(200..300).contains(&s) => {
                    let st = s.to_string();
                    msg.set(Some(i18n::t_args(
                        "scouting.http_error_flash",
                        &[("status", st.as_str())],
                    )));
                }
                Ok((_, text)) => match serde_json::from_str::<serde_json::Value>(&text)
                    .ok()
                    // i18n-ignore
                    .and_then(|v| v.get("id")?.as_i64())
                {
                    Some(id) => nav(&format!("/scouting/{id}"), Default::default()),
                    None => {
                        msg.set(Some(i18n::t_args(
                            "scouting.error_flash",
                            // i18n-ignore
                            &[("error", "invalid response")],
                        )));
                    }
                },
                Err(e) => msg.set(Some(i18n::t_args(
                    "scouting.error_flash",
                    &[("error", e.as_str())],
                ))),
            }
        });
    };
    let on_enter = {
        let create = create.clone();
        move |e: leptos::ev::KeyboardEvent| {
            // i18n-ignore
            if e.key() == "Enter" {
                create();
            }
        }
    };
    let on_enter2 = on_enter.clone();
    let count = move || {
        reports
            .get()
            .and_then(Result::ok)
            .map_or(0, |r| r.len() as u32)
    };
    view! {
        <div class="ds-page">
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("scouting.kicker")}</div>
                <h1 class="ds-title" style="cursor: default">{i18n::t("nav.scouting")}</h1>
                <div class="ds-subtitle" style="cursor: default">
                    {i18n::t("scouting.subtitle")}
                </div>
                <div class="ds-edit" style="margin-top: 22px">
                    <input class="ds-input big" aria-label=i18n::t("admin.teams_name_placeholder") placeholder=i18n::t("admin.teams_name_placeholder") prop:value=move || target.get()
                        on:input=move |e| target.set(event_target_value(&e)) on:keydown=on_enter />
                    <input class="ds-input" style="flex: 2; min-width: 220px" aria-label=i18n::t("scouting.report_title_placeholder") placeholder=i18n::t("scouting.title_placeholder")
                        prop:value=move || title.get() on:input=move |e| title.set(event_target_value(&e)) on:keydown=on_enter2 />
                    <button type="button" class="ds-btn primary" style="align-self: center" aria-disabled=move || creating.get().to_string() on:click=move |_| create()>
                        {move || creating.get().then(|| view! { <crate::loading::ActivityText label=i18n::t("loading.create_report") /> })}
                        {move || (!creating.get()).then(|| i18n::t("scouting.new_report"))}
                    </button>
                </div>
                {move || msg.get().map(|m| view! { <div class="ds-meta" style="margin-top: 8px; color: var(--loss-soft)">{m}</div> })}
            </header>
            <section class="ds-sec">
                {move || view! { <SecHead num=count() title=i18n::t("scouting.reports_title") sub=i18n::t("scouting.newest_first") /> }}
                {move || match reports.get() {
                    None => view! { <LoadingBlock label=i18n::t("loading.report") shape=Shape::List /> }.into_any(),
                    Some(Err(_)) => view! { <div class="ds-empty">{i18n::t("error.db")}</div> }.into_any(),
                    Some(Ok(list)) if list.is_empty() => view! { <div class="ds-empty">{i18n::t("scouting.empty_list")}</div> }.into_any(),
                    Some(Ok(list)) => view! { <div class="ds-rlist">{list.into_iter().map(|r| view! { <ReportCard r=r /> }).collect_view()}</div> }.into_any(),
                }}
            </section>
        </div>
    }
}
