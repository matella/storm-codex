[English](README.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [Español (España)](README.es.md) · [Español (México)](README.es-MX.md) · [Italiano](README.it.md) · **Polski** · [Português (Brasil)](README.pt-BR.md) · [Русский](README.ru.md) · [한국어](README.ko.md) · [简体中文](README.zh-Hans.md) · [繁體中文](README.zh-Hant.md)

# Storm Codex

Storm Codex zamienia Twoje powtórki z Heroes of the Storm w historię meczów, którą możesz przeglądać i analizować. Obejrzyj ponownie walkę na mapie, porównaj dwóch graczy lub sprawdź, jak Twoje wyniki zmieniają się w zależności od bohatera i pola bitwy. Aplikacja desktopowa (Windows i macOS) przechowuje powtórki i statystyki lokalnie na Twoim komputerze — bez potrzeby zakładania konta Storm Codex.

## Uruchamianie w systemie Windows lub macOS

Pobierz najnowszy instalator ze [strony pobierania Storm Codex](https://matella.github.io/storm-codex/) albo pobierz `StormCodex_<version>_x64-setup.exe` (Windows x64) lub `StormCodex_<version>_universal.dmg` (macOS 12+, Apple Silicon i Intel) z [GitHub Releases](https://github.com/matella/storm-codex/releases), gdy dostępna jest wersja publiczna. Wersje robocze dla opiekunów projektu nie są tam widoczne dla pozostałych użytkowników. Aplikacja zawiera wbudowany serwer PostgreSQL i zarządza nim automatycznie.

1. Uruchom Storm Codex. Aplikacja wyszuka standardowe foldery powtórek gry i zaimportuje ukończone pliki `.StormReplay`.
2. Jeśli trzymasz powtórki w innym miejscu, dodaj folder w **Administracja → Ten komputer**. Sprawdź sekcję **Moja tożsamość**, jeśli aplikacja nie rozpoznała Twojego konta.
3. Otwórz **Mecze**, aby przeglądać zaimportowane gry. Zostaw aplikację uruchomioną, aby automatycznie pobierała nowe powtórki po każdym meczu.

Strona meczu zawiera powtórkę 2D, eliminacje, cele mapy, przejęcia obozów i wykryte walki drużynowe. Możesz zaznaczyć przedział czasu, aby przejrzeć zdarzenia, jednak powtórki zawierają sumy obrażeń i leczenia wyłącznie dla całego meczu.

## Samodzielny hosting z Dockerem

Użyj [storm-codex-suite](https://github.com/matella/storm-codex-suite) do konfiguracji Docker Compose. Zobacz [przewodnik operacyjny](docs/spec/09-operations.md), aby poznać konfigurację serwera, źródła OBS i instrukcje wydawania aplikacji desktopowej. Monitor powtórek w aplikacji desktopowej importuje **ukończone** mecze; nie zapewnia podglądu trwającej rozgrywki na żywo.

## Kod źródłowy i dokumentacja

- [`storm-replay`](crates/storm-replay) dekoduje pliki `.StormReplay` na podstawie tabel wygenerowanych z [heroprotocol firmy Blizzard](https://github.com/Blizzard/heroprotocol).
- [`storm-stats`](crates/storm-stats) przetwarza zdekodowane zdarzenia w statystyki meczowe.
- [`storm-codex-server`](crates/storm-codex-server) odpowiada za import powtórek oraz API w oparciu o Axum i PostgreSQL.
- [`web-rs`](web-rs) zawiera aplikację webową w Leptos oraz źródła OBS. [`desktop`](desktop) zawiera powłokę desktopową Tauri (Windows i macOS) oraz konfigurację instalatorów.

Zacznij od [dokumentacji technicznej](docs/spec/README.md), [procesu rozwoju](docs/spec/10-developpement.md) lub [listy kontrolnej aplikacji samodzielnej](docs/standalone-acceptance.md). Sprawdź [status projektu](docs/STATUS.md), aby zobaczyć bieżące prace.

## Pomoc i współtworzenie

Zobacz [Wsparcie](SUPPORT.md) w sprawach błędów i konfiguracji, [Współtworzenie](CONTRIBUTING.md) dla zmian w kodzie oraz [politykę bezpieczeństwa](SECURITY.md), aby prywatnie zgłaszać podatności. Storm Codex jest udostępniany na [licencji MIT](LICENSE). Jeśli Storm Codex jest dla Ciebie przydatny, możesz wesprzeć projekt na [Buy Me a Coffee](https://buymeacoffee.com/matella).

## Podziękowania

Storm Codex to przepisanie w języku Rust inspirowane projektami [Stats of the Storm](https://github.com/ebshimizu/stats-of-the-storm) i [hots-parser](https://github.com/ebshimizu/hots-parser) autorstwa [@ebshimizu](https://github.com/ebshimizu). Heroes of the Storm jest znakiem towarowym Blizzard Entertainment, Inc. Ten projekt nie jest powiązany z firmą Blizzard.
