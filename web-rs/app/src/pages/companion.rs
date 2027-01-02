//! Minimalist `/companion` page: Draft helper (map picks, alternate builds, enemy matchups,
//! player scout) and Loading-screen 5v5 companion fed by `GET /api/lobby` + `/ws`.

use std::collections::{BTreeMap, HashMap};

use leptos::prelude::*;
use serde::Serialize;
use serde_json::Value as J;
use storm_web_core::{
    aggregates::has_map_art,
    castctl::CAST_MAPS,
    companion::{
        active_build_tiers, party_group_class, rank_map_heroes, split_hero_matchups,
        split_lobby_teams, split_matchups, win_pct, wr_class, HeroBuilds, HeroCount, LobbyPlayer,
        LobbyView, ScoutHit,
    },
    herodetail::encode_hots_build,
    i18n,
    nemesis::is_grudge,
    net,
    route::uri_component,
};

use crate::{
    layout::LiveBus,
    talents_ui::{copy_code_btn, render_build_row},
    ui::{map_art, use_dim, use_maps, use_talents, Link, Portrait},
};

const GEN_PIN: usize = 0;
const GEN_LOBBY: usize = 1;
const GEN_HEROES: usize = 2;
const GEN_BUILD: usize = 3;
const GEN_SCOUT: usize = 4;
const GEN_SYN: usize = 5;
const GEN_HERO_MU: usize = 6;

fn next_gen(gens: StoredValue<[u32; 7]>, slot: usize) -> u32 {
    let mut next = 0;
    gens.update_value(|a| {
        a[slot] = a[slot].wrapping_add(1);
        next = a[slot];
    });
    next
}

fn is_gen(gens: StoredValue<[u32; 7]>, slot: usize, req: u32) -> bool {
    gens.try_get_value().is_some_and(|a| a[slot] == req)
}

fn fetch_json(
    url: String,
    gens: StoredValue<[u32; 7]>,
    slot: usize,
    on_done: Callback<Result<J, String>>,
) {
    let req = next_gen(gens, slot);
    leptos::task::spawn_local(async move {
        let res = net::get_json::<J>(&url).await;
        if is_gen(gens, slot, req) {
            on_done.run(res);
        }
    });
}

fn run_write(
    method: &'static str,
    url: &'static str,
    body: Option<String>,
    busy: RwSignal<bool>,
    err: RwSignal<Option<String>>,
    on_ok: Callback<String>,
) {
    busy.set(true);
    leptos::task::spawn_local(async move {
        let tok = net::admin_token();
        let res = net::write(method, url, body, (!tok.is_empty()).then_some(tok.as_str())).await;
        let _ = busy.try_set(false);
        match res {
            Ok((200..=299, txt)) => on_ok.run(txt),
            Ok((_, msg)) => {
                let _ = err.try_set(Some(msg));
            }
            Err(e) => {
                let _ = err.try_set(Some(e));
            }
        }
    });
}

fn stat_span(w: u32, g: u32) -> AnyView {
    let l = g.saturating_sub(w);
    let pct = win_pct(w, g).unwrap_or(0);
    // i18n-ignore
    let cls = match wr_class(pct) {
        // i18n-ignore
        "win" => "mono cmp-stat win",
        // i18n-ignore
        "loss" => "mono cmp-stat loss",
        // i18n-ignore
        _ => "mono muted cmp-stat",
    };
    // i18n-ignore
    let txt = format!("{w}-{l} · {pct}%");
    view! { <span class=cls>{txt}</span> }.into_any()
}

