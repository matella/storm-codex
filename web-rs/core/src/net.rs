//! Browser I/O shared by the Rust front-end: fetch the series, follow the `/ws` live channel with
//! reconnection, 10 s safety-net poll. Same behaviour as `useLiveUpdates` + `useCast` in the React app.

use crate::i18n::{self, active};
use crate::model::CastSeries;
use futures_util::StreamExt;
use gloo_net::{
    http::Request,
    websocket::{futures::WebSocket, Message},
};
use gloo_timers::{callback::Interval, future::TimeoutFuture};

pub async fn fetch_cast() -> Result<CastSeries, String> {
    let r = Request::get("/api/cast")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !r.ok() {
        // i18n-ignore
        return Err(format!("HTTP {}", r.status()));
    }
    r.json::<serde_json::Value>()
        .await
        .map(|v| CastSeries::from_json(&v))
        .map_err(|e| e.to_string())
}

/// `GET path` decoded as raw `serde_json::Value` (shared across all bundles so typed decoders stay out of WASM).
pub async fn get_value(path: &str) -> Result<serde_json::Value, String> {
    get_json(path).await
}

/// `GET path` decoded as `serde_json::Value`, with `X-Total-Count`.
pub async fn get_value_counted(path: &str) -> Result<(serde_json::Value, Option<u64>), String> {
    get_json_counted(path).await
}

/// `GET path` decoded as `serde_json::Value` where `204 No Content` means `None`.
pub async fn get_value_opt(path: &str) -> Result<Option<serde_json::Value>, String> {
    get_json_opt(path).await
}

/// `GET path` decoded as `serde_json::Value` where `404 Not Found` means `None`.
pub async fn get_value_or_not_found(path: &str) -> Result<Option<serde_json::Value>, String> {
    get_json_or_not_found(path).await
}

/// `GET path` decoded as JSON; the error text is shown to the user (`path -> status`, like `get()` in api.ts).
pub async fn get_json<T: serde::de::DeserializeOwned>(path: &str) -> Result<T, String> {
    let r = Request::get(path).send().await.map_err(|e| e.to_string())?;
    if !r.ok() {
        // i18n-ignore
        return Err(format!("{path} → {}", r.status()));
    }
    r.json::<T>().await.map_err(|e| e.to_string())
}

/// `GET path` decoded as JSON, with the `X-Total-Count` header (`GET /api/matches`). A rejected request yields the
/// server's `{"error": "<code>"}` code when there is one, else `http_<status>`: a code the caller can branch on,
/// rendered for the user with `api_error::error_text`.
pub async fn get_json_counted<T: serde::de::DeserializeOwned>(
    path: &str,
) -> Result<(T, Option<u64>), String> {
    let r = Request::get(path).send().await.map_err(|e| e.to_string())?;
    if !r.ok() {
        // i18n-ignore
        let fallback = format!("http_{}", r.status());
        return Err(r
            .json::<serde_json::Value>()
            .await
            .ok()
            // i18n-ignore
            .and_then(|v| v.get("error")?.as_str().map(str::to_owned))
            .unwrap_or(fallback));
    }
    let total = r
        .headers()
        // i18n-ignore
        .get("x-total-count")
        .and_then(|v| v.parse().ok());
    Ok((r.json::<T>().await.map_err(|e| e.to_string())?, total))
}

/// `GET path` where `204 No Content` means "nothing" (`None`), as `fetchLive` does.
pub async fn get_json_opt<T: serde::de::DeserializeOwned>(path: &str) -> Result<Option<T>, String> {
    get_json_with_missing(path, 204).await
}

/// `GET path` where only `404 Not Found` means the requested item does not exist.
pub async fn get_json_or_not_found<T: serde::de::DeserializeOwned>(
    path: &str,
) -> Result<Option<T>, String> {
    get_json_with_missing(path, 404).await
}

async fn get_json_with_missing<T: serde::de::DeserializeOwned>(
    path: &str,
    missing: u16,
) -> Result<Option<T>, String> {
    let r = Request::get(path).send().await.map_err(|e| e.to_string())?;
    if r.status() == missing {
        return Ok(None);
    }
    if !r.ok() {
        // i18n-ignore
        return Err(format!("{path} → {}", r.status()));
    }
    r.json::<T>().await.map(Some).map_err(|e| e.to_string())
}

