**English** · [Français](README.fr.md) · [Deutsch](README.de.md) · [Español (España)](README.es.md) · [Español (México)](README.es-MX.md) · [Italiano](README.it.md) · [Polski](README.pl.md) · [Português (Brasil)](README.pt-BR.md) · [Русский](README.ru.md) · [한국어](README.ko.md) · [简体中文](README.zh-Hans.md) · [繁體中文](README.zh-Hant.md)

# Storm Codex

Storm Codex turns your Heroes of the Storm replays into a match history you can browse and analyze. Review a fight on the map, compare two players, or see how your results vary by hero and battleground. The desktop app (Windows & macOS) stores your replays and stats on your computer, with no Storm Codex account required.

## Run it on Windows or macOS

Download the latest installer from the [Storm Codex download page](https://matella.github.io/storm-codex/), or grab `StormCodex_<version>_x64-setup.exe` (Windows x64) or `StormCodex_<version>_universal.dmg` (macOS 12+, Apple Silicon & Intel) from [GitHub Releases](https://github.com/matella/storm-codex/releases) when a public build is available. Maintainer-only draft builds do not appear there for other users. The app bundles PostgreSQL and manages it for you.

1. Launch Storm Codex. It looks for the game's standard replay folders and imports completed `.StormReplay` files.
2. If you keep replays somewhere else, add the folder under **Admin → This PC**. Check **My identity** if the app hasn't picked up your account.
3. Open **Matches** to browse the imported games. Leave the app running to pick up new replays after each game.

The match page includes a 2D replay, takedowns, objectives, camp captures, and detected fights. You can select a time range to review events, but replays only provide damage and healing totals for the whole match.

## Self-host with Docker

Use [storm-codex-suite](https://github.com/matella/storm-codex-suite) for the Docker Compose setup. See the [operations guide](docs/spec/09-operations.md) for server configuration, OBS sources, and desktop release instructions. The desktop replay watcher imports **completed** games; it does not provide an in-progress game feed.

## Source and documentation

- [`storm-replay`](crates/storm-replay) decodes `.StormReplay` files using tables generated from [Blizzard's heroprotocol](https://github.com/Blizzard/heroprotocol).
- [`storm-stats`](crates/storm-stats) turns decoded events into match stats.
- [`storm-codex-server`](crates/storm-codex-server) provides replay ingestion and the API using Axum and PostgreSQL.
- [`web-rs`](web-rs) contains the Leptos web app and OBS sources. [`desktop`](desktop) contains the Tauri desktop shell (Windows & macOS) and installer configuration.

Start with the [technical documentation](docs/spec/README.md), [development workflow](docs/spec/10-developpement.md), or [standalone acceptance checklist](docs/standalone-acceptance.md). See [project status](docs/STATUS.md) for work in progress.

## Help and contributing

See [Support](SUPPORT.md) for bugs and setup questions, [Contributing](CONTRIBUTING.md) for changes, and the [security policy](SECURITY.md) to report vulnerabilities privately. Storm Codex is [MIT-licensed](LICENSE). If you find Storm Codex useful, you can support the project on [Buy Me a Coffee](https://buymeacoffee.com/matella).

## Credits

Storm Codex is a Rust rewrite inspired by [Stats of the Storm](https://github.com/ebshimizu/stats-of-the-storm) and [hots-parser](https://github.com/ebshimizu/hots-parser) by [@ebshimizu](https://github.com/ebshimizu). Heroes of the Storm is a trademark of Blizzard Entertainment, Inc. This project is not affiliated with Blizzard.
