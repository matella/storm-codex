//! Runtime message catalogs.
//!
//! English is compiled in (`include_str!`) and is the always-present fallback, so the app renders with no
//! network. Another language is a JSON catalog fetched at startup and installed with [`set_active`]; a
//! language change reloads the page, which is why [`t`] returns a plain `String` with no reactive context.
//! Lookup order is active catalog, then English, then the key itself.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

/// A supported UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    Fr,
    De,
    Es,
    EsMx,
    It,
    Pl,
    PtBr,
    Ru,
    Ko,
    ZhHans,
    ZhHant,
    /// Pseudo-English for manual layout checks (`scripts/gen-pseudo-locale.py`). The variant does not exist in a
    /// release build, so release code cannot name it, resolve `?lang=qps` to it or offer it in the chip.
    #[cfg(debug_assertions)]
    Qps,
}

/// The locales a release build ships.
pub const RELEASE_LOCALES: &[Locale] = &[
    Locale::En,
    Locale::Fr,
    Locale::De,
    Locale::Es,
    Locale::EsMx,
    Locale::It,
    Locale::Pl,
    Locale::PtBr,
    Locale::Ru,
    Locale::Ko,
    Locale::ZhHans,
    Locale::ZhHant,
];

impl Locale {
    /// Short code, also the catalog file stem (`"en"`, `"fr"`).
    pub fn code(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Fr => "fr",
            Locale::De => "de",
            Locale::Es => "es",
            Locale::EsMx => "es-MX",
            Locale::It => "it",
            Locale::Pl => "pl",
            Locale::PtBr => "pt-BR",
            Locale::Ru => "ru",
            Locale::Ko => "ko",
            Locale::ZhHans => "zh-Hans",
            Locale::ZhHant => "zh-Hant",
            #[cfg(debug_assertions)]
            Locale::Qps => "qps",
        }
    }

    /// BCP 47 tag used for number and date formatting.
    pub fn bcp47(self) -> &'static str {
        match self {
            Locale::En => "en-GB",
            Locale::Fr => "fr-FR",
            Locale::De => "de-DE",
            Locale::Es => "es-ES",
            Locale::EsMx => "es-MX",
            Locale::It => "it-IT",
            Locale::Pl => "pl-PL",
            Locale::PtBr => "pt-BR",
            Locale::Ru => "ru-RU",
            Locale::Ko => "ko-KR",
            Locale::ZhHans => "zh-CN",
            Locale::ZhHant => "zh-TW",
            // Pseudo-English: a real tag keeps number and date formatting sane.
            #[cfg(debug_assertions)]
            Locale::Qps => "en-GB",
        }
    }
}

/// Why a catalog could not be loaded.
#[derive(Debug, PartialEq, Eq)]
pub enum CatalogError {
    /// The text is not valid JSON.
    Json(String),
    /// The JSON is valid but is not a flat object of string values.
    Shape(String),
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CatalogError::Json(e) => write!(f, "catalog is not valid JSON: {e}"),
            CatalogError::Shape(e) => write!(f, "catalog has the wrong shape: {e}"),
        }
    }
}

impl std::error::Error for CatalogError {}

/// A flat key to message map for one locale.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    messages: HashMap<String, String>,
}

impl Catalog {
    /// Parses a flat JSON object whose values are all strings.
    pub fn from_json(s: &str) -> Result<Catalog, CatalogError> {
        let value: serde_json::Value =
            serde_json::from_str(s).map_err(|e| CatalogError::Json(e.to_string()))?;
        let serde_json::Value::Object(map) = value else {
            return Err(CatalogError::Shape("top level is not an object".into()));
        };
        let mut messages = HashMap::with_capacity(map.len());
        for (key, v) in map {
            match v {
                serde_json::Value::String(text) => {
                    messages.insert(key, text);
                }
                _ => {
                    return Err(CatalogError::Shape(format!(
                        "value of `{key}` is not a string"
                    )))
                }
            }
        }
        Ok(Catalog { messages })
    }

    /// The translation for `key`. An empty string counts as missing.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.messages
            .get(key)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }
}

static EN: OnceLock<Catalog> = OnceLock::new();

/// Installs a custom English fallback catalog (used by the OBS bundles, which build `storm-web-core`
/// without `embed-en` and embed only their own generated `en.json` subset). Must be called before the
/// first lookup; subsequent calls are ignored.
pub fn install_english(raw: &str) {
    let _ = EN.set(Catalog::from_json(raw).unwrap_or_default());
}

fn english_catalog() -> &'static Catalog {
    EN.get_or_init(|| {
        #[cfg(feature = "embed-en")]
        {
            // The bundled file is validated by the unit tests; an invalid one degrades to keys rendering as themselves.
            Catalog::from_json(include_str!("../../i18n/en.json")).unwrap_or_default()
        }
        #[cfg(not(feature = "embed-en"))]
        {
            Catalog::default()
        }
    })
}

/// The English text for `key`, or the key itself when English lacks it.
fn english(key: &str) -> &str {
    english_catalog().get(key).unwrap_or(key)
}

struct Active {
    locale: Locale,
    catalog: Option<Catalog>,
}

thread_local! {
    // wasm is single-threaded, so a thread-local cell is the whole story.
    static ACTIVE: RefCell<Active> = const { RefCell::new(Active { locale: Locale::En, catalog: None }) };
}

/// Installs the active locale and its catalog (`None` means English only).
pub fn set_active(locale: Locale, catalog: Option<Catalog>) {
    ACTIVE.with(|a| *a.borrow_mut() = Active { locale, catalog });
}

/// The active locale.
pub fn active() -> Locale {
    ACTIVE.with(|a| a.borrow().locale)
}

