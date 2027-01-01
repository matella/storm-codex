//! Saved UI locale for pre-WebView desktop shell chrome (`loading.html` and system tray items).

use std::path::Path;

/// Marker file inside the desktop data root storing the active UI locale code.
pub const UI_LOCALE_FILE: &str = "ui-locale";

/// Localized strings for the native system tray menu and startup splash window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellStrings {
    pub open: &'static str,
    pub open_companion: &'static str,
    pub restart_update: &'static str,
    pub quit: &'static str,
    #[allow(dead_code)] // kept in lockstep with `desktop/ui/loading.js` and tested here
    pub starting: &'static str,
}

/// Normalizes a locale code to one of the 12 shipped release locale codes (exact match after trim).
pub fn normalize_locale(code: &str) -> Option<&'static str> {
    match code.trim() {
        "en" => Some("en"),
        "fr" => Some("fr"),
        "de" => Some("de"),
        "es" => Some("es"),
        "es-MX" => Some("es-MX"),
        "it" => Some("it"),
        "pl" => Some("pl"),
        "pt-BR" => Some("pt-BR"),
        "ru" => Some("ru"),
        "ko" => Some("ko"),
        "zh-Hans" => Some("zh-Hans"),
        "zh-Hant" => Some("zh-Hant"),
        _ => None,
    }
}

/// Returns the localized shell strings for `code`, falling back to English.
pub fn strings(code: &str) -> ShellStrings {
    match normalize_locale(code).unwrap_or("en") {
        "fr" => ShellStrings {
            open: "Ouvrir Storm Codex",
            open_companion: "Ouvrir Compagnon",
            restart_update: "Redémarrer pour mettre à jour",
            quit: "Quitter",
            starting: "Démarrage de la base de données et du serveur…",
        },
        "de" => ShellStrings {
            open: "Storm Codex öffnen",
            open_companion: "Begleiter öffnen",
            restart_update: "Zum Aktualisieren neu starten",
            quit: "Beenden",
            starting: "Datenbank und Server werden gestartet…",
        },
        "es" => ShellStrings {
            open: "Abrir Storm Codex",
            open_companion: "Abrir Compañero",
            restart_update: "Reiniciar para actualizar",
            quit: "Salir",
            starting: "Iniciando la base de datos y el servidor…",
        },
        "es-MX" => ShellStrings {
            open: "Abrir Storm Codex",
            open_companion: "Abrir Compañero",
            restart_update: "Reiniciar para actualizar",
            quit: "Salir",
            starting: "Iniciando la base de datos y el servidor…",
        },
        "it" => ShellStrings {
            open: "Apri Storm Codex",
            open_companion: "Apri Compagno",
            restart_update: "Riavvia per aggiornare",
            quit: "Esci",
            starting: "Avvio del database e del server…",
        },
        "pl" => ShellStrings {
            open: "Otwórz Storm Codex",
            open_companion: "Otwórz Towarzysz",
            restart_update: "Uruchom ponownie, aby zaktualizować",
            quit: "Zakończ",
            starting: "Uruchamianie bazy danych i serwera…",
        },
        "pt-BR" => ShellStrings {
            open: "Abrir Storm Codex",
            open_companion: "Abrir Companheiro",
            restart_update: "Reiniciar para atualizar",
            quit: "Sair",
            starting: "Iniciando o banco de dados e o servidor…",
        },
        "ru" => ShellStrings {
            open: "Открыть Storm Codex",
            open_companion: "Открыть Компаньон",
            restart_update: "Перезапустить для обновления",
            quit: "Выход",
            starting: "Запуск базы данных и сервера…",
        },
        "ko" => ShellStrings {
            open: "Storm Codex 열기",
            open_companion: "컴패니언 열기",
            restart_update: "업데이트를 위해 다시 시작",
            quit: "종료",
            starting: "데이터베이스와 서버를 시작하는 중…",
        },
        "zh-Hans" => ShellStrings {
            open: "打开 Storm Codex",
            open_companion: "打开助手",
            restart_update: "重启以更新",
            quit: "退出",
            starting: "正在启动数据库和服务器…",
        },
        "zh-Hant" => ShellStrings {
            open: "開啟 Storm Codex",
            open_companion: "開啟助手",
            restart_update: "重新啟動以更新",
            quit: "結束",
            starting: "正在啟動資料庫與伺服器…",
        },
        _ => ShellStrings {
            open: "Open Storm Codex",
            open_companion: "Open Companion",
            restart_update: "Restart to update",
            quit: "Quit",
            starting: "Starting the database and the server…",
        },
    }
}

