//! UI locale codes ↔ dataset locale codes (the only mapping between them; spec 04-serveur, "Reference
//! data"). The UI speaks BCP 47-like codes (`fr`, `zh-Hant`); the HotsPatchNotes dataset names its
//! locale files with Blizzard's codes (`locales/frfr.json`, `locales/zhtw.json`).

/// (UI code, dataset code), in the UI picker order (`RELEASE_LOCALES` in `web-rs/core`), `en` first.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "used by the refresh and the label reads (i18n plan 3, Tasks 3-4)"
    )
)]
pub const LOCALES: [(&str, &str); 12] = [
    ("en", "enus"),
    ("fr", "frfr"),
    ("de", "dede"),
    ("es", "eses"),
    ("es-MX", "esmx"),
    ("it", "itit"),
    ("pl", "plpl"),
    ("pt-BR", "ptbr"),
    ("ru", "ruru"),
    ("ko", "kokr"),
    ("zh-Hans", "zhcn"),
    ("zh-Hant", "zhtw"),
];

/// The dataset locale every release carries (mandatory): the keys and the read-time fallback.
pub const ENUS: &str = "enus";

/// Dataset code of a UI locale code: exact, case-sensitive match (`EN` and `es-mx` give `None`).
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "used by the label reads (i18n plan 3, Task 4)")
)]
pub fn dataset_code(ui: &str) -> Option<&'static str> {
    LOCALES.iter().find(|(u, _)| *u == ui).map(|(_, d)| *d)
}

/// Path of a dataset locale file in the manifest and the tarball (`locales/<code>.json`).
pub fn locale_path(code: &str) -> String {
    format!("locales/{code}.json")
}

/// Release asset name of a locale file path (`locales/frfr.json` → `frfr.json`), `None` for any
/// other path.
pub(crate) fn locale_asset(path: &str) -> Option<&str> {
    path.strip_prefix("locales/")
        .filter(|name| name.ends_with(".json") && !name.contains('/'))
}