/// Builds a `/api/dim/*` URL for the active UI locale: appends `?lang=<code>` unless English (or the
/// debug `qps` pseudo-locale, which has no dataset locale).
pub fn dim_url(path: &str) -> String {
    let loc = active();
    if loc == Locale::En || !RELEASE_LOCALES.contains(&loc) {
        path.to_string()
    } else {
        format!("{path}?lang={}", loc.code())
    }
}

/// A catalog key held in a `const` table. Opaque on purpose: it has a private field and no `Display`,
/// `Deref` or public accessor, so a consumer cannot render it by accident. The only route from a `Key` to text
/// is [`tk`], which goes through the catalog; forgetting the lookup is a compile error, not a raw
/// `nav.live` on screen. A label used as an identity or DOM string (an `id`, `aria-controls`, a map key) goes
/// through [`Key::dom_slug`], never through `tk`: translated text changes with the language and may contain spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key(&'static str);

impl Key {
    /// A stable ASCII identifier derived from the key (`"nav.stats"` -> `"stats"`), for DOM ids and anything
    /// else that must not change with the language. NEVER user-visible text: for display use [`tk`].
    pub fn dom_slug(self) -> &'static str {
        self.0.rsplit('.').next().unwrap_or(self.0)
    }

    /// The raw key, for this crate's own tests. Not public: `app` must go through [`tk`].
    #[cfg(test)]
    pub(crate) fn as_str(self) -> &'static str {
        self.0
    }
}

/// Marks a catalog key held in a `const` table (the catalog is resolved at runtime, so a const cannot hold a
/// translation). The i18n lint recognises `t_key("..")` like `t("..")`: the literal is not reported as prose
/// and has its key checked against the English catalog (`en.json`).
pub const fn t_key(key: &'static str) -> Key {
    Key(key)
}

/// Translates a [`Key`] from a const table: [`t`] on its text. A separate function rather than a generic `t`,
/// so `t("literal")` call sites and the lint's key detection stay as they are.
#[inline(never)]
pub fn tk(key: Key) -> String {
    t(key.0)
}

/// [`t_args`] for a [`Key`] from a const table.
#[inline(never)]
pub fn tk_args(key: Key, args: &[(&str, &str)]) -> String {
    t_args(key.0, args)
}

/// Translates `key`: active catalog, then English, then the key itself.
#[inline(never)]
pub fn t(key: &str) -> String {
    ACTIVE.with(|a| {
        let a = a.borrow();
        a.catalog
            .as_ref()
            .and_then(|c| c.get(key))
            .unwrap_or_else(|| english(key))
            .to_string()
    })
}

/// Endonym displayed for a supported locale, with the BCP 47 code as a fallback.
pub fn locale_name(locale: Locale) -> String {
    let key = format!("lang.{}", locale.code());
    let label = t(&key);
    if label != key {
        return label;
    }
    locale.code().to_owned()
}

/// Like [`t`], then replaces each `{name}` with the matching argument's value. Unmatched placeholders
/// stay as written; values are copied verbatim and never rescanned for further placeholders.
#[inline(never)]
pub fn t_args(key: &str, args: &[(&str, &str)]) -> String {
    substitute(&t(key), args)
}

/// Replaces each `{name}` in `template` with the matching argument; see [`t_args`].
#[inline(never)]
fn substitute(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let hit = after.find('}').and_then(|close| {
            let name = &after[..close];
            args.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (close, *v))
        });
        match hit {
            Some((close, value)) => {
                out.push_str(value);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// CLDR plural category of `n` in `locale`: `"one"`, `"few"`, `"many"` or `"other"` (`zero` and `two` are
/// not used by any shipped locale). Rules apply to `n.unsigned_abs()`. French and Brazilian Portuguese put 0
/// in `one`, English does not; Polish and Russian have `few` and `many` and no `other`; Korean and Chinese
/// have only `other`. Each locale's category set is declared in `i18n/manifest.json`, and a test pins them.
pub fn plural(n: i64, locale: Locale) -> &'static str {
    let n = n.unsigned_abs();
    let few = (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100));
    match locale {
        Locale::En | Locale::De | Locale::Es | Locale::EsMx | Locale::It => {
            if n == 1 {
                "one"
            } else {
                "other"
            }
        }
        #[cfg(debug_assertions)]
        Locale::Qps => {
            if n == 1 {
                "one"
            } else {
                "other"
            }
        }
        Locale::Fr | Locale::PtBr => {
            if n <= 1 {
                "one"
            } else {
                "other"
            }
        }
        Locale::Pl => {
            if n == 1 {
                "one"
            } else if few {
                "few"
            } else {
                "many"
            }
        }
        Locale::Ru => {
            if n % 10 == 1 && n % 100 != 11 {
                "one"
            } else if few {
                "few"
            } else {
                "many"
            }
        }
        Locale::Ko | Locale::ZhHans | Locale::ZhHant => "other",
    }
}

/// Plural lookup for a count: `"{base}.{category}"` in the active catalog, then the English text of
/// `"{base}.{category in English}"`, with `args` substituted as in [`t_args`]. The fallback uses English's
/// own category, never the active locale's: English has no `few` or `many`, so a Polish count whose
/// catalog lacks `matches.few` shows English's `matches.other`, not the bare key.
#[inline(never)]
pub fn t_plural(base: &str, n: i64, args: &[(&str, &str)]) -> String {
    let key = format!("{base}.{}", plural(n, active()));
    let template = ACTIVE
        .with(|a| {
            a.borrow()
                .catalog
                .as_ref()
                .and_then(|c| c.get(&key).map(str::to_string))
        })
        .unwrap_or_else(|| english(&format!("{base}.{}", plural(n, Locale::En))).to_string());
    substitute(&template, args)
}

/// Name shared by the `localStorage` key holding the chosen locale code and the `?lang=` query parameter.
pub const LANG_KEY: &str = "lang";