/// Reads the saved UI locale code from `data_root/ui-locale`, defaulting to `"en"`.
pub fn read_saved_locale(data_root: &Path) -> &'static str {
    std::fs::read_to_string(data_root.join(UI_LOCALE_FILE))
        .ok()
        .and_then(|s| normalize_locale(&s))
        .unwrap_or("en")
}

/// Validates and persists the UI locale code to `data_root/ui-locale`.
pub fn write_saved_locale(data_root: &Path, code: &str) -> Result<&'static str, String> {
    let canonical =
        normalize_locale(code).ok_or_else(|| format!("unsupported locale: {}", code.trim()))?;
    std::fs::create_dir_all(data_root).map_err(|e| format!("{}: {e}", data_root.display()))?;
    let path = data_root.join(UI_LOCALE_FILE);
    std::fs::write(&path, canonical.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(canonical)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const ALL_LOCALES: &[&str] = &[
        "en", "fr", "de", "es", "es-MX", "it", "pl", "pt-BR", "ru", "ko", "zh-Hans", "zh-Hant",
    ];

    #[test]
    fn supports_all_twelve_release_locales() {
        for &code in ALL_LOCALES {
            assert_eq!(normalize_locale(code), Some(code));
            let s = strings(code);
            assert!(!s.open.is_empty(), "{code}");
            assert!(!s.open_companion.is_empty(), "{code}");
            assert!(!s.restart_update.is_empty(), "{code}");
            assert!(!s.quit.is_empty(), "{code}");
            assert!(!s.starting.is_empty(), "{code}");
        }
        assert_eq!(normalize_locale("  fr  "), Some("fr"));
        assert_eq!(normalize_locale("unknown"), None);
        assert_eq!(normalize_locale("EN"), None);
        assert_eq!(strings("unknown"), strings("en"));
    }

    #[test]
    fn reads_and_writes_saved_locale() {
        let tmp = tempfile::tempdir().expect("tempdir");
        assert_eq!(read_saved_locale(tmp.path()), "en");
        assert_eq!(write_saved_locale(tmp.path(), "fr"), Ok("fr"));
        assert_eq!(read_saved_locale(tmp.path()), "fr");
        assert_eq!(write_saved_locale(tmp.path(), "zh-Hant"), Ok("zh-Hant"));
        assert_eq!(read_saved_locale(tmp.path()), "zh-Hant");
        assert!(write_saved_locale(tmp.path(), "xx-YY").is_err());
        assert_eq!(read_saved_locale(tmp.path()), "zh-Hant");
        std::fs::write(tmp.path().join(UI_LOCALE_FILE), "garbage").expect("write");
        assert_eq!(read_saved_locale(tmp.path()), "en");
    }

    #[test]
    fn loading_ui_matches_all_release_locales_and_csp() {
        let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
        let js = std::fs::read_to_string(ui_dir.join("loading.js")).expect("read loading.js");
        let mut matched = 0usize;
        for line in js.lines().map(str::trim) {
            let Some((raw_key, raw_val)) = line.split_once(": [") else {
                continue;
            };
            let key = raw_key.trim_matches('"');
            assert_eq!(
                normalize_locale(key),
                Some(key),
                "unexpected locale key in loading.js: {key}"
            );
            let inner = raw_val
                .trim_end_matches(',')
                .strip_suffix(']')
                .expect("closing bracket");
            let (tag, msg) = inner.split_once(", ").expect("tuple");
            assert_eq!(tag.trim_matches('"'), key, "lang tag mismatch for {key}");
            assert_eq!(
                msg.trim_matches('"'),
                strings(key).starting,
                "starting string drift for {key}"
            );
            matched += 1;
        }
        assert_eq!(matched, ALL_LOCALES.len(), "loading.js locale count");

        let html = std::fs::read_to_string(ui_dir.join("loading.html")).expect("read loading.html");
        assert!(html.contains(r#"role="status""#));
        assert!(html.contains(r#"aria-live="polite""#));
        assert!(html.contains(r#"<script src="loading.js"></script>"#));
        assert_eq!(html.matches("<script").count(), 1, "no inline scripts");
    }
}