/// `n.toLocaleString(<active locale>)`.
pub fn fmt_n(n: f64) -> String {
    js_sys::Number::from(n)
        .to_locale_string(active().bcp47())
        .as_string()
        .unwrap_or_default()
}

/// Write request with a JSON body. A non-OK answer rejects with the server's `{"error": "<code>"}` code, or
/// `http_<status>` (same contract as `send()` in castApi.ts).
pub async fn send_json<B: serde::Serialize, T: serde::de::DeserializeOwned>(
    method: &str,
    path: &str,
    body: &B,
) -> Result<T, String> {
    let req = match method {
        // i18n-ignore
        "PUT" => Request::put(path),
        _ => Request::post(path),
    };
    let r = req
        .json(body)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !r.ok() {
        let status = r.status();
        return Err(r
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| {
                // i18n-ignore
                v.get("error")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            })
            // i18n-ignore
            .unwrap_or_else(|| format!("http_{status}")));
    }
    r.json::<T>().await.map_err(|e| e.to_string())
}

/// RAII guard for [`observe_width`]: disconnects the `ResizeObserver` when dropped.
pub struct WidthObserver {
    observer: web_sys::ResizeObserver,
    _cb: wasm_bindgen::closure::Closure<dyn FnMut()>,
}

impl Drop for WidthObserver {
    fn drop(&mut self) {
        self.observer.disconnect();
    }
}

/// Calls `on_width` with the element's width now and every time it changes (`ResizeObserver`), when it is > 0.
/// Dropping the returned [`WidthObserver`] disconnects the observer and frees its JS callback.
pub fn observe_width(id: &str, on_width: impl Fn(f64) + 'static) -> Option<WidthObserver> {
    use wasm_bindgen::{closure::Closure, JsCast};
    let el = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(id))?;
    let measure = {
        let el = el.clone();
        move || {
            let w = el.client_width() as f64;
            if w > 0.0 {
                on_width(w);
            }
        }
    };
    measure();
    let cb = Closure::<dyn FnMut()>::new(measure);
    let ro = web_sys::ResizeObserver::new(cb.as_ref().unchecked_ref()).ok()?;
    ro.observe(&el);
    Some(WidthObserver {
        observer: ro,
        _cb: cb,
    })
}

/// `fmtTime`: `dd/mm, hh:mm` (en-GB; the comma is part of the output) in the viewer's local time, in the active locale.
pub fn fmt_time(iso: Option<&str>) -> String {
    let Some(iso) = iso else { return "—".into() };
    let opts = js_sys::Object::new();
    // i18n-ignore
    for k in ["day", "month", "hour", "minute"] {
        // i18n-ignore
        let _ = js_sys::Reflect::set(&opts, &k.into(), &"2-digit".into());
    }
    let d = js_sys::Date::new(&iso.into());
    d.to_locale_string(active().bcp47(), &opts)
        .as_string()
        .unwrap_or_default()
}

pub fn now_ms() -> u64 {
    js_sys::Date::now() as u64
}

pub fn search() -> String {
    web_sys::window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default()
}

pub fn set_body_transparent() {
    if let Some(b) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.body())
    {
        // i18n-ignore
        let _ = b.style().set_property("background", "transparent");
        // i18n-ignore
        let _ = b.style().set_property("margin", "0");
    }
}

/// Sets `<html lang>` on the document root (no-op outside a browser).
pub fn set_document_lang(bcp47: &str) {
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    {
        let _ = el.set_attribute("lang", bcp47);
    }
}

/// An event of the `/ws` channel with the few fields the toasts show (`map` of a parsed match, `name` of a patch).
#[derive(Clone, Debug, Default)]
pub struct LiveEvent {
    pub kind: String,
    pub map: Option<String>,
    pub name: Option<String>,
}

/// Same channel for several consumers: `on` gets `"poll"` every 10 s, `"open"` after each (re)connection and
/// the `type` of every event received (`cast.updated`, `draft.updated`, ...).
pub fn start_live_events(on: impl Fn(&str) + Clone + 'static) {
    start_live_full(move |e| on(&e.kind));
}

