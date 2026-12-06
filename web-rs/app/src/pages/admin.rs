//! Admin: identity, upload health, tokens, teams and collections. Port of `web/src/pages/Admin.tsx`.

use leptos::{prelude::*, task::spawn_local};
use serde_json::Value;
use storm_web_core::{goal::GoalKind, i18n, net};

use crate::{
    standalone::ThisPc,
    ui::{fetch, use_operator},
};

const CSS: &str = r#"
.admin .mode.open{font:12px var(--mono);color:var(--muted-2)}
.admin .arow{display:flex;flex-wrap:wrap;gap:8px;align-items:center}
.admin .arow.pad{padding:14px 16px}
.admin .amsg{margin-top:10px;font:12px var(--mono)}
.admin .ahint{margin:12px 0 0;font:11px var(--mono);color:var(--kicker);line-height:1.6}
.admin .tiles{display:flex;flex-wrap:wrap;gap:10px}
.admin .tile{min-width:110px;padding:10px 14px;border-radius:12px;background:var(--panel-2);border:1px solid var(--line);box-shadow:inset 3px 0 0 var(--line-2)}
.admin .tile b{display:block;font:900 34px/1 var(--display)}
.admin .tile span{font:600 10px var(--mono);letter-spacing:.12em;text-transform:uppercase;color:var(--muted-2)}
.admin .tile.done,.admin .tile.parsed,.admin .tile.ok{box-shadow:inset 3px 0 0 var(--win)} .admin .tile.done b,.admin .tile.parsed b,.admin .tile.ok b{color:var(--win)}
.admin .tile.failed,.admin .tile.parse_failed{box-shadow:inset 3px 0 0 var(--loss)} .admin .tile.failed b,.admin .tile.parse_failed b{color:var(--loss-soft)}
.admin .tile.duplicate,.admin .tile.pending{box-shadow:inset 3px 0 0 var(--gold)}
.admin .newtok{margin-top:14px;padding:12px 14px;border-radius:12px;border:1px solid rgba(93,202,165,.35);background:rgba(93,202,165,.07);display:flex;flex-direction:column;gap:6px}
.admin .newtok code{font:600 13px var(--mono);color:var(--win);word-break:break-all;user-select:all}
.admin .acols{display:grid;grid-template-columns:1fr 1fr;gap:0 18px}
.admin .lrow{display:flex;align-items:center;gap:10px;padding:10px 16px;border-top:1px solid var(--line)}
.admin .lrow strong{font:800 17px var(--display);text-transform:uppercase;letter-spacing:.02em;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.admin .lrow .ds-input.small{margin-left:auto;width:120px;padding:5px 9px;font-size:12px}
.admin .lrow .cnt{font:11px var(--mono);color:var(--muted-2);white-space:nowrap}
.admin .none{font:12px var(--mono);color:var(--kicker)} .admin .none.pad{padding:16px}
@media (max-width:900px){.admin .acols{grid-template-columns:1fr}}
"#;

fn text(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn entries(v: &Value, key: &str) -> Vec<(String, i64)> {
    v.get(key)
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, n)| (k.clone(), n.as_i64().unwrap_or(0)))
                .collect()
        })
        .unwrap_or_default()
}

fn null_if_empty(s: String) -> Value {
    if s.is_empty() {
        Value::Null
    } else {
        s.into()
    }
}

#[component]
pub(crate) fn Sec(
    num: Signal<u32>,
    #[prop(into)] title: String,
    #[prop(optional, into)] note: Option<ViewFn>,
    children: Children,
) -> impl IntoView {
    view! {
        <section class="ds-sec" style="margin-top: 34px">
            <div class="ds-sec-hd">
                <span class="num">{move || format!("{:02}", num.get())}</span>
                <h2>{title}</h2>
                {note.map(|n| view! { <small>{n.run()}</small> })}
            </div>
            {children()}
        </section>
    }
}

/// Runs an authenticated write, then `then` with the body when the answer is a 2xx.
fn act(
    method: &'static str,
    url: String,
    body: Option<Value>,
    then: impl FnOnce(String) + 'static,
) {
    spawn_local(async move {
        if let Ok((s, t)) = net::write(method, &url, body.map(|b| b.to_string()), None).await {
            if (200..300).contains(&s) {
                then(t);
            }
        }
    });
}

