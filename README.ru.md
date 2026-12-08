[English](README.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [Español (España)](README.es.md) · [Español (México)](README.es-MX.md) · [Italiano](README.it.md) · [Polski](README.pl.md) · [Português (Brasil)](README.pt-BR.md) · **Русский** · [한국어](README.ko.md) · [简体中文](README.zh-Hans.md) · [繁體中文](README.zh-Hant.md)

# Storm Codex

Storm Codex превращает ваши повторы Heroes of the Storm в историю матчей, которую удобно просматривать и анализировать. Разбирайте командные бои на карте, сравнивайте двух игроков и смотрите, как ваши результаты зависят от героя и поля боя. Настольное приложение (Windows и macOS) хранит повторы и статистику локально на вашем компьютере — учётная запись Storm Codex не требуется.

## Запуск на Windows или macOS

Скачайте последний установщик со [страницы загрузки Storm Codex](https://matella.github.io/storm-codex/) или возьмите `StormCodex_<version>_x64-setup.exe` (Windows x64) либо `StormCodex_<version>_universal.dmg` (macOS 12+, Apple Silicon и Intel) в [GitHub Releases](https://github.com/matella/storm-codex/releases), когда доступна публичная сборка. Черновые сборки для сопровождающих там не отображаются для остальных пользователей. Приложение включает встроенный PostgreSQL и управляет им само.

1. Запустите Storm Codex. Приложение найдёт стандартные папки с повторами игры и импортирует завершённые файлы `.StormReplay`.
2. Если вы храните повторы в другом месте, добавьте папку в разделе **Администрирование → Этот ПК**. Проверьте раздел **Моя личность**, если приложение не определило вашу учётную запись автоматически.
3. Откройте **Матчи**, чтобы просмотреть импортированные игры. Оставьте приложение запущенным, чтобы оно подхватывало новые повторы после каждого матча.

На странице матча доступны 2D-повтор, убийства, задачи карты, захваты лагерей наёмников и обнаруженные бои. Вы можете выбрать временной интервал для просмотра событий, однако итоговые показатели урона и исцеления в повторах хранятся только за весь матч целиком.

## Самостоятельный хостинг через Docker

Используйте [storm-codex-suite](https://github.com/matella/storm-codex-suite) для развёртывания через Docker Compose. Подробности о настройке сервера, источниках OBS и сборке релизов настольного приложения смотрите в [руководстве по эксплуатации](docs/spec/09-operations.md). Настольный наблюдатель импортирует **завершённые** матчи и не передаёт данные о текущей игре в реальном времени.

## Исходный код и документация

- [`storm-replay`](crates/storm-replay) декодирует файлы `.StormReplay` с помощью таблиц, сгенерированных из [Blizzard heroprotocol](https://github.com/Blizzard/heroprotocol).
- [`storm-stats`](crates/storm-stats) преобразует декодированные события в игровую статистику.
- [`storm-codex-server`](crates/storm-codex-server) обеспечивает загрузку повторов и API на базе Axum и PostgreSQL.
- [`web-rs`](web-rs) содержит веб-приложение на Leptos и источники OBS. [`desktop`](desktop) содержит настольную оболочку Tauri (Windows и macOS) и конфигурацию установщиков.

Начните с [технической документации](docs/spec/README.md), [руководства по разработке](docs/spec/10-developpement.md) или [чек-листа приёмки автономного приложения](docs/standalone-acceptance.md). Текущее состояние работ описано в [статусе проекта](docs/STATUS.md).

## Помощь и участие в разработке

Смотрите [Поддержку](SUPPORT.md) по вопросам ошибок и настройки, [Руководство для участников](CONTRIBUTING.md) для внесения изменений и [политику безопасности](SECURITY.md) для конфиденциального сообщения об уязвимостях. Storm Codex распространяется по [лицензии MIT](LICENSE). Если Storm Codex оказался для вас полезен, вы можете поддержать проект на [Buy Me a Coffee](https://buymeacoffee.com/matella).

## Благодарности

Storm Codex — это переосмысление на Rust, вдохновлённое проектами [Stats of the Storm](https://github.com/ebshimizu/stats-of-the-storm) и [hots-parser](https://github.com/ebshimizu/hots-parser) от [@ebshimizu](https://github.com/ebshimizu). Heroes of the Storm является товарным знаком Blizzard Entertainment, Inc. Этот проект не аффилирован с Blizzard.