/// Same as `start_live_events`, with the whole event (the synthetic `poll` and `open` events have only a `kind`).
pub fn start_live_full(on: impl Fn(&LiveEvent) + Clone + 'static) {
    let kind = |k: &str| LiveEvent {
        kind: k.into(),
        ..LiveEvent::default()
    };
    let poll = on.clone();
    // i18n-ignore
    Interval::new(10_000, move || poll(&kind("poll"))).forget();
    wasm_bindgen_futures::spawn_local(follow_live(on, true));
}

/// Follow the same channel with an owner-controlled lifetime and no built-in poll.
/// `open` is emitted only on reconnect; the owner is responsible for its initial fetch.
pub fn scoped_live_events(on: impl Fn(&str) + 'static) -> impl FnOnce() + Send + Sync {
    let (handle, registration) = futures_util::future::AbortHandle::new_pair();
    wasm_bindgen_futures::spawn_local(async move {
        let _ = futures_util::future::Abortable::new(
            follow_live(move |e| on(&e.kind), false),
            registration,
        )
        .await;
    });
    move || handle.abort()
}

async fn follow_live(on: impl Fn(&LiveEvent), mut notify_open: bool) {
    use gloo_net::websocket::State;
    let loc = web_sys::window().map(|w| w.location());
    let host = loc.as_ref().and_then(|l| l.host().ok()).unwrap_or_default();
    let wss = loc
        .and_then(|l| l.protocol().ok())
        // i18n-ignore
        .is_some_and(|p| p == "https:");
    // i18n-ignore
    let url = format!("{}://{host}/ws", if wss { "wss" } else { "ws" });
    let mut backoff_ms: u32 = 2_000;
    loop {
        let mut opened = false;
        if let Ok(mut ws) = WebSocket::open(&url) {
            // Wait until the handshake completes or fails so unreachable servers do not trigger
            // synthetic `"open"` refetch storms every 2 seconds.
            while matches!(ws.state(), State::Connecting) {
                TimeoutFuture::new(25).await;
            }
            if matches!(ws.state(), State::Open) {
                opened = true;
                backoff_ms = 2_000;
                if notify_open {
                    on(&LiveEvent {
                        // i18n-ignore
                        kind: "open".into(),
                        ..LiveEvent::default()
                    });
                }
                notify_open = true;
                while let Some(m) = ws.next().await {
                    match m {
                        Ok(Message::Text(t)) => {
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) {
                                let str_field = |k: &str| {
                                    v.get(k)
                                        .and_then(serde_json::Value::as_str)
                                        .map(str::to_owned)
                                };
                                // i18n-ignore
                                let e = LiveEvent {
                                    // i18n-ignore
                                    kind: str_field("type").unwrap_or_default(),
                                    // i18n-ignore
                                    map: str_field("map"),
                                    // i18n-ignore
                                    name: str_field("name"),
                                };
                                on(&e);
                            }
                        }
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
                on(&LiveEvent {
                    // i18n-ignore
                    kind: "close".into(),
                    ..LiveEvent::default()
                });
            }
        }
        TimeoutFuture::new(backoff_ms).await;
        if !opened {
            backoff_ms = (backoff_ms.saturating_mul(2)).min(30_000);
        }
    }
}

pub async fn fetch_draft() -> Result<crate::model::DraftState, String> {
    get_value("/api/draft")
        .await
        .map(|v| crate::model::DraftState::from_json(&v))
}

/// Recent heroes of the linked players (`None` query = nobody linked, nothing to fetch).
pub async fn fetch_lineup(query: &str) -> Result<crate::model::CastLineup, String> {
    get_value(&format!("/api/cast/lineup?{query}"))
        .await
        .map(|v| crate::model::CastLineup::from_json(&v))
}

pub fn pathname() -> String {
    web_sys::window()
        .and_then(|w| w.location().pathname().ok())
        .unwrap_or_default()
}

/// Reloads the page (no-op outside a browser).
pub fn reload() {
    if let Some(w) = web_sys::window() {
        let _ = w.location().reload();
    }
}

/// Local calendar day `YYYY-MM-DD` of an ISO date, in the viewer's time zone (not UTC: a game played in the
/// evening stays on the right local day).
pub fn local_day(iso: &str) -> String {
    day_of(&js_sys::Date::new(&iso.into()))
}

pub fn today_local() -> String {
    day_of(&js_sys::Date::new_0())
}

fn day_of(d: &js_sys::Date) -> String {
    format!(
        "{}-{:02}-{:02}",
        d.get_full_year(),
        d.get_month() + 1,
        d.get_date()
    )
}

/// `GET /api/matches?limit=n`, most recent first.
pub async fn fetch_matches(limit: u32) -> Result<Vec<crate::session::MatchSummary>, String> {
    get_value(&format!("/api/matches?limit={limit}"))
        .await
        .map(|v| crate::session::MatchSummary::list_from_json(&v))
}

pub async fn fetch_settings() -> Result<crate::session::Settings, String> {
    get_value("/api/settings")
        .await
        .map(|v| crate::session::Settings::from_json(&v))
}

/// `fmtDay` of the queue panel: a `YYYY-MM-DD` key as `Mon 09 Nov` (as in en-GB).
pub fn fmt_day(key: &str) -> String {
    let mut it = key.split('-').filter_map(|p| p.parse::<f64>().ok());
    let (Some(y), Some(m), Some(d)) = (it.next(), it.next(), it.next()) else {
        return key.to_string();
    };
    let opts = js_sys::Object::new();
    // i18n-ignore
    let _ = js_sys::Reflect::set(&opts, &"weekday".into(), &"short".into());
    // i18n-ignore
    let _ = js_sys::Reflect::set(&opts, &"day".into(), &"2-digit".into());
    // i18n-ignore
    let _ = js_sys::Reflect::set(&opts, &"month".into(), &"short".into());
    js_sys::Date::new_with_year_month_day(y as u32, m as i32 - 1, d as i32)
        .to_locale_date_string(active().bcp47(), &opts)
        .as_string()
        .unwrap_or_default()
}

/// `localStorage.getItem`; `None` when absent or when storage is blocked.
pub fn storage_get(key: &str) -> Option<String> {
    web_sys::window()?
        .local_storage()
        .ok()??
        .get_item(key)
        .ok()?
}

/// `localStorage.setItem`; a blocked storage is ignored (the page works without it).
pub fn storage_set(key: &str, value: &str) {
    if let Some(Some(s)) = web_sys::window().map(|w| w.local_storage().ok().flatten()) {
        let _ = s.set_item(key, value);
    }
}

/// `sessionStorage.getItem` (lives as long as the tab); `None` when absent or blocked.
pub fn session_get(key: &str) -> Option<String> {
    web_sys::window()?
        .session_storage()
        .ok()??
        .get_item(key)
        .ok()?
}

/// `sessionStorage.setItem`; a blocked storage is ignored.
pub fn session_set(key: &str, value: &str) {
    if let Some(Some(s)) = web_sys::window().map(|w| w.session_storage().ok().flatten()) {
        let _ = s.set_item(key, value);
    }
}

/// `GET /api/standalone/status`: `Ok(None)` when the route answers 404 (box deployment, not standalone).
pub async fn fetch_standalone_status() -> Result<Option<crate::standalone::Status>, String> {
    get_standalone("/api/standalone/status").await
}

pub const REFERENCE_PATH: &str = "/api/standalone/reference";

pub async fn fetch_reference_status() -> Result<Option<crate::standalone::ReferenceStatus>, String>
{
    get_standalone(REFERENCE_PATH).await
}

async fn get_standalone<T: serde::de::DeserializeOwned>(path: &str) -> Result<Option<T>, String> {
    let r = Request::get(path).send().await.map_err(|e| e.to_string())?;
    if r.status() == 404 {
        return Ok(None);
    }
    if !r.ok() {
        // i18n-ignore
        return Err(format!("{path} → {}", r.status()));
    }
    r.json().await.map(Some).map_err(|e| e.to_string())
}

/// `localStorage.removeItem`.
pub fn storage_remove(key: &str) {
    if let Some(Some(s)) = web_sys::window().map(|w| w.local_storage().ok().flatten()) {
        let _ = s.remove_item(key);
    }
}

/// `location.origin` (shown in the onboarding as the OBS source URLs).
pub fn origin() -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .unwrap_or_default()
}

