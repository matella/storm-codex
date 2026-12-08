[English](README.md) · [Français](README.fr.md) · **Deutsch** · [Español (España)](README.es.md) · [Español (México)](README.es-MX.md) · [Italiano](README.it.md) · [Polski](README.pl.md) · [Português (Brasil)](README.pt-BR.md) · [Русский](README.ru.md) · [한국어](README.ko.md) · [简体中文](README.zh-Hans.md) · [繁體中文](README.zh-Hant.md)

# Storm Codex

Storm Codex verwandelt deine „Heroes of the Storm“-Replays in eine durchsuchbare und analysierbare Spielhistorie. Sieh dir Teamkämpfe auf der Karte noch einmal an, vergleiche zwei Spieler oder finde heraus, wie sich deine Ergebnisse je nach Held und Schlachtfeld entwickeln. Die Desktop-App (Windows & macOS) speichert deine Replays und Statistiken lokal auf deinem Computer – ganz ohne Storm-Codex-Konto.

## Unter Windows oder macOS ausführen

Lade das neueste Installationsprogramm von der [Storm-Codex-Downloadseite](https://matella.github.io/storm-codex/) herunter oder hole dir `StormCodex_<version>_x64-setup.exe` (Windows x64) bzw. `StormCodex_<version>_universal.dmg` (macOS 12+, Apple Silicon & Intel) über [GitHub Releases](https://github.com/matella/storm-codex/releases), sobald ein öffentlicher Build verfügbar ist. Entwurfs-Builds für Maintainer werden dort für andere Benutzer nicht angezeigt. Die App bringt PostgreSQL mit und verwaltet es automatisch für dich.

1. Starte Storm Codex. Die App sucht nach den Standard-Replay-Ordnern des Spiels und importiert abgeschlossene `.StormReplay`-Dateien.
2. Wenn du deine Replays an einem anderen Ort speicherst, füge den Ordner unter **Verwaltung → Dieser PC** hinzu. Prüfe **Meine Identität**, falls die App dein Konto nicht automatisch erkannt hat.
3. Öffne **Spiele**, um die importierten Partien durchzusehen. Lasse die App im Hintergrund laufen, damit neue Replays nach jedem Spiel automatisch übernommen werden.

Die Spielseite bietet ein 2D-Replay, Takedowns, Kartenziele, Söldnerlager-Eroberungen und erkannte Teamkämpfe. Du kannst einen Zeitbereich auswählen, um Ereignisse gezielt zu prüfen; Schadens- und Heilungssummen stehen in Replays jedoch nur für das gesamte Spiel zur Verfügung.

## Selbst-Hosting mit Docker

Nutze [storm-codex-suite](https://github.com/matella/storm-codex-suite) für die Docker-Compose-Einrichtung. Im [Betriebshandbuch](docs/spec/09-operations.md) findest du Hinweise zur Serverkonfiguration, zu OBS-Quellen und zur Desktop-Veröffentlichung. Der Desktop-Replay-Watcher importiert **abgeschlossene** Spiele; er stellt keinen Live-Feed für laufende Partien bereit.

## Quellcode und Dokumentation

- [`storm-replay`](crates/storm-replay) dekodiert `.StormReplay`-Dateien anhand von Tabellen, die aus [Blizzards heroprotocol](https://github.com/Blizzard/heroprotocol) erzeugt wurden.
- [`storm-stats`](crates/storm-stats) wandelt dekodierte Ereignisse in Spielstatistiken um.
- [`storm-codex-server`](crates/storm-codex-server) stellt den Replay-Import und die API auf Basis von Axum und PostgreSQL bereit.
- [`web-rs`](web-rs) enthält die Leptos-Webanwendung und die OBS-Quellen. [`desktop`](desktop) enthält die Tauri-Desktop-App (Windows & macOS) sowie die Installer-Konfiguration.

Beginne mit der [technischen Dokumentation](docs/spec/README.md), dem [Entwicklungs-Workflow](docs/spec/10-developpement.md) oder der [Abnahme-Checkliste für die Standalone-App](docs/standalone-acceptance.md). Den aktuellen Stand findest du im [Projektstatus](docs/STATUS.md).

## Hilfe und Mitwirkung

Weitere Informationen findest du unter [Support](SUPPORT.md) für Fehler und Einrichtungsfragen, in [Contributing](CONTRIBUTING.md) für Beiträge sowie in der [Sicherheitsrichtlinie](SECURITY.md) für die vertrauliche Meldung von Sicherheitslücken. Storm Codex steht unter der [MIT-Lizenz](LICENSE). Wenn dir Storm Codex gefällt, kannst du das Projekt auf [Buy Me a Coffee](https://buymeacoffee.com/matella) unterstützen.

## Danksagung

Storm Codex ist eine Rust-Neuimplementierung, inspiriert von [Stats of the Storm](https://github.com/ebshimizu/stats-of-the-storm) und [hots-parser](https://github.com/ebshimizu/hots-parser) von [@ebshimizu](https://github.com/ebshimizu). Heroes of the Storm ist eine Marke von Blizzard Entertainment, Inc. Dieses Projekt steht in keiner Verbindung zu Blizzard.