fn map_pills(active: String, on_pick: Callback<String>) -> AnyView {
    let maps = use_maps();
    let host_ref = NodeRef::<leptos::html::Div>::new();
    Effect::new(move |_| {
        let Some(host) = host_ref.get() else {
            return;
        };
        host.set_text_content(None);
        maps.with(|ml| {
            for m in CAST_MAPS {
                let b = crate::talents_ui::txt(
                    "button", // i18n-ignore
                    if active == *m {
                        "ds-pill on" // i18n-ignore
                    } else {
                        "ds-pill" // i18n-ignore
                    },
                    &ml.label(m),
                );
                // i18n-ignore
                crate::talents_ui::attr(&b, "type", "button");
                // i18n-ignore
                crate::talents_ui::attr(&b, "data-map", m);
                crate::talents_ui::kid(&host, &b);
            }
        });
    });
    let on_click = move |ev: leptos::web_sys::MouseEvent| {
        // i18n-ignore
        if let Some(m) = crate::talents_ui::closest_el(&ev, "[data-map]")
            // i18n-ignore
            .and_then(|e| e.get_attribute("data-map"))
        {
            on_pick.run(m);
        }
    };
    view! { <div class="cmp-maps" node_ref=host_ref on:click=on_click></div> }.into_any()
}

fn hero_select(names: Vec<String>, current: String, on_pick: Callback<String>) -> AnyView {
    let dim = use_dim();
    view! {
        <select class="ds-input" aria-label=i18n::t("companion.your_hero") prop:value=current
            on:change=move |ev| on_pick.run(event_target_value(&ev))>
            <option value="">{i18n::t("companion.hero_none")}</option>
            {names.into_iter().map(|h| {
                let lbl = dim.with(|d| d.label(&h));
                view! { <option value=h>{lbl}</option> }
            }).collect_view()}
        </select>
    }
    .into_any()
}

fn hero_picks_grid(picks: Vec<HeroCount>, on_pick: Callback<String>) -> AnyView {
    let dim = use_dim();
    view! {
        <div class="cmp-hero-grid">
            {picks.into_iter().map(|hc| {
                let hv = hc.hero.clone();
                let lbl = dim.with(|d| d.label(&hc.hero));
                view! {
                    <button type="button" class="cmp-hero-card" on:click=move |_| on_pick.run(hv.clone())>
                        <Portrait hero=hc.hero size=32 />
                        <span class="cmp-hero-name">{lbl}</span>
                        {stat_span(hc.wins, hc.games)}
                    </button>
                }
            }).collect_view()}
        </div>
    }
    .into_any()
}

fn render_row(
    is_me: bool,
    is_enemy: bool,
    p: LobbyPlayer,
    on_swap: Option<Callback<(String, u8)>>,
) -> AnyView {
    let dim = use_dim();
    let h = p.history;
    let grudge = is_enemy
        && h.as_ref()
            .is_some_and(|x| is_grudge(x.wins_against, x.games_against));
    let rec = h.as_ref().and_then(|x| {
        let (w, g) = if is_enemy {
            (x.wins_against, x.games_against)
        } else {
            (x.wins_with, x.games_with)
        };
        (g > 0).then(|| stat_span(w, g))
    });
    let top = h.map(|x| x.top_heroes).unwrap_or_default();
    let swap_btn = on_swap.and_then(|cb| {
        (!p.battletag.is_empty()).then(|| {
            let btag = p.battletag;
            let other = if p.team == Some(1) { 0u8 } else { 1u8 };
            view! {
                <button type="button" class="cmp-swap"
                    title=i18n::t("companion.swap_team")
                    aria-label=i18n::t("companion.swap_team")
                    on:click=move |_| cb.run((btag.clone(), other))>"⇄"</button>
            }
        })
    });
    let row_cls = if grudge {
        // i18n-ignore
        "cmp-row cmp-nemesis"
    } else {
        // i18n-ignore
        "cmp-row"
    };
    let stack_badge = p.party_size.filter(|&sz| sz >= 2).map(|sz| {
        let sz_s = sz.to_string();
        let base = i18n::t_args("party.stack", &[("size", &sz_s)]);
        let lbl = match p.party_group.as_deref() {
            // i18n-ignore
            Some(g) => format!("{base} {g}"),
            None => base,
        };
        // i18n-ignore
        let cls = format!("ds-tag {}", party_group_class(p.party_group.as_deref()));
        view! { <span class=cls>{lbl}</span> }
    });
    view! {
        <div class=row_cls>
            <div class="cmp-row-id">
                {match p.toon_handle {
                    // i18n-ignore
                    Some(t) => view! { <Link to=format!("/player/{}", uri_component(&t)) class="cmp-name">{p.name}</Link> }.into_any(),
                    None => view! { <span class="cmp-name">{p.name}</span> }.into_any(),
                }}
                {is_me.then(|| view! { <span class="ds-tag you">{i18n::t("companion.you")}</span> })}
                {stack_badge}
                {grudge.then(|| view! { <span class="ds-tag loss">{i18n::t("companion.nemesis")}</span> })}
                {rec}
            </div>
            <div class="cmp-top">
                {top.into_iter().map(|hc| {
                    let hlabel = dim.with(|d| d.label(&hc.hero));
                    view! {
                        <span class="cmp-chip">
                            <Portrait hero=hc.hero size=22 />
                            <span>{hlabel}</span>
                            <span class="mono muted">{hc.games}</span>
                        </span>
                    }
                }).collect_view()}
                {swap_btn}
            </div>
        </div>
    }
    .into_any()
}