/// Runs `f` once after `ms` milliseconds (`setTimeout`).
pub fn after_ms(ms: u32, f: impl FnOnce() + 'static) {
    gloo_timers::callback::Timeout::new(ms, f).forget();
}

/// Local midnight of a `YYYY-MM-DD` day (plus `plus_days`) as an ISO string; `None` for a date the browser cannot read.
pub fn local_midnight_iso(day: &str, plus_days: u32) -> Option<String> {
    // i18n-ignore
    let date = js_sys::Date::new(&format!("{day}T00:00:00").into());
    if date.get_time().is_nan() {
        return None;
    }
    date.set_date(date.get_date() + plus_days);
    Some(date.to_iso_string().into())
}

/// Query string of an aggregate request: the dates are local midnights converted to ISO, `to` made inclusive
/// (`aggParams`).
pub fn agg_params(f: &crate::aggregates::AggFilter) -> String {
    let from = f.from.as_deref().and_then(|d| local_midnight_iso(d, 0));
    let to = f.to.as_deref().and_then(|d| local_midnight_iso(d, 1));
    crate::aggregates::agg_query(f, from.as_deref(), to.as_deref())
}

/// Epoch milliseconds of an ISO date (`new Date(iso).getTime()`).
pub fn ts(iso: &str) -> f64 {
    js_sys::Date::new(&iso.into()).get_time()
}