/// Picks the locale: the first valid match in order, the `lang` query parameter, then the stored value,
/// else English.
///
/// This is matching, not parsing. A raw value is compared for exact equality with the `code()` of each
/// locale in `shipped`; there is no decoding, case folding, trimming or cleanup. A value that does not
/// match (unknown, encoded, padded, empty, oversized) is skipped, so an unrecognised `?lang=` never
/// overrides a saved preference. The result is always one of the fixed `&'static str` codes, never caller
/// text, which is what lets a catalog URL be built from it safely. With duplicate `lang` parameters only
/// the first is considered. English is the fallback even when `shipped` omits it, because the English
/// catalog is compiled in.
pub fn resolve_locale(search: &str, stored: Option<&str>, shipped: &[Locale]) -> Locale {
    let from_query = search.trim_start_matches('?').split('&').find_map(|kv| {
        kv.strip_prefix(LANG_KEY)
            .and_then(|rest| rest.strip_prefix('='))
    });
    let matching = |raw: Option<&str>| shipped.iter().copied().find(|l| Some(l.code()) == raw);
    matching(from_query)
        .or_else(|| matching(stored))
        .unwrap_or(Locale::En)
}

/// Saves the chosen locale. Returns `false` when the write did not stick (storage blocked or full), which
/// is checked by reading the value back because `net::storage_set` swallows failures.
#[cfg(target_arch = "wasm32")]
pub fn store_locale(l: Locale) -> bool {
    crate::net::storage_set(LANG_KEY, l.code());
    crate::net::storage_get(LANG_KEY).as_deref() == Some(l.code())
}

/// What the language chip does after a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchOutcome {
    /// The target is both in force and what the user asked for: nothing to do.
    NoChange,
    /// The choice was persisted: reload once so the new locale is resolved at startup.
    Reload,
    /// The choice could not be persisted: do not reload, or the next startup would resolve the old locale
    /// again and the user would click forever.
    Blocked,
}

/// Whether a click on `target` changes nothing. `requested` is what the user asked for (`resolve_locale` over
/// the `?lang=` override and the stored choice). Being the locale in force is not enough: when a chosen
/// catalog failed, English is in force without having been asked for, and clicking EN is a real choice —
/// persisting it is what clears the fallback, instead of re-fetching the broken catalog on every load.
pub fn switch_is_noop(target: Locale, requested: Locale) -> bool {
    target == active() && target == requested
}

/// Decides what a click on `target` does, given what the user asked for and whether `store_locale` stuck.
pub fn switch_outcome(target: Locale, requested: Locale, stored_ok: bool) -> SwitchOutcome {
    if switch_is_noop(target, requested) {
        SwitchOutcome::NoChange
    } else if stored_ok {
        SwitchOutcome::Reload
    } else {
        SwitchOutcome::Blocked
    }
}

/// What the language chip must tell the user, beyond which button is pressed. A silent fallback is a bug:
/// each variant is a state in which the chip would otherwise look healthy while the user's intent was not met.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipNotice {
    /// Nothing to report.
    None,
    /// A switch was attempted and the choice could not be persisted (`SwitchOutcome::Blocked`).
    StorageBlocked,
    /// The locale the user chose (stored, or `?lang=`) is not the one in force: its catalog failed to load
    /// (404, timeout, malformed body), so the page fell back to English.
    CatalogUnavailable,
}

/// Decides the chip's degraded state. `blocked` is the outcome of the latest switch attempt. Otherwise the
/// locale the user asked for is what `resolve_locale` yields for `search` and `stored` (so an explicit
/// `?lang=en` over a stored `fr` is a request for English, not a failure); if the locale in force differs,
/// the catalog did not load. Pure so the decision is testable natively; `LangChip` only renders it.
pub fn chip_notice(
    search: &str,
    stored: Option<&str>,
    shipped: &[Locale],
    in_force: Locale,
    blocked: bool,
) -> ChipNotice {
    if blocked {
        ChipNotice::StorageBlocked
    } else if resolve_locale(search, stored, shipped) != in_force {
        ChipNotice::CatalogUnavailable
    } else {
        ChipNotice::None
    }
}

/// The href with every `lang` query parameter removed, other parameters and the fragment kept in order;
/// `None` when there was none. A chip click uses it because `?lang=` outranks storage: reloading the same
/// URL would resolve the old language again.
pub fn href_without_lang(href: &str) -> Option<String> {
    let (rest, fragment) = match href.split_once('#') {
        Some((r, f)) => (r, Some(f)),
        None => (href, None),
    };
    let (base, query) = rest.split_once('?')?;
    let is_lang = |p: &str| p.split('=').next() == Some(LANG_KEY);
    if !query.split('&').any(is_lang) {
        return None;
    }
    let kept: Vec<&str> = query.split('&').filter(|p| !is_lang(p)).collect();
    let mut out = base.to_string();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    Some(out)
}

/// The locales this build can load: `RELEASE_LOCALES`, plus the `qps` pseudo-locale in a debug build.
/// `manifest.json` describes a release and stays bound to `RELEASE_LOCALES`, not to this.
#[cfg(debug_assertions)]
pub fn shipped() -> &'static [Locale] {
    const DEBUG_LOCALES: &[Locale] = &[
        Locale::En,
        Locale::Fr,
        Locale::De,
        Locale::Es,
        Locale::EsMx,
        Locale::It,
        Locale::Pl,
        Locale::PtBr,
        Locale::Ru,
        Locale::Ko,
        Locale::ZhHans,
        Locale::ZhHant,
        Locale::Qps,
    ];
    DEBUG_LOCALES
}

/// The locales this build can load: exactly `RELEASE_LOCALES`.
#[cfg(not(debug_assertions))]
pub fn shipped() -> &'static [Locale] {
    RELEASE_LOCALES
}

