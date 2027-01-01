//! Leagues: teams grouped by league. Read-only; teams are created and put in a league from Admin.
//! Port of `web/src/pages/Leagues.tsx`.

use crate::loading::{LoadingBlock, Shape};
use leptos::prelude::*;
use storm_web_core::{
    aggregates::{group_leagues, Team},
    i18n,
};

use crate::ui::{fetch_json, Link, SecHead};

#[component]
pub fn Leagues() -> impl IntoView {
    let teams = fetch_json(|| "/api/teams".to_string(), Team::list_from_json);
    view! {
        <div class="ds-page">
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("nav.leagues")}</div>
                <h1 class="ds-title" style="cursor: default">{i18n::t("nav.leagues")}</h1>
                <div class="ds-subtitle" style="cursor: default">
                    {move || match teams.get() {
                        Some(Ok(t)) => {
                            let tc = t.len().to_string();
                            let lc = group_leagues(&t).len().to_string();
                            let teams_lbl = i18n::t_plural(
                                "leagues.teams_count",
                                i64::try_from(t.len()).unwrap_or(i64::MAX),
                                &[("count", &tc)],
                            );
                            let leagues_lbl = i18n::t_plural(
                                "leagues.leagues_count",
                                i64::try_from(group_leagues(&t).len()).unwrap_or(i64::MAX),
                                &[("count", &lc)],
                            );
                            i18n::t_args("leagues.summary", &[("teams", &teams_lbl), ("leagues", &leagues_lbl)])
                        }
                        None => i18n::t("common.loading"),
                        Some(Err(_)) => String::new(),
                    }}
                    {i18n::t("leagues.subtitle_note")}
                </div>
                <div class="ds-cover-foot"><Link class="ds-btn" to="/admin">{i18n::t("leagues.manage_in_admin")}</Link></div>
            </header>
            {move || match teams.get() {
                None => view! { <LoadingBlock label=i18n::t("loading.leagues") shape=Shape::List /> }.into_any(),
                Some(Err(_)) => view! { <div class="ds-empty" style="margin-top: 20px">{i18n::t("error.db")}</div> }.into_any(),
                Some(Ok(t)) if t.is_empty() => {
                    view! { <div class="ds-empty" style="margin-top: 20px">{i18n::t("leagues.empty")}</div> }.into_any()
                }
                Some(Ok(t)) => group_leagues(&t)
                    .into_iter()
                    .enumerate()
                    .map(|(i, (league, ts))| {
                        let tc = ts.len().to_string();
                        let sub = i18n::t_plural(
                            "leagues.teams_count",
                            i64::try_from(ts.len()).unwrap_or(i64::MAX),
                            &[("count", &tc)],
                        );
                        view! {
                            <section class="ds-sec">
                                <SecHead num=(i + 1) as u32 title=league sub=sub />
                                <div class="ds-teams">
                                    {ts.into_iter().map(|t| {
                                        let roster = t.roster.clone().unwrap_or_default();
                                        view! {
                                            <div class="ds-team">
                                                <strong>{t.name.clone()}</strong>
                                                <div class="ds-chips">
                                                    {if roster.is_empty() {
                                                        view! { <span class="ds-none">{i18n::t("leagues.no_roster")}</span> }.into_any()
                                                    } else {
                                                        roster.into_iter().map(|r| view! { <span class="ds-chip text"><span>{r}</span></span> }).collect_view().into_any()
                                                    }}
                                                </div>
                                            </div>
                                        }
                                    }).collect_view()}
                                </div>
                            </section>
                        }
                    })
                    .collect_view()
                    .into_any(),
            }}
        </div>
    }
}