fn locale(iso: &str, locale: &str, keys: &[(&str, &str)], date_only: bool) -> String {
    let opts = js_sys::Object::new();
    for (k, v) in keys {
        let _ = js_sys::Reflect::set(&opts, &(*k).into(), &(*v).into());
    }
    let d = js_sys::Date::new(&iso.into());
    let s = if date_only {
        d.to_locale_date_string(locale, &opts)
    } else {
        d.to_locale_string(locale, &opts)
    };
    s.as_string().unwrap_or_default()
}

/// `21:05` of an ISO date in local time (active locale, two digits).
pub fn hhmm(iso: &str) -> String {
    locale(
        iso,
        active().bcp47(),
        // i18n-ignore
        &[("hour", "2-digit"), ("minute", "2-digit")],
        false,
    )
}

/// `Mon, 9 November 2026` (as in en-GB) of an ISO date.
pub fn long_date(iso: &str) -> String {
    locale(
        iso,
        active().bcp47(),
        &[
            // i18n-ignore
            ("weekday", "short"),
            // i18n-ignore
            ("day", "numeric"),
            // i18n-ignore
            ("month", "long"),
            // i18n-ignore
            ("year", "numeric"),
        ],
        true,
    )
}

/// `05 Oct 26` (as in en-GB, two digits) of an ISO date, a dash without one (`fmtDate` of Trends).
pub fn fmt_date_short(iso: Option<&str>) -> String {
    match iso {
        Some(i) if !i.is_empty() => locale(
            i,
            active().bcp47(),
            // i18n-ignore
            &[("day", "2-digit"), ("month", "short"), ("year", "2-digit")],
            true,
        ),
        _ => "—".into(),
    }
}

/// `DateBlock` of the patch list: the local day of month (two digits) and `Mon YYYY` (as in en-GB).
pub fn date_block(iso: &str) -> (String, String) {
    let d = js_sys::Date::new(&iso.into());
    let opts = js_sys::Object::new();
    // i18n-ignore
    let _ = js_sys::Reflect::set(&opts, &"month".into(), &"short".into());
    let month: String = d
        .to_locale_date_string(active().bcp47(), &opts)
        .as_string()
        .unwrap_or_default();
    (
        format!("{:02}", d.get_date()),
        format!("{month} {}", d.get_full_year()),
    )
}

/// The admin token typed in Admin (kept in `localStorage`), empty when none (`authHeaders` in api.ts).
pub fn admin_token() -> String {
    storage_get("admin_token").unwrap_or_default()
}