#[component]
pub fn Admin() -> impl IntoView {
    let token = RwSignal::new(net::admin_token());
    let set_token = move |v: String| {
        net::storage_set("admin_token", &v);
        token.set(v);
    };
    let bump = RwSignal::new(0u32);
    let refresh = move |_: String| bump.update(|b| *b += 1);
    let settings = fetch::<Value>(|| "/api/settings".to_string());
    let admin_open = move || {
        settings
            .get()
            .and_then(Result::ok)
            // i18n-ignore
            .is_some_and(|s| s.get("admin_open").and_then(Value::as_bool) == Some(true))
    };
    let health = LocalResource::new(move || {
        let (t, open) = (token.get(), admin_open());
        async move {
            if t.is_empty() && !open {
                return None;
            }
            // i18n-ignore
            let (status, body) = net::write("GET", "/api/admin/uploads", None, Some(&t))
                .await
                .ok()?;
            if !(200..300).contains(&status) {
                return None;
            }
            serde_json::from_str::<Value>(&body).ok()
        }
    });
    let goal = LocalResource::new(move || {
        let (t, open) = (token.get(), admin_open());
        async move {
            if t.is_empty() && !open {
                return None;
            }
            // i18n-ignore
            let (status, body) = net::write("GET", "/api/admin/goal", None, Some(&t))
                .await
                .ok()?;
            if !(200..300).contains(&status) {
                return None;
            }
            serde_json::from_str::<Value>(&body).ok()
        }
    });
    let teams = fetch::<Vec<Value>>(move || {
        bump.track();
        "/api/teams".to_string()
    });
    let collections = fetch::<Vec<Value>>(move || {
        bump.track();
        "/api/collections".to_string()
    });
    let teams_l = move || teams.get().and_then(Result::ok).unwrap_or_default();
    let colls_l = move || collections.get().and_then(Result::ok).unwrap_or_default();

    let token_name = RwSignal::new(String::new());
    let new_token = RwSignal::new(None::<String>);
    let op_names = RwSignal::new(None::<String>);
    let op_msg = RwSignal::new(None::<String>);
    let brief_voice = RwSignal::new(None::<String>);
    let brief_msg = RwSignal::new(None::<String>);
    let operator = use_operator();
    // the typed value if touched, otherwise the loaded settings
    let op_value = move || {
        op_names.get().unwrap_or_else(|| {
            settings
                .get()
                .and_then(Result::ok)
                .and_then(|s| {
                    // i18n-ignore
                    s.get("operator_names").and_then(Value::as_array).map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                })
                .unwrap_or_default()
        })
    };
    // same "typed draft, else loaded value" pattern as `op_value` — defaults to "on" (and
    // normalises legacy "fr"/"en" rows from earlier releases to "on").
    let brief_voice_value = move || {
        brief_voice.get().unwrap_or_else(|| {
            match settings
                .get()
                .and_then(Result::ok)
                .and_then(|s| {
                    s.get("brief_voice") // i18n-ignore
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .as_deref()
            {
                // i18n-ignore
                Some("off") => "off".to_string(),
                // i18n-ignore
                _ => "on".to_string(),
            }
        })
    };
    let save_operator = move || {
        if token.get_untracked().is_empty() && !admin_open() {
            op_msg.set(Some(i18n::t("admin.token_required_first")));
            return;
        }
        let names: Vec<String> = op_value()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        // i18n-ignore
        let body = serde_json::json!({ "operator_names": names }).to_string();
        spawn_local(async move {
            // i18n-ignore
            let m = match net::write("PUT", "/api/admin/settings", Some(body), None).await {
                Ok((s, _)) if (200..300).contains(&s) => {
                    operator.set(names);
                    settings.refetch();
                    i18n::t("admin.saved")
                }
                Ok((401 | 403, _)) => i18n::t("admin.unauthorized"),
                Ok((s, _)) => {
                    let status = s.to_string();
                    i18n::t_args("admin.save_failed", &[("status", &status)])
                }
                Err(_) => i18n::t("admin.network_error"),
            };
            op_msg.set(Some(m));
            net::after_ms(5000, move || op_msg.set(None));
        });
    };
    let save_brief_voice = move || {
        if token.get_untracked().is_empty() && !admin_open() {
            brief_msg.set(Some(i18n::t("admin.token_required_first")));
            return;
        }
        // the same PUT always re-sends the current operator names (the server treats the two
        // fields independently, but the admin page has a single Save-all contract for this call).
        let names: Vec<String> = op_value()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let voice = brief_voice_value();
        // i18n-ignore
        let body = serde_json::json!({ "operator_names": names, "brief_voice": voice }).to_string();
        spawn_local(async move {
            // i18n-ignore
            let m = match net::write("PUT", "/api/admin/settings", Some(body), None).await {
                Ok((s, _)) if (200..300).contains(&s) => {
                    settings.refetch();
                    i18n::t("admin.saved")
                }
                Ok((401 | 403, _)) => i18n::t("admin.unauthorized"),
                Ok((400, _)) => i18n::t("admin.invalid_voice"),
                Ok((s, _)) => {
                    let status = s.to_string();
                    i18n::t_args("admin.save_failed", &[("status", &status)])
                }
                Err(_) => i18n::t("admin.network_error"),
            };
            brief_msg.set(Some(m));
            net::after_ms(5000, move || brief_msg.set(None));
        });
    };

    let team_name = RwSignal::new(String::new());
    let team_league = RwSignal::new(String::new());
    let goal_kind = RwSignal::new(None::<String>);
    let goal_target = RwSignal::new(None::<String>);
    let goal_msg = RwSignal::new(None::<String>);
    let coll_name = RwSignal::new(String::new());
    let create_token = move || {
        // i18n-ignore
        let body = serde_json::json!({ "name": token_name.get_untracked() });
        // i18n-ignore
        act("POST", "/api/admin/tokens".into(), Some(body), move |t| {
            let tok = serde_json::from_str::<Value>(&t).ok().and_then(|v| {
                // i18n-ignore
                v.get("token").and_then(Value::as_str).map(str::to_string)
            });
            if let Some(tok) = tok {
                new_token.set(Some(tok));
                token_name.set(String::new());
            }
        });
    };
    let create_team = move || {
        let body = serde_json::json!({
            // i18n-ignore
            "name": team_name.get_untracked(),
            // i18n-ignore
            "roster": [],
            // i18n-ignore
            "league": null_if_empty(team_league.get_untracked()),
        });
        // i18n-ignore
        act("POST", "/api/teams".into(), Some(body), move |_| {
            team_name.set(String::new());
            team_league.set(String::new());
            refresh(String::new());
        });
    };
    let set_league = move |id: i64, l: String| {
        // i18n-ignore
        let body = serde_json::json!({ "league": null_if_empty(l) });
        // i18n-ignore
        act("PUT", format!("/api/teams/{id}"), Some(body), refresh);
    };
    let create_coll = move || {
        // i18n-ignore
        let body = serde_json::json!({ "name": coll_name.get_untracked(), "match_ids": [] });
        // i18n-ignore
        act("POST", "/api/collections".into(), Some(body), move |_| {
            coll_name.set(String::new());
            refresh(String::new());
        });
    };
    // i18n-ignore
    let reprocess = move || act("POST", "/api/admin/reprocess".into(), None, |_| {});
    // i18n-ignore
    let del = move |url: String| act("DELETE", url, None, refresh);

    // the typed value if touched, otherwise the loaded goal (mirrors `op_value`/`save_operator` above)
    let goal_kind_value = move || {
        goal_kind.get().unwrap_or_else(|| {
            goal.get()
                .flatten()
                // i18n-ignore
                .and_then(|g| g.get("kind").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_else(|| GoalKind::WinsToday.as_str().to_string())
        })
    };
    let goal_target_value = move || {
        goal_target.get().unwrap_or_else(|| {
            goal.get()
                .flatten()
                // i18n-ignore
                .and_then(|g| g.get("target").and_then(Value::as_i64))
                .map(|t| t.to_string())
                .unwrap_or_default()
        })
    };
    let goal_is_set = move || {
        goal.get()
            .flatten()
            // i18n-ignore
            .is_some_and(|g| g.get("kind").is_some_and(|k| !k.is_null()))
    };
    let save_goal = move || {
        if token.get_untracked().is_empty() && !admin_open() {
            goal_msg.set(Some(i18n::t("admin.token_required_first")));
            return;
        }
        let target: i64 = match goal_target_value().trim().parse() {
            Ok(t) if t > 0 => t,
            _ => {
                goal_msg.set(Some(i18n::t("admin.goal_target_positive")));
                return;
            }
        };
        // i18n-ignore
        let body = serde_json::json!({ "kind": goal_kind_value(), "target": target }).to_string();
        spawn_local(async move {
            // i18n-ignore
            let m = match net::write("PUT", "/api/admin/goal", Some(body), None).await {
                Ok((s, _)) if (200..300).contains(&s) => {
                    goal.refetch();
                    i18n::t("admin.saved")
                }
                Ok((401 | 403, _)) => i18n::t("admin.unauthorized"),
                Ok((400, _)) => i18n::t("admin.goal_invalid"),
                Ok((s, _)) => {
                    let status = s.to_string();
                    i18n::t_args("admin.save_failed", &[("status", &status)])
                }
                Err(_) => i18n::t("admin.network_error"),
            };
            goal_msg.set(Some(m));
            net::after_ms(5000, move || goal_msg.set(None));
        });
    };
    let clear_goal = move || {
        if token.get_untracked().is_empty() && !admin_open() {
            goal_msg.set(Some(i18n::t("admin.token_required_first")));
            return;
        }
        spawn_local(async move {
            // i18n-ignore
            let m = match net::write("PUT", "/api/admin/goal", Some("{}".into()), None).await {
                Ok((s, _)) if (200..300).contains(&s) => {
                    goal_kind.set(None);
                    goal_target.set(None);
                    goal.refetch();
                    i18n::t("admin.cleared")
                }
                Ok((401 | 403, _)) => i18n::t("admin.unauthorized"),
                Ok((s, _)) => {
                    let status = s.to_string();
                    i18n::t_args("admin.clear_failed", &[("status", &status)])
                }
                Err(_) => i18n::t("admin.network_error"),
            };
            goal_msg.set(Some(m));
            net::after_ms(5000, move || goal_msg.set(None));
        });
    };

    let has_health = move || health.get().flatten().is_some();
    let n_goal = Signal::derive(|| 2);
    let n_health = Signal::derive(|| 3);
    let n_tokens = Signal::derive(move || if has_health() { 4 } else { 3 });
    let n_teams = Signal::derive(move || if has_health() { 5 } else { 4 });
    let n_colls = Signal::derive(move || if has_health() { 6 } else { 5 });
    let n_this_pc = Signal::derive(move || n_colls.get() + 1);

    view! {
        <div class="ds-page admin">
            <style>{CSS}</style>
            <header class="ds-cover" style="margin-top: 18px">
                <div class="ds-kicker">{i18n::t("admin.kicker")}</div>
                <h1 class="ds-title" style="cursor: default; font-size: clamp(44px, 7vw, 88px)">{i18n::t("admin.title")}</h1>
                <div class="ds-subtitle" style="cursor: default">{i18n::t("admin.subtitle")}</div>
                {move || settings.get().is_none().then(|| view! {
                    <div role="status"><crate::loading::ActivityText label=i18n::t("loading.account") /></div>
                })}
                <div class="ds-cover-foot">
                    {move || if admin_open() {
                        view! { <span class="mode open">{i18n::t("admin.local_mode")}</span> }.into_any()
                    } else {
                        view! {
                            <span class="ds-label" style="margin: 0">{i18n::t("admin.token_label")}</span>
                            // i18n-ignore
                            <input class="ds-input" style="flex: 1; min-width: 220px" type="password" placeholder="ADMIN_TOKEN"
                                prop:value=move || token.get() on:input=move |e| set_token(event_target_value(&e)) />
                            <span class=move || if token.get().is_empty() { "ds-tag loss" } else { "ds-tag win" }>
                                {move || if token.get().is_empty() { i18n::t("admin.token_required") } else { i18n::t("admin.token_configured") }}
                            </span>
                        }.into_any()
                    }}
                </div>
            </header>

            <Sec num=Signal::derive(|| 1) title=i18n::t("admin.identity_title") note=ViewFn::from(|| i18n::t("admin.identity_note"))>
                <div class="ds-panel">
                    <div class="arow">
                        <input class="ds-input" style="flex: 1" placeholder=i18n::t("admin.identity_placeholder")
                            prop:value=op_value on:input=move |e| op_names.set(Some(event_target_value(&e))) />
                        <button class="ds-btn primary" on:click=move |_| save_operator()>{i18n::t("common.save")}</button>
                    </div>
                    {move || op_msg.get().map(|m| {
                        let color = if m.starts_with('✓') { "color: var(--win)" } else { "color: var(--loss-soft)" };
                        view! { <div class="amsg" style=color>{m}</div> }
                    })}
                    <p class="ahint">{i18n::t("admin.identity_hint")}</p>
                    <div class="arow" style="margin-top: 14px">
                        <span class="ds-label" style="margin: 0">{i18n::t("admin.brief_label")}</span>
                        <select class="ds-input" style="width: 140px" prop:value=brief_voice_value
                            on:change=move |e| brief_voice.set(Some(event_target_value(&e)))>
                            // i18n-ignore
                            <option value="on" selected=move || brief_voice_value() == "on">{i18n::t("common.on")}</option>
                            // i18n-ignore
                            <option value="off" selected=move || brief_voice_value() == "off">{i18n::t("common.off")}</option>
                        </select>
                        <button class="ds-btn primary" on:click=move |_| save_brief_voice()>{i18n::t("common.save")}</button>
                    </div>
                    {move || brief_msg.get().map(|m| {
                        let color = if m.starts_with('✓') { "color: var(--win)" } else { "color: var(--loss-soft)" };
                        view! { <div class="amsg" style=color>{m}</div> }
                    })}
                    <p class="ahint">{i18n::t("admin.brief_hint")}</p>
                </div>
            </Sec>

            <Sec num=n_goal title=i18n::t("admin.goal_title") note=ViewFn::from(|| i18n::t("admin.goal_note"))>
                <div class="ds-panel">
                    <div class="arow">
                        <select class="ds-input" style="width: 220px" prop:value=goal_kind_value
                            on:change=move |e| goal_kind.set(Some(event_target_value(&e)))>
                            {GoalKind::ALL.iter().map(|k| view! {
                                <option value=k.as_str() selected=move || goal_kind_value() == k.as_str()>{k.label()}</option>
                            }).collect_view()}
                        </select>
                        <input class="ds-input" style="width: 100px" type="number" min="1" placeholder=i18n::t("admin.goal_target_placeholder")
                            prop:value=goal_target_value on:input=move |e| goal_target.set(Some(event_target_value(&e))) />
                        <button class="ds-btn primary" on:click=move |_| save_goal()>{i18n::t("common.save")}</button>
                        <button class="ds-btn" disabled=move || !goal_is_set() on:click=move |_| clear_goal()>{i18n::t("common.clear")}</button>
                    </div>
                    {move || goal_msg.get().map(|m| {
                        let color = if m.starts_with('✓') { "color: var(--win)" } else { "color: var(--loss-soft)" };
                        view! { <div class="amsg" style=color>{m}</div> }
                    })}
                    <p class="ahint">{i18n::t("admin.goal_hint")}</p>
                </div>
            </Sec>

            {move || health.get().flatten().map(|h| {
                // i18n-ignore
                let (by_status, by_class) = (entries(&h, "by_status"), entries(&h, "by_error_class"));
                // i18n-ignore
                let ver = match h.get("parser_version") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                };
                view! {
                    <Sec num=n_health title=i18n::t("admin.health_title") note=ViewFn::from(move || view! { {i18n::t("admin.health_parser")}<b>{ver.clone()}</b> })>
                        <div class="ds-panel">
                            <div class="ds-label">{i18n::t("admin.health_by_status")}</div>
                            <div class="tiles">
                                {by_status.is_empty().then(|| view! { <span class="none">{i18n::t("admin.health_no_uploads")}</span> })}
                                // i18n-ignore
                                {by_status.into_iter().map(|(k, n)| { let class = format!("tile {k}"); view! { <div class=class><b>{n}</b><span>{k}</span></div> } }).collect_view()}
                            </div>
                            <div class="ds-label" style="margin-top: 16px">{i18n::t("admin.health_by_class")}</div>
                            <div class="tiles">
                                {by_class.is_empty().then(|| view! { <span class="none">{i18n::t("admin.health_no_failures")}</span> })}
                                {by_class.into_iter().map(|(k, n)| view! { <div class="tile failed"><b>{n}</b><span>{k}</span></div> }).collect_view()}
                            </div>
                            <div class="arow" style="margin-top: 16px">
                                <button class="ds-btn" on:click=move |_| reprocess()>{i18n::t("admin.health_reprocess")}</button>
                            </div>
                        </div>
                    </Sec>
                }
            })}

            <Sec num=n_tokens title=i18n::t("admin.tokens_title") note=ViewFn::from(|| i18n::t("admin.tokens_note"))>
                <div class="ds-panel">
                    <div class="arow">
                        <input class="ds-input" placeholder=i18n::t("admin.tokens_placeholder") prop:value=move || token_name.get() on:input=move |e| token_name.set(event_target_value(&e)) />
                        <button class="ds-btn primary" on:click=move |_| create_token()>{i18n::t("common.create")}</button>
                    </div>
                    {move || new_token.get().map(|t| view! {
                        <div class="newtok">
                            <span class="ds-label" style="margin: 0">{i18n::t("admin.tokens_new_label")}</span>
                            <code>{t}</code>
                        </div>
                    })}
                </div>
            </Sec>

            <div class="acols">
                <Sec num=n_teams title=i18n::t("admin.teams_title") note=ViewFn::from(move || teams_l().len().to_string())>
                    <div class="ds-panel flush">
                        <div class="arow pad">
                            <input class="ds-input" style="flex: 1" placeholder=i18n::t("admin.teams_name_placeholder") prop:value=move || team_name.get() on:input=move |e| team_name.set(event_target_value(&e)) />
                            <input class="ds-input" style="width: 140px" placeholder=i18n::t("admin.teams_league_placeholder") prop:value=move || team_league.get() on:input=move |e| team_league.set(event_target_value(&e)) />
                            <button class="ds-btn primary" on:click=move |_| create_team()>{i18n::t("common.add")}</button>
                        </div>
                        <For each=teams_l key=|t| t.to_string() let:t>
                            {
                                // i18n-ignore
                                let id = t.get("id").and_then(Value::as_i64).unwrap_or(0);
                                // i18n-ignore
                                let members = t.get("roster").and_then(Value::as_array).map_or(0, Vec::len);
                                let members_s = members.to_string();
                                let members_label = i18n::t_plural(
                                    "admin.members",
                                    i64::try_from(members).unwrap_or(i64::MAX),
                                    &[("count", &members_s)],
                                );
                                // i18n-ignore
                                let team_title = text(&t, "name");
                                // i18n-ignore
                                let team_league_val = text(&t, "league");
                                view! {
                                    <div class="lrow">
                                        <strong>{team_title}</strong>
                                        <input class="ds-input small" placeholder=i18n::t("admin.teams_league_short") value=team_league_val on:blur=move |e| set_league(id, event_target_value(&e)) />
                                        <span class="cnt">{members_label}</span>
                                        <button class="ds-btn small danger" on:click=move |_| del(format!("/api/teams/{id}"))>{i18n::t("common.delete")}</button>
                                    </div>
                                }
                            }
                        </For>
                        {move || teams_l().is_empty().then(|| view! { <div class="none pad">{i18n::t("admin.no_teams")}</div> })}
                    </div>
                </Sec>

                <Sec num=n_colls title=i18n::t("admin.collections_title") note=ViewFn::from(move || colls_l().len().to_string())>
                    <div class="ds-panel flush">
                        <div class="arow pad">
                            <input class="ds-input" style="flex: 1" placeholder=i18n::t("admin.collections_placeholder") prop:value=move || coll_name.get() on:input=move |e| coll_name.set(event_target_value(&e)) />
                            <button class="ds-btn primary" on:click=move |_| create_coll()>{i18n::t("common.add")}</button>
                        </div>
                        <For each=colls_l key=|c| c.to_string() let:c>
                            {
                                // i18n-ignore
                                let id = c.get("id").and_then(Value::as_i64).unwrap_or(0);
                                // i18n-ignore
                                let count = c.get("count").and_then(Value::as_i64).unwrap_or(0);
                                let count_s = count.to_string();
                                let matches_label = i18n::t_plural(
                                    "admin.matches",
                                    count,
                                    &[("count", &count_s)],
                                );
                                // i18n-ignore
                                let coll_title = text(&c, "name");
                                view! {
                                    <div class="lrow">
                                        <strong>{coll_title}</strong>
                                        <span class="cnt" style="margin-left: auto">{matches_label}</span>
                                        <button class="ds-btn small danger" on:click=move |_| del(format!("/api/collections/{id}"))>{i18n::t("common.delete")}</button>
                                    </div>
                                }
                            }
                        </For>
                        {move || colls_l().is_empty().then(|| view! { <div class="none pad">{i18n::t("admin.no_collections")}</div> })}
                    </div>
                </Sec>
            </div>

            // desktop app only: hidden (and never polled) on the box
            <ThisPc num=n_this_pc />
        </div>
    }
}