fn matchup_col(title: String, rows: Vec<HeroCount>) -> AnyView {
    let dim = use_dim();
    view! {
        <div class="ds-panel flush cmp-team">
            <div class="ds-panel-hd"><span class="ds-label">{title}</span></div>
            {rows.into_iter().map(|hc| {
                let lbl = dim.with(|d| d.label(&hc.hero));
                // i18n-ignore
                let href = format!("/hero/{}", uri_component(&hc.hero));
                view! {
                    <div class="cmp-row">
                        <div class="cmp-row-id">
                            <Portrait hero=hc.hero size=22 />
                            <Link to=href class="cmp-name">{lbl}</Link>
                        </div>
                        {stat_span(hc.wins, hc.games)}
                    </div>
                }
            }).collect_view()}
        </div>
    }
    .into_any()
}

#[component]
pub fn Companion() -> impl IntoView {
    let bus = expect_context::<LiveBus>();
    let dim = use_dim();
    let maps = use_maps();
    let talents = use_talents();

    let lobby = RwSignal::new(None::<LobbyView>);
    let busy = RwSignal::new(false);
    let err = RwSignal::new(None::<String>);
    let pinned_flash = RwSignal::new(false);
    let gens = StoredValue::new([0u32; 7]);

    let draft_map = RwSignal::new(CAST_MAPS[4].to_string());
    let draft_heroes = RwSignal::new(Vec::<HeroCount>::new());
    let draft_hero = RwSignal::new(String::new());
    let draft_build = RwSignal::new(None::<HeroBuilds>);
    let alt_idx = RwSignal::new(None::<usize>);
    let build_bump = RwSignal::new(0u32);
    let matchups = RwSignal::new((Vec::<HeroCount>::new(), Vec::<HeroCount>::new()));
    let hero_matchups = RwSignal::new(None::<(Vec<HeroCount>, Vec<HeroCount>)>);

    let scout_q = RwSignal::new(String::new());
    let scout_res = RwSignal::new(None::<Vec<ScoutHit>>);
    let scout_busy = RwSignal::new(false);

    let clear_flash = move || {
        next_gen(gens, GEN_PIN);
        let _ = pinned_flash.try_set(false);
    };

    Effect::new(move |_| {
        let _ = bus.lobby.get();
        clear_flash();
        let req = next_gen(gens, GEN_LOBBY);
        leptos::task::spawn_local(async move {
            let res = net::get_json_opt::<J>("/api/lobby").await;
            if !is_gen(gens, GEN_LOBBY, req) {
                return;
            }
            match res {
                Ok(v) => {
                    let _ = lobby.try_set(v.as_ref().map(LobbyView::from_json));
                    let _ = err.try_set(None);
                }
                Err(e) => {
                    let _ = err.try_set(Some(e));
                }
            }
        });
    });

    let on_heroes_done = Callback::new(move |res: Result<J, String>| {
        if let Ok(v) = res {
            let _ = draft_heroes.try_set(rank_map_heroes(HeroCount::list_from_json(&v), 8));
        }
    });
    Effect::new(move |_| {
        let m = draft_map.get();
        let _ = bus.matches.get();
        let url = format!("/api/heroes?mine=true&map={}", uri_component(&m));
        fetch_json(url, gens, GEN_HEROES, on_heroes_done);
    });

    let on_syn_done = Callback::new(move |res: Result<J, String>| {
        if let Ok(v) = res {
            let _ = matchups.try_set(split_matchups(&v, 4));
        }
    });
    Effect::new(move |_| {
        let _ = bus.matches.get();
        // i18n-ignore
        fetch_json("/api/synergies".into(), gens, GEN_SYN, on_syn_done);
    });

    let on_build_done = Callback::new(move |res: Result<J, String>| {
        let _ = draft_build.try_set(res.ok().map(|v| HeroBuilds::from_json(&v)));
    });
    let on_hero_mu_done = Callback::new(move |res: Result<J, String>| {
        let next = res.ok().map(|v| split_hero_matchups(&v, 4));
        let _ = hero_matchups.try_set(next.filter(|(s, w)| !s.is_empty() || !w.is_empty()));
    });
    Effect::new(move |_| {
        let h = draft_hero.get();
        let _ = build_bump.get();
        if h.is_empty() {
            next_gen(gens, GEN_BUILD);
            draft_build.set(None);
            return;
        }
        let url = format!("/api/lobby/hero-build/{}", uri_component(&h));
        fetch_json(url, gens, GEN_BUILD, on_build_done);
    });
    Effect::new(move |_| {
        let h = draft_hero.get();
        let _ = bus.matches.get();
        if h.is_empty() {
            next_gen(gens, GEN_HERO_MU);
            hero_matchups.set(None);
            return;
        }
        let mu_url = format!("/api/hero/{}/matchups", uri_component(&h));
        fetch_json(mu_url, gens, GEN_HERO_MU, on_hero_mu_done);
    });

    let apply_lobby_json = Callback::new(move |txt: String| {
        if let Ok(v) = serde_json::from_str::<J>(&txt) {
            let _ = lobby.try_set(Some(LobbyView::from_json(&v)));
        }
    });
    let on_lobby_hero = Callback::new(move |hero: String| {
        clear_flash();
        alt_idx.set(None);
        #[derive(Serialize)]
        struct Req<'a> {
            hero: Option<&'a str>,
        }
        let body = serde_json::to_string(&Req {
            hero: (!hero.is_empty()).then_some(hero.as_str()),
        })
        .unwrap_or_default();
        run_write(
            // i18n-ignore
            "POST",
            "/api/lobby/hero",
            Some(body),
            busy,
            err,
            apply_lobby_json,
        );
    });
    let on_lobby_map = Callback::new(move |map: String| {
        #[derive(Serialize)]
        struct Req<'a> {
            map: &'a str,
        }
        let body = serde_json::to_string(&Req { map: &map }).unwrap_or_default();
        run_write(
            // i18n-ignore
            "POST",
            "/api/lobby/map",
            Some(body),
            busy,
            err,
            apply_lobby_json,
        );
    });
    let on_swap_team = Callback::new(move |(btag, team): (String, u8)| {
        #[derive(Serialize)]
        struct Req<'a> {
            teams: BTreeMap<&'a str, u8>,
        }
        let mut teams = BTreeMap::new();
        teams.insert(btag.as_str(), team);
        let body = serde_json::to_string(&Req { teams }).unwrap_or_default();
        run_write(
            // i18n-ignore
            "POST",
            "/api/lobby/teams",
            Some(body),
            busy,
            err,
            apply_lobby_json,
        );
    });
    let on_draft_map = Callback::new(move |m: String| draft_map.set(m));
    let on_draft_hero = Callback::new(move |h: String| {
        clear_flash();
        alt_idx.set(None);
        draft_hero.set(h);
    });
    let on_clear = Callback::new(move |_| {
        clear_flash();
        alt_idx.set(None);
        let _ = lobby.try_set(None);
    });
    let on_pinned = Callback::new(move |_| {
        let g = next_gen(gens, GEN_PIN);
        let _ = pinned_flash.try_set(true);
        net::after_ms(3000, move || {
            if is_gen(gens, GEN_PIN, g) {
                let _ = pinned_flash.try_set(false);
            }
        });
        build_bump.update(|n| *n += 1);
        if lobby.get_untracked().is_some() {
            bus.lobby.update(|n| *n += 1);
        }
    });

    let on_scout_done = Callback::new(move |res: Result<J, String>| {
        match res {
            Ok(v) => {
                let _ = scout_res.try_set(Some(ScoutHit::list_from_json(&v)));
            }
            Err(e) => {
                let _ = err.try_set(Some(e));
            }
        }
        let _ = scout_busy.try_set(false);
    });
    let run_scout = move || {
        let q = scout_q.get_untracked().trim().to_string();
        if q.chars().count() < 2 {
            next_gen(gens, GEN_SCOUT);
            scout_res.set(Some(Vec::new()));
            scout_busy.set(false);
            return;
        }
        scout_busy.set(true);
        let url = format!("/api/lobby/scout?q={}", uri_component(&q));
        fetch_json(url, gens, GEN_SCOUT, on_scout_done);
    };

    let rev_sig = crate::reference::use_reference().revision;
    let render_talent_section = move |hero: String,
                                      build_opt: Option<HeroBuilds>,
                                      picker: Option<AnyView>| {
        let sel = alt_idx.get();
        let (tiers, is_saved, hist_picks, def_name, alts) = match build_opt {
            Some(b) => {
                let (t, s) = active_build_tiers(&b, sel);
                (t, s, b.history_picks, b.default_name, b.alternates)
            }
            None => (Vec::new(), false, HashMap::new(), None, Vec::new()),
        };
        let has_tiers = !tiers.is_empty();
        let has_alts = !alts.is_empty();
        let rev = rev_sig.get();
        let picks_by_tier: std::collections::BTreeMap<i64, String> = tiers
            .iter()
            .map(|(lvl, tid)| (i64::from(*lvl), tid.clone()))
            .collect();
        let copy_code = (!hero.is_empty() && has_tiers)
            .then(|| {
                let hero_code = dim.with(|d| d.hyperlink_id(&hero));
                talents.with(|td| encode_hots_build(&picks_by_tier, &hero_code, td))
            })
            .flatten();
        let open_builder = (!hero.is_empty()).then(|| {
            // i18n-ignore
            let to = format!("/talents?hero={}", uri_component(&hero));
            view! { <Link to=to class="ds-btn small">{i18n::t("talents.open_builder")}</Link> }
        });
        view! {
            <section class="ds-sec cmp-sec">
                <div class="ds-sec-hd cmp-hd">
                    <h2>{i18n::t("companion.talents_title")}</h2>
                    {has_tiers.then(|| {
                        let lbl = if is_saved {
                            i18n::t("companion.build_pinned")
                        } else {
                            i18n::t("companion.build_history")
                        };
                        // i18n-ignore
                        let cls = if is_saved { "ds-tag win" } else { "ds-tag award" };
                        view! { <span class=cls>{lbl}</span> }
                    })}
                    {move || pinned_flash.get().then(|| view! {
                        <span class="ds-tag win">{i18n::t("companion.pinned_ok")}</span>
                    })}
                    <div class="cmp-hd-tools">
                        {copy_code.map(|c| {
                            let lbl = if is_saved && sel.is_none() {
                                i18n::t("talents.copy_default")
                            } else {
                                i18n::t("talents.copy_build")
                            };
                            copy_code_btn(c, lbl, true)
                        })}
                        {open_builder}
                        {(has_tiers && !is_saved).then(|| {
                            let h = hero.clone();
                            let hp = hist_picks;
                            view! {
                                <button type="button" class="ds-btn small" disabled=move || busy.get()
                                    on:click=move |_| {
                                        #[derive(Serialize)]
                                        struct Req<'a> {
                                            hero_id: &'a str,
                                            name: String,
                                            picks: &'a HashMap<String, String>,
                                            is_default: bool,
                                        }
                                        let body = serde_json::to_string(&Req {
                                            hero_id: &h,
                                            name: i18n::t("companion.default_build_name"),
                                            picks: &hp,
                                            is_default: true,
                                        })
                                        .unwrap_or_default();
                                        // i18n-ignore
                                        run_write("POST", "/api/builds", Some(body), busy, err, on_pinned);
                                    }>
                                    {i18n::t("companion.pin_default")}
                                </button>
                            }
                        })}
                        {picker}
                    </div>
                </div>
                {has_alts.then(|| {
                    let def_lbl = def_name.unwrap_or_else(|| i18n::t("companion.default_build_name"));
                    view! {
                        <div class="cmp-maps" style="margin-bottom:10px">
                            <button type="button"
                                // i18n-ignore
                                class=if sel.is_none() { "ds-pill on" } else { "ds-pill" }
                                on:click=move |_| alt_idx.set(None)>{def_lbl}</button>
                            {alts.into_iter().enumerate().map(|(i, a)| {
                                // i18n-ignore
                                let cls = if sel == Some(i) { "ds-pill on" } else { "ds-pill" };
                                view! {
                                    <button type="button" class=cls on:click=move |_| alt_idx.set(Some(i))>{a.name}</button>
                                }
                            }).collect_view()}
                        </div>
                    }
                })}
                {if hero.is_empty() {
                    view! { <p class="muted cmp-note">{i18n::t("companion.pick_hero_hint")}</p> }.into_any()
                } else if !has_tiers {
                    view! { <p class="muted cmp-note">{i18n::t("companion.no_build")}</p> }.into_any()
                } else {
                    let picks_vec: Vec<(i64, String)> = tiers.into_iter().map(|(lvl, tid)| (i64::from(lvl), tid)).collect();
                    let row = talents.with(|td| {
                        dim.with(|dm| render_build_row(picks_vec, &hero, td, dm, rev.as_deref(), false, false))
                    });
                    view! { <div class="ds-panel cmp-brow">{row}</div> }.into_any()
                }}
            </section>
        }
    };

    view! {
        <div class="ds-page cmp-page">
            {move || {
                let l_opt = lobby.get();
                let active_map = l_opt
                    .as_ref()
                    .and_then(|l| l.map.clone())
                    .unwrap_or_else(|| draft_map.get());
                let cover_style = if has_map_art(&active_map) {
                    map_art(&active_map)
                } else {
                    String::new()
                };
                let kicker = match &l_opt {
                    Some(l) => {
                        let status_lbl = if l.match_id.is_some() {
                            i18n::t("companion.status_linked")
                        // i18n-ignore
                        } else if l.status.as_deref() == Some("parse_failed") {
                            i18n::t("companion.status_unreadable")
                        } else {
                            i18n::t("companion.status_live")
                        };
                        let mut parts = vec![status_lbl];
                        if let Some(m) = l.map.as_deref() {
                            parts.push(maps.with(|ml| ml.label(m)));
                        }
                        if l.map_games > 0 {
                            let losses = l.map_games.saturating_sub(l.map_wins);
                            let pct = win_pct(l.map_wins, l.map_games).unwrap_or(0);
                            // i18n-ignore
                            parts.push(format!("{}–{losses} ({pct}%)", l.map_wins));
                        }
                        // i18n-ignore
                        parts.join(" · ")
                    }
                    None => i18n::t("companion.status_draft"),
                };
                let hero_names = dim.with(|d| d.names());
                view! {
                    <header class="ds-cover cmp-cover" style=cover_style>
                        <div class="cmp-cover-top">
                            <div>
                                <div class="ds-kicker">{kicker}</div>
                                <h1 class="ds-title">{i18n::t("companion.title")}</h1>
                                <div class="ds-subtitle">{i18n::t("companion.subtitle")}</div>
                            </div>
                            <div class="cmp-actions">
                                <Link to="/live" class="ds-btn">{i18n::t("nav.live")}</Link>
                                {l_opt.as_ref().and_then(|l| l.match_id).map(|id| view! {
                                    // i18n-ignore
                                    <Link to=format!("/match/{id}") class="ds-btn">{i18n::t("companion.open_match")}</Link>
                                })}
                                {l_opt.is_some().then(|| view! {
                                    <button type="button" class="ds-btn danger" disabled=move || busy.get()
                                        // i18n-ignore
                                        on:click=move |_| run_write("DELETE", "/api/lobby", None, busy, err, on_clear)>
                                        {i18n::t("companion.clear")}
                                    </button>
                                })}
                            </div>
                        </div>
                        <div class="cmp-cover-foot">
                            {match &l_opt {
                                Some(l) => {
                                    let cur_hero = l.hero.clone().unwrap_or_default();
                                    let missing_map = l.map.is_none();
                                    view! {
                                        <label class="cmp-hero-pick">
                                            <span class="ds-label">{i18n::t("companion.your_hero")}</span>
                                            {hero_select(hero_names.clone(), cur_hero, on_lobby_hero)}
                                        </label>
                                        {missing_map.then(|| map_pills(String::new(), on_lobby_map))}
                                    }.into_any()
                                }
                                None => map_pills(draft_map.get(), on_draft_map),
                            }}
                        </div>
                    </header>

                    {err.get().map(|e| view! { <div class="ds-err">{e}</div> })}

                    {match l_opt {
                        Some(l) => {
                            let (allies, enemies) = split_lobby_teams(&l);
                            let allies_v: Vec<(usize, LobbyPlayer)> =
                                allies.into_iter().map(|(i, p)| (i, p.clone())).collect();
                            let enemies_v: Vec<LobbyPlayer> =
                                enemies.into_iter().map(|(_, p)| p.clone()).collect();
                            let cur_map = l.map.unwrap_or_default();
                            let cur_hero = l.hero.unwrap_or_default();
                            let map_picks = rank_map_heroes(l.map_heroes, 8);
                            let me_idx = l.me;
                            let ml = maps.with(|m| m.label(&cur_map));
                            view! {
                                <section class="ds-sec cmp-sec cmp-teams">
                                    <div class="ds-panel flush cmp-team cmp-allies">
                                        <div class="ds-panel-hd">
                                            <span class="ds-label">{i18n::t("companion.allies")}</span>
                                        </div>
                                        {allies_v.into_iter().map(|(i, p)| render_row(me_idx == Some(i), false, p, Some(on_swap_team))).collect_view()}
                                    </div>
                                    <div class="ds-panel flush cmp-team cmp-enemies">
                                        <div class="ds-panel-hd">
                                            <span class="ds-label">{i18n::t("companion.enemies")}</span>
                                        </div>
                                        {enemies_v.into_iter().map(|p| render_row(false, true, p, Some(on_swap_team))).collect_view()}
                                    </div>
                                </section>
                                {(!map_picks.is_empty()).then(|| view! {
                                    <section class="ds-sec cmp-sec">
                                        <div class="ds-sec-hd cmp-hd">
                                            <h2>{i18n::t_args("companion.good_heroes", &[("map", &ml)])}</h2>
                                        </div>
                                        {hero_picks_grid(map_picks, on_lobby_hero)}
                                    </section>
                                })}
                                {(!cur_hero.is_empty()).then(|| render_talent_section(cur_hero, l.build, None))}
                            }.into_any()
                        }
                        None => {
                            let cur_map = draft_map.get();
                            let cur_map_lbl = maps.with(|m| m.label(&cur_map));
                            let cur_hero = draft_hero.get();
                            let picks = draft_heroes.get();
                            let hero_mu = hero_matchups.get();
                            let using_hero_mu = !cur_hero.is_empty() && hero_mu.is_some();
                            let (strong, tough) = hero_mu.unwrap_or_else(|| matchups.get());
                            let picker = Some(hero_select(hero_names, cur_hero.clone(), on_draft_hero));
                            view! {
                                <section class="ds-sec cmp-sec">
                                    <div class="ds-sec-hd cmp-hd">
                                        <h2>{i18n::t_args("companion.good_heroes", &[("map", &cur_map_lbl)])}</h2>
                                    </div>
                                    {if picks.is_empty() {
                                        view! { <p class="muted cmp-note">{i18n::t("companion.no_map_heroes")}</p> }.into_any()
                                    } else {
                                        hero_picks_grid(picks, on_draft_hero)
                                    }}
                                </section>
                                {render_talent_section(cur_hero, draft_build.get(), picker)}
                                {(!strong.is_empty() || !tough.is_empty()).then(|| view! {
                                    <section class="ds-sec cmp-sec">
                                        <div class="ds-sec-hd cmp-hd">
                                            <h2>{i18n::t("companion.matchups_title")}</h2>
                                            <span class="ds-tag">
                                                {if using_hero_mu {
                                                    i18n::t("companion.matchups_hero_tag")
                                                } else {
                                                    i18n::t("companion.matchups_personal_tag")
                                                }}
                                            </span>
                                        </div>
                                        <div class="cmp-teams">
                                            {matchup_col(i18n::t("companion.matchups_strong"), strong)}
                                            {matchup_col(i18n::t("companion.matchups_tough"), tough)}
                                        </div>
                                    </section>
                                })}
                                <section class="ds-sec cmp-sec">
                                    <div class="ds-sec-hd cmp-hd">
                                        <h2>{i18n::t("companion.scout_title")}</h2>
                                    </div>
                                    <form class="cmp-scout-bar" on:submit=move |ev| {
                                        ev.prevent_default();
                                        run_scout();
                                    }>
                                        <input class="ds-input cmp-grow" type="search"
                                            aria-label=i18n::t("companion.scout_title")
                                            placeholder=i18n::t("companion.scout_placeholder")
                                            prop:value=move || scout_q.get()
                                            on:input=move |ev| scout_q.set(event_target_value(&ev)) />
                                        <button type="submit" class="ds-btn primary" disabled=move || scout_busy.get()>
                                            {i18n::t("companion.scout_btn")}
                                        </button>
                                    </form>
                                    {move || match scout_res.get() {
                                        None => view! { <p class="muted cmp-note">{i18n::t("companion.scout_hint")}</p> }.into_any(),
                                        Some(r) if r.is_empty() => view! { <p class="muted cmp-note">{i18n::t("companion.scout_empty")}</p> }.into_any(),
                                        Some(r) => view! {
                                            <div class="ds-panel flush cmp-scout-list">
                                                {r.into_iter().map(|hit| render_row(false, true, LobbyPlayer {
                                                    name: hit.name,
                                                    battletag: String::new(),
                                                    toon_handle: (!hit.toon.is_empty()).then_some(hit.toon),
                                                    history: hit.history,
                                                    team: None,
                                                    party_size: None,
                                                    party_group: None,
                                                }, None)).collect_view()}
                                            </div>
                                        }.into_any(),
                                    }}
                                </section>
                            }.into_any()
                        }
                    }}
                }
            }}
        </div>
    }
}