/// Authenticated write (`scoutingWrite` / `adminFetch`): `Authorization: Bearer <token>` when a token is stored, a JSON
/// body when given. Returns the HTTP status and the body text; only a network failure is an `Err`.
pub async fn write(
    method: &str,
    url: &str,
    body: Option<String>,
    token: Option<&str>,
) -> Result<(u16, String), String> {
    let (content_type, body) = match body {
        Some(b) => (
            // i18n-ignore
            Some("application/json"),
            Some(wasm_bindgen::JsValue::from_str(&b)),
        ),
        None => (None, None),
    };
    write_raw(method, url, content_type, &[], body, token).await
}

/// Same as [`write`] with any body (`text/plain`, raw bytes) and extra headers.
pub async fn write_raw(
    method: &str,
    url: &str,
    content_type: Option<&str>,
    headers: &[(&str, &str)],
    body: Option<wasm_bindgen::JsValue>,
    token: Option<&str>,
) -> Result<(u16, String), String> {
    let mut builder = match method {
        // i18n-ignore
        "PUT" => Request::put(url),
        // i18n-ignore
        "PATCH" => Request::patch(url),
        // i18n-ignore
        "DELETE" => Request::delete(url),
        // i18n-ignore
        "GET" => Request::get(url),
        _ => Request::post(url),
    };
    let stored = admin_token();
    let token = token.unwrap_or(&stored);
    if !token.is_empty() {
        // i18n-ignore
        builder = builder.header("Authorization", &format!("Bearer {token}"));
    }
    if let Some(ct) = content_type {
        // i18n-ignore
        builder = builder.header("Content-Type", ct);
    }
    for (k, v) in headers {
        builder = builder.header(k, v);
    }
    let req = match body {
        Some(b) => builder.body(b).map_err(|e| e.to_string())?,
        None => builder.build().map_err(|e| e.to_string())?,
    };
    let r = req.send().await.map_err(|e| e.to_string())?;
    let status = r.status();
    Ok((status, r.text().await.unwrap_or_default()))
}

/// `navigator.clipboard.writeText` (called through `js_sys` because the typed API is unstable in web-sys).
pub async fn copy_text(text: &str) -> Result<(), String> {
    let nav = web_sys::window()
        .ok_or_else(|| i18n::t("net.no_window"))?
        .navigator();
    let clipboard = js_sys::Reflect::get(&nav, &"clipboard".into()) // i18n-ignore
        .map_err(|_| i18n::t("net.no_clipboard"))?;
    if clipboard.is_undefined() || clipboard.is_null() {
        return Err(i18n::t("net.no_clipboard"));
    }
    let f: js_sys::Function = js_sys::Reflect::get(&clipboard, &"writeText".into())
        .map_err(|_| i18n::t("net.no_write_text"))?
        .into();
    let p = f
        .call1(&clipboard, &text.into())
        .map_err(|_| i18n::t("net.copy_refused"))?;
    wasm_bindgen_futures::JsFuture::from(js_sys::Promise::from(p))
        .await
        .map(|_| ())
        .map_err(|_| i18n::t("net.copy_refused"))
}

/// `window.confirm`; `false` when there is no window.
pub fn confirm(message: &str) -> bool {
    web_sys::window().is_some_and(|w| w.confirm_with_message(message).unwrap_or(false))
}

/// Bytes of a chosen file, as a `Uint8Array` ready to be a request body.
pub async fn read_file_bytes(file: &web_sys::File) -> Result<wasm_bindgen::JsValue, String> {
    let buf = wasm_bindgen_futures::JsFuture::from(file.array_buffer())
        .await
        .map_err(|_| i18n::t("net.file_read_failed"))?;
    Ok(js_sys::Uint8Array::new(&buf).into())
}

/// Text of a chosen file.
pub async fn read_file_text(file: &web_sys::File) -> Result<String, String> {
    wasm_bindgen_futures::JsFuture::from(file.text())
        .await
        .ok()
        .and_then(|v| v.as_string())
        .ok_or_else(|| i18n::t("net.file_read_failed"))
}