/// Where a locale's catalog is served under `base_url` (e.g. `"/v2/app/i18n"`, `"/v2/sources/i18n"`,
/// `"/v2/overlay/i18n"`). Built from the fixed `Locale::code()` only, never from a caller-supplied string.
///
/// The prefix must agree with `public_url` in the bundle's `Trunk.toml`; changing one without the
/// other silently breaks the fetch (and so every non-English locale falls back to English).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // only the wasm fetch and the tests call it
fn bundle_catalog_url(base_url: &str, l: Locale) -> String {
    format!("{base_url}/{}.json", l.code())
}

#[cfg(test)]
fn catalog_url(l: Locale) -> String {
    bundle_catalog_url("/v2/app/i18n", l)
}

/// Installs a fetched catalog body for `l` and returns the locale in force. `None` (the fetch failed) or any
/// body that is not a valid catalog keeps English active and returns `Locale::En`.
pub fn install_fetched(l: Locale, body: Option<&str>) -> Locale {
    match body.map(Catalog::from_json) {
        Some(Ok(catalog)) => {
            set_active(l, Some(catalog));
            l
        }
        _ => {
            set_active(Locale::En, None);
            Locale::En
        }
    }
}

/// How long startup waits for a catalog before giving up and keeping English. The catalog is a small static
/// file served from the same origin, normally ready in tens of milliseconds, so two seconds is generous; if
/// it ever fires the wait is already noticeable, which is the point: a hung request must cost a short delay,
/// never a page that does not mount.
#[cfg(target_arch = "wasm32")]
const FETCH_TIMEOUT_MS: u32 = 2_000;

/// Fetches and installs the catalog for `l` from `base_url`, returning the locale in force (`En` on any
/// failure or timeout, so the page always renders). English is compiled in and is never fetched.
#[cfg(target_arch = "wasm32")]
pub async fn load_bundle_catalog(l: Locale, base_url: &str) -> Locale {
    if l == Locale::En {
        return install_fetched(l, None);
    }
    let url = bundle_catalog_url(base_url, l);
    let fetch = std::pin::pin!(fetch_catalog_text(&url));
    let timeout = std::pin::pin!(gloo_timers::future::TimeoutFuture::new(FETCH_TIMEOUT_MS));
    let body = match futures_util::future::select(fetch, timeout).await {
        futures_util::future::Either::Left((body, _)) => body,
        futures_util::future::Either::Right(_) => None,
    };
    install_fetched(l, body.as_deref())
}

/// Fetches and installs the app catalog for `l` (`/v2/app/i18n/<code>.json`).
#[cfg(target_arch = "wasm32")]
pub async fn load_active_catalog(l: Locale) -> Locale {
    load_bundle_catalog(l, "/v2/app/i18n").await
}

/// `GET` of a catalog; `None` on a network error or any non-2xx status.
#[cfg(target_arch = "wasm32")]
async fn fetch_catalog_text(path: &str) -> Option<String> {
    let r = gloo_net::http::Request::get(path).send().await.ok()?;
    if !r.ok() {
        return None;
    }
    r.text().await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ACTIVE` is thread-local and libtest may run tests inline on one thread, so a test that depends on
    /// English state resets it first instead of trusting what an earlier test left behind.
    fn reset() {
        set_active(Locale::En, None);
    }

    #[test]
    fn href_without_lang_strips_only_the_lang_parameter() {
        let f = href_without_lang;
        assert_eq!(f("http://h/v2/?lang=en"), Some("http://h/v2/".into()));
        assert_eq!(
            f("http://h/v2/?x=1&lang=en"),
            Some("http://h/v2/?x=1".into())
        );
        assert_eq!(
            f("http://h/v2/?lang=en&x=1"),
            Some("http://h/v2/?x=1".into())
        );
        assert_eq!(
            f("http://h/v2/?a=1&lang=en&b=2"),
            Some("http://h/v2/?a=1&b=2".into())
        );
        assert_eq!(
            f("http://h/v2/?lang=fr#section"),
            Some("http://h/v2/#section".into())
        );
        assert_eq!(
            f("http://h/v2/?x=1&lang=fr#s"),
            Some("http://h/v2/?x=1#s".into())
        );
        assert_eq!(f("http://h/v2/?mylang=en"), None);
        assert_eq!(f("http://h/v2/?langx=1"), None);
        assert_eq!(f("http://h/v2/?lang_code=en"), None);
        assert_eq!(f("http://h/v2/?"), None);
        assert_eq!(f("http://h/v2/?x=1#lang=en"), None);
        assert_eq!(
            f("http://h/v2/?lang=en&lang=fr"),
            Some("http://h/v2/".into())
        );
        assert_eq!(f("http://h/v2/?lang"), Some("http://h/v2/".into()));
        assert_eq!(f("http://h/v2/?lang="), Some("http://h/v2/".into()));
        assert_eq!(f("http://h/v2/?x=1"), None);
        assert_eq!(f("http://h/v2/"), None);
        assert_eq!(f("http://h/v2/#lang=en"), None);
    }

    #[test]
    fn switching_without_working_storage_does_not_ask_for_a_reload() {
        // A write that cannot stick must not reload, or the chip loops forever.
        reset();
        assert_eq!(
            switch_outcome(Locale::Fr, Locale::En, false),
            SwitchOutcome::Blocked
        );
        assert_eq!(
            switch_outcome(Locale::Fr, Locale::En, true),
            SwitchOutcome::Reload
        );
    }

    #[test]
    fn choosing_the_fallback_after_a_failed_catalog_persists_it() {
        // fr is stored but its catalog failed, so English is in force. Clicking EN is a real choice, not a
        // no-op: persisting it is the only way out of a notice that would otherwise return on every load,
        // each one re-fetching the broken catalog and waiting up to the timeout before mounting.
        reset();
        assert!(!switch_is_noop(Locale::En, Locale::Fr));
        assert_eq!(
            switch_outcome(Locale::En, Locale::Fr, true),
            SwitchOutcome::Reload
        );
        // Clicking FR there still retries the catalog, as before.
        assert!(!switch_is_noop(Locale::Fr, Locale::Fr));
        assert_eq!(
            switch_outcome(Locale::Fr, Locale::Fr, true),
            SwitchOutcome::Reload
        );
    }

    #[test]
    fn chip_is_quiet_when_the_locale_in_force_is_the_one_asked_for() {
        let sh = RELEASE_LOCALES;
        assert_eq!(
            chip_notice("", None, sh, Locale::En, false),
            ChipNotice::None
        );
        assert_eq!(
            chip_notice("", Some("fr"), sh, Locale::Fr, false),
            ChipNotice::None
        );
        // An unknown stored value was never a choice, so English is not a fallback from it.
        assert_eq!(
            chip_notice("", Some("xx"), sh, Locale::En, false),
            ChipNotice::None
        );
        // An explicit ?lang= wins over storage: English in force is what was asked for.
        assert_eq!(
            chip_notice("?lang=en", Some("fr"), sh, Locale::En, false),
            ChipNotice::None
        );
    }

    #[test]
    fn chip_reports_a_stored_choice_whose_catalog_did_not_load() {
        // localStorage says fr, the fetch failed, English is in force: the chip must not look healthy.
        let sh = RELEASE_LOCALES;
        assert_eq!(
            chip_notice("", Some("fr"), sh, Locale::En, false),
            ChipNotice::CatalogUnavailable
        );
        assert_eq!(
            chip_notice("?lang=fr", None, sh, Locale::En, false),
            ChipNotice::CatalogUnavailable
        );
    }

    #[test]
    fn chip_reports_blocked_storage_and_it_outranks_the_fallback() {
        let sh = RELEASE_LOCALES;
        assert_eq!(
            chip_notice("", None, sh, Locale::En, true),
            ChipNotice::StorageBlocked
        );
        assert_eq!(
            chip_notice("", Some("fr"), sh, Locale::En, true),
            ChipNotice::StorageBlocked
        );
        // A later successful attempt clears the flag, which clears the notice.
        assert_eq!(
            chip_notice("", None, sh, Locale::En, false),
            ChipNotice::None
        );
    }

    #[test]
    fn switching_to_the_locale_in_force_and_asked_for_does_nothing() {
        reset();
        assert!(switch_is_noop(Locale::En, Locale::En));
        assert_eq!(
            switch_outcome(Locale::En, Locale::En, true),
            SwitchOutcome::NoChange
        );
        assert_eq!(
            switch_outcome(Locale::En, Locale::En, false),
            SwitchOutcome::NoChange
        );
    }

    #[test]
    fn falls_back_to_english_per_key() {
        set_active(
            Locale::Fr,
            Some(Catalog::from_json(r#"{"a":"Aa"}"#).unwrap()),
        );
        assert_eq!(t("a"), "Aa");
        assert_eq!(t("nav.live"), english("nav.live")); // present in en.json, absent from fr
    }

    #[test]
    fn empty_translation_counts_as_missing() {
        set_active(
            Locale::Fr,
            Some(Catalog::from_json(r#"{"nav.live":""}"#).unwrap()),
        );
        assert_eq!(t("nav.live"), english("nav.live"));
    }

    #[test]
    fn unknown_key_renders_the_key_itself() {
        reset();
        assert_eq!(t("no.such.key"), "no.such.key");
    }

    #[test]
    fn dim_url_adds_lang_only_off_english() {
        reset();
        assert_eq!(dim_url("/api/dim/heroes"), "/api/dim/heroes");
        set_active(Locale::Fr, None);
        assert_eq!(dim_url("/api/dim/heroes"), "/api/dim/heroes?lang=fr");
        set_active(Locale::ZhHant, None);
        assert_eq!(dim_url("/api/dim/maps"), "/api/dim/maps?lang=zh-Hant");
        #[cfg(debug_assertions)]
        {
            set_active(Locale::Qps, None);
            assert_eq!(dim_url("/api/dim/talents"), "/api/dim/talents");
        }
        reset();
    }

    #[test]
    fn substitutes_named_placeholders() {
        reset();
        assert_eq!(
            t_args("matches.other", &[("count", "12"), ("map", "Braxis")]),
            "12 matches on Braxis"
        );
    }

    #[test]
    fn missing_arg_leaves_the_placeholder_and_keeps_surrounding_text() {
        reset();
        assert_eq!(
            t_args("matches.other", &[("count", "12")]),
            "12 matches on {map}"
        );
    }

    #[test]
    fn extra_args_are_ignored_and_values_are_not_rescanned() {
        reset();
        assert_eq!(
            t_args(
                "matches.other",
                &[("count", "{map}"), ("map", "Braxis"), ("zz", "x")]
            ),
            "{map} matches on Braxis"
        );
    }

    #[test]
    fn french_plural_puts_zero_and_one_in_one() {
        for (n, want) in [(0, "one"), (1, "one"), (2, "other")] {
            assert_eq!(plural(n, Locale::Fr), want);
        }
    }

    #[test]
    fn plural_matches_cldr_for_integers() {
        const NS: [i64; 13] = [0, 1, 2, 5, 11, 12, 21, 22, 25, 101, 102, 111, 112];
        let pl = "many one few many many many many few many many few many many";
        let ru = "many one few many many many one few many one few many many";
        let fr = "one one other other other other other other other other other other other";
        let en = "other one other other other other other other other other other other other";
        let ko = "other other other other other other other other other other other other other";
        let table = [
            (Locale::En, en),
            (Locale::Fr, fr),
            (Locale::De, en),
            (Locale::Es, en),
            (Locale::EsMx, en),
            (Locale::It, en),
            (Locale::Pl, pl),
            (Locale::PtBr, fr),
            (Locale::Ru, ru),
            (Locale::Ko, ko),
            (Locale::ZhHans, ko),
            (Locale::ZhHant, ko),
        ];
        for (l, want) in table {
            let got: Vec<&str> = NS.iter().map(|n| plural(*n, l)).collect();
            assert_eq!(got.join(" "), want, "{}", l.code());
        }
    }

    #[test]
    fn plural_ignores_the_sign() {
        assert_eq!(plural(-1, Locale::En), "one");
        assert_eq!(plural(-22, Locale::Pl), "few");
        assert_eq!(plural(i64::MIN, Locale::Ru), "many");
    }

    #[test]
    fn plural_categories_match_the_manifest() {
        #[derive(serde::Deserialize)]
        struct Row {
            code: String,
            plurals: Vec<String>,
        }
        let m: Vec<Row> = serde_json::from_str(include_str!("../../i18n/manifest.json")).unwrap();
        for r in &m {
            let l = *RELEASE_LOCALES
                .iter()
                .find(|l| l.code() == r.code)
                .expect("manifest code is a release locale");
            let got: std::collections::BTreeSet<&str> = (0..=200).map(|n| plural(n, l)).collect();
            let want: std::collections::BTreeSet<&str> =
                r.plurals.iter().map(String::as_str).collect();
            assert_eq!(got, want, "{}", r.code);
        }
    }

    fn pl_catalog(json: &str) {
        set_active(Locale::Pl, Some(Catalog::from_json(json).unwrap()));
    }

    #[test]
    fn t_plural_falls_back_to_english_category() {
        pl_catalog(r#"{"matches.one": "{count} mecz na {map}"}"#);
        let got = t_plural("matches", 5, &[("count", "5"), ("map", "X")]);
        reset();
        assert_eq!(got, "5 matches on X");
    }

    #[test]
    fn t_plural_uses_the_active_category() {
        pl_catalog(r#"{"matches.few": "{count} mecze na {map}"}"#);
        let got = t_plural("matches", 22, &[("count", "22"), ("map", "X")]);
        reset();
        assert_eq!(got, "22 mecze na X");
    }

    #[cfg(debug_assertions)]
    #[test]
    fn debug_shipped_is_the_release_locales_then_qps() {
        let want: Vec<Locale> = RELEASE_LOCALES
            .iter()
            .copied()
            .chain([Locale::Qps])
            .collect();
        assert_eq!(shipped(), want.as_slice());
    }

    #[test]
    fn english_plural_puts_zero_in_other() {
        for (n, want) in [(0, "other"), (1, "one"), (2, "other")] {
            assert_eq!(plural(n, Locale::En), want);
        }
    }

    #[test]
    fn malformed_catalog_json_is_an_error_not_a_panic() {
        assert!(Catalog::from_json("{").is_err());
        assert!(Catalog::from_json("[]").is_err()); // not an object
        assert!(Catalog::from_json(r#"{"a":1}"#).is_err()); // value not a string
    }

    #[test]
    fn bundled_english_catalog_parses_and_has_the_pinned_keys() {
        assert!(Catalog::from_json(include_str!("../../i18n/en.json")).is_ok());
        assert_eq!(english("matches.one"), "{count} match on {map}");
        assert_eq!(english("error.generic"), "Something went wrong ({code})");
        assert_eq!(english("lang.fr"), "Français");
    }

    #[test]
    fn every_release_locale_has_an_endonym_key() {
        // The language picker labels each option with `t("lang.<code>")`; a missing key would show the bare key.
        let expected = [
            ("en", "English"),
            ("fr", "Français"),
            ("de", "Deutsch"),
            ("es", "Español (España)"),
            ("es-MX", "Español (México)"),
            ("it", "Italiano"),
            ("pl", "Polski"),
            ("pt-BR", "Português (Brasil)"),
            ("ru", "Русский"),
            ("ko", "한국어"),
            ("zh-Hans", "简体中文"),
            ("zh-Hant", "繁體中文"),
        ];
        assert_eq!(RELEASE_LOCALES.len(), expected.len());
        for (l, (code, endonym)) in RELEASE_LOCALES.iter().zip(expected) {
            assert_eq!(l.code(), code);
            let key = format!("lang.{}", l.code());
            assert_ne!(english(&key), key, "{key} is missing from en.json");
            assert_eq!(english(&key), endonym);
        }
    }

    #[test]
    fn every_shipped_catalog_parses_with_the_runtime_parser() {
        // The runtime rejects a catalog whole if any value is not a string, so a translator's `null` for an
        // untranslated entry, or a number, would fall every user of that language back to English with the
        // warning. The i18n lint checks keys and placeholders, not value types; this uses the parser the app
        // runs, on every catalog the manifest lists.
        #[derive(serde::Deserialize)]
        struct Row {
            code: String,
        }
        let m: Vec<Row> = serde_json::from_str(include_str!("../../i18n/manifest.json")).unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../i18n");
        assert!(m.len() > 2, "the manifest lists more than en and fr");
        for r in &m {
            let path = dir.join(format!("{}.json", r.code));
            let body = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{} cannot be read: {e}", path.display()));
            let cat = Catalog::from_json(&body);
            assert!(
                cat.is_ok(),
                "{}.json would be rejected at runtime: {:?}",
                r.code,
                cat.err()
            );
        }
    }

    #[test]
    fn locale_tags_are_pinned() {
        assert_eq!(Locale::En.code(), "en");
        assert_eq!(Locale::Fr.code(), "fr");
        assert_eq!(Locale::En.bcp47(), "en-GB"); // not en-US: matches the dates the app already renders
        assert_eq!(Locale::Fr.bcp47(), "fr-FR");
    }

    /// `net.rs` is wasm-only so the native suite cannot exercise it; this reads the source instead.
    #[test]
    fn net_rs_holds_no_hardcoded_locale() {
        let src = include_str!("net.rs");
        for tag in ["fr-FR", "en-GB", "en-US"] {
            assert!(
                !src.contains(&format!("\"{tag}\"")),
                "net.rs still hardcodes {tag}; use active().bcp47()"
            );
        }
    }

    #[test]
    fn set_active_round_trips() {
        set_active(Locale::En, None);
        assert_eq!(active(), Locale::En);
        set_active(Locale::Fr, None);
        assert_eq!(active(), Locale::Fr);
        reset();
    }

    #[test]
    fn the_default_active_locale_is_english() {
        // A fresh thread sees the thread_local initialiser, untouched by any other test.
        assert_eq!(
            std::thread::spawn(active).join().unwrap_or(Locale::Fr),
            Locale::En
        );
    }

    const SHIPPED: &[Locale] = &[Locale::En, Locale::Fr];

    #[test]
    fn query_beats_storage_beats_default() {
        assert_eq!(resolve_locale("?lang=fr", None, SHIPPED), Locale::Fr);
        assert_eq!(resolve_locale("?lang=en", Some("fr"), SHIPPED), Locale::En);
        assert_eq!(resolve_locale("", Some("fr"), SHIPPED), Locale::Fr);
        assert_eq!(resolve_locale("", None, SHIPPED), Locale::En);
    }

    #[test]
    fn a_locale_not_shipped_is_refused() {
        // D8: a locale with no catalog is never offered, and never accepted either
        assert_eq!(resolve_locale("?lang=fr", None, &[Locale::En]), Locale::En);
    }

    #[test]
    fn qps_is_refused_against_the_release_locales() {
        // What a release build resolves against: the pseudo-locale cannot be selected by URL or by storage
        assert_eq!(
            resolve_locale("?lang=qps", None, RELEASE_LOCALES),
            Locale::En
        );
        assert_eq!(resolve_locale("", Some("qps"), RELEASE_LOCALES), Locale::En);
        assert_eq!(
            resolve_locale("?lang=qps&x=1", Some("fr"), RELEASE_LOCALES),
            Locale::Fr
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn debug_shipped_is_a_superset_of_the_release_locales() {
        // DEBUG_LOCALES is written by hand; this catches it drifting from RELEASE_LOCALES.
        assert!(RELEASE_LOCALES.iter().all(|l| shipped().contains(l)));
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn release_shipped_is_exactly_the_release_locales() {
        assert_eq!(shipped(), RELEASE_LOCALES);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn qps_is_a_debug_locale_with_an_english_format_tag() {
        assert_eq!(Locale::Qps.code(), "qps");
        assert_eq!(Locale::Qps.bcp47(), "en-GB");
        assert_eq!(plural(1, Locale::Qps), "one");
        assert_eq!(plural(0, Locale::Qps), "other");
        assert!(shipped().contains(&Locale::Qps));
        assert_eq!(resolve_locale("?lang=qps", None, shipped()), Locale::Qps);
        assert!(RELEASE_LOCALES.iter().all(|l| *l != Locale::Qps));
    }

    #[test]
    fn hostile_and_unknown_lang_values_fall_back_to_english() {
        for s in [
            "?lang=zh",
            "?lang=../fonts/x",
            "?lang=%2e%2e%2ffr",
            "?lang=fr%00",
            "?lang=FR..",
            "?lang=",
            "?lang=en+fr",
            "?other=1&lang=nope",
        ] {
            assert_eq!(resolve_locale(s, None, SHIPPED), Locale::En, "{s}");
        }
        let long = format!("?lang={}", "f".repeat(4096));
        assert_eq!(resolve_locale(&long, None, SHIPPED), Locale::En);
    }

    #[test]
    fn exact_matching_is_pinned_against_plausible_normalisation() {
        // Each of these would match a shipped code under exactly one "helpful" transformation.
        // They exist so that adding that transformation fails a test instead of passing silently.
        for s in [
            "?lang=FR",     // case folding
            "?lang=%66%72", // percent-decoding
            "?lang=fr ",    // trailing-whitespace trim
            "?lang= fr",    // leading-whitespace trim
            "?lang=%20fr",  // percent-decoding plus trim
        ] {
            assert_eq!(resolve_locale(s, None, SHIPPED), Locale::En, "{s}");
        }
    }

    #[test]
    fn english_is_the_fallback_when_shipped_omits_it() {
        assert_eq!(resolve_locale("?lang=fr", None, &[]), Locale::En);
        assert_eq!(resolve_locale("", Some("fr"), &[Locale::En]), Locale::En);
        assert_eq!(resolve_locale("", Some("en"), &[Locale::Fr]), Locale::En);
    }

    #[test]
    fn the_first_duplicate_lang_wins_and_the_question_mark_is_optional() {
        assert_eq!(
            resolve_locale("?lang=zh&lang=fr", None, SHIPPED),
            Locale::En
        );
        assert_eq!(
            resolve_locale("?lang=fr&lang=zh", None, SHIPPED),
            Locale::Fr
        );
        assert_eq!(resolve_locale("lang=fr", None, SHIPPED), Locale::Fr);
    }

    #[test]
    fn an_unrecognised_lang_is_ignored_rather_than_forcing_english() {
        assert_eq!(resolve_locale("?lang=zh", Some("fr"), SHIPPED), Locale::Fr);
        assert_eq!(
            resolve_locale("?lang=../../x", Some("fr"), SHIPPED),
            Locale::Fr
        );
        assert_eq!(
            resolve_locale("?lang=zh", Some("../../x"), SHIPPED),
            Locale::En
        );
    }

    #[test]
    fn a_corrupt_stored_value_falls_back_to_english() {
        assert_eq!(resolve_locale("", Some("../../x"), SHIPPED), Locale::En);
    }

    #[test]
    fn lang_is_matched_as_a_whole_parameter_not_a_substring() {
        assert_eq!(resolve_locale("?mylang=fr", None, SHIPPED), Locale::En);
        assert_eq!(
            resolve_locale("?x=1&lang=fr&y=2", None, SHIPPED),
            Locale::Fr
        );
    }

    #[test]
    fn catalog_url_is_built_only_from_a_shipped_code() {
        assert_eq!(catalog_url(Locale::Fr), "/v2/app/i18n/fr.json");
        assert_eq!(catalog_url(Locale::En), "/v2/app/i18n/en.json");
    }

    #[test]
    fn a_failed_or_malformed_fetch_leaves_english_active() {
        reset();
        // install_fetched is the seam the async fetch calls; None = network failure
        assert_eq!(install_fetched(Locale::Fr, None), Locale::En);
        assert_eq!(install_fetched(Locale::Fr, Some("{")), Locale::En);
        assert_eq!(install_fetched(Locale::Fr, Some("[]")), Locale::En);
        assert_eq!(active(), Locale::En);
        assert_eq!(
            install_fetched(Locale::Fr, Some(r#"{"nav.live":"En direct"}"#)),
            Locale::Fr
        );
        assert_eq!(t("nav.live"), "En direct");
        reset();
    }

    #[test]
    fn every_locale_has_its_code_and_tag() {
        let table = [
            (Locale::En, "en", "en-GB"),
            (Locale::Fr, "fr", "fr-FR"),
            (Locale::De, "de", "de-DE"),
            (Locale::Es, "es", "es-ES"),
            (Locale::EsMx, "es-MX", "es-MX"),
            (Locale::It, "it", "it-IT"),
            (Locale::Pl, "pl", "pl-PL"),
            (Locale::PtBr, "pt-BR", "pt-BR"),
            (Locale::Ru, "ru", "ru-RU"),
            (Locale::Ko, "ko", "ko-KR"),
            (Locale::ZhHans, "zh-Hans", "zh-CN"),
            (Locale::ZhHant, "zh-Hant", "zh-TW"),
        ];
        for (l, code, tag) in table {
            assert_eq!(l.code(), code);
            assert_eq!(l.bcp47(), tag);
        }
    }

    #[test]
    fn release_locales_are_the_twelve_in_picker_order() {
        let codes: Vec<&str> = RELEASE_LOCALES.iter().map(|l| l.code()).collect();
        assert_eq!(
            codes,
            [
                "en", "fr", "de", "es", "es-MX", "it", "pl", "pt-BR", "ru", "ko", "zh-Hans",
                "zh-Hant"
            ]
        );
    }

    #[test]
    fn manifest_matches_the_release_locales() {
        // RELEASE_LOCALES, not shipped(): the manifest describes what a release ships, and shipped()
        // adds a debug-only locale.
        #[derive(serde::Deserialize)]
        // `plurals` is checked by `plural_categories_match_the_manifest`; serde ignores it here.
        struct Row {
            code: String,
            tier: String,
        }
        let m: Vec<Row> = serde_json::from_str(include_str!("../../i18n/manifest.json")).unwrap();
        let got: Vec<&str> = m.iter().map(|r| r.code.as_str()).collect();
        let want: Vec<&str> = RELEASE_LOCALES.iter().map(|l| l.code()).collect();
        assert_eq!(got, want);
        for r in &m {
            let tier = match r.code.as_str() {
                "en" => "reference",
                "fr" => "maintained",
                _ => "best-effort",
            };
            assert_eq!(r.tier, tier, "{}", r.code);
        }
    }

    #[test]
    fn resolve_locale_matches_hyphenated_codes_exactly() {
        let sh = RELEASE_LOCALES;
        assert_eq!(resolve_locale("?lang=es-MX", None, sh), Locale::EsMx);
        assert_eq!(resolve_locale("?lang=zh-Hant", None, sh), Locale::ZhHant);
        for s in ["?lang=es-mx", "?lang=zh-hans", "?lang=zh", "?lang=pt"] {
            assert_eq!(resolve_locale(s, Some("de"), sh), Locale::De, "{s}");
        }
    }

    #[test]
    fn catalog_url_uses_the_code_as_file_stem() {
        assert_eq!(catalog_url(Locale::ZhHans), "/v2/app/i18n/zh-Hans.json");
        assert_eq!(
            bundle_catalog_url("/v2/sources/i18n", Locale::Fr),
            "/v2/sources/i18n/fr.json"
        );
        assert_eq!(
            bundle_catalog_url("/v2/overlay/i18n", Locale::PtBr),
            "/v2/overlay/i18n/pt-BR.json"
        );
    }

    #[test]
    fn every_obs_subset_catalog_parses_with_the_runtime_parser() {
        #[derive(serde::Deserialize)]
        struct Row {
            code: String,
        }
        let m: Vec<Row> = serde_json::from_str(include_str!("../../i18n/manifest.json")).unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../i18n-obs");
        for bundle in ["sources", "overlay"] {
            for r in &m {
                let path = root.join(bundle).join(format!("{}.json", r.code));
                let body = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("{} cannot be read: {e}", path.display()));
                let cat = Catalog::from_json(&body);
                assert!(
                    cat.is_ok(),
                    "obs/{bundle}/{}.json would be rejected at runtime: {:?}",
                    r.code,
                    cat.err()
                );
            }
        }
    }
}
