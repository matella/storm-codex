[English](README.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [Español (España)](README.es.md) · **Español (México)** · [Italiano](README.it.md) · [Polski](README.pl.md) · [Português (Brasil)](README.pt-BR.md) · [Русский](README.ru.md) · [한국어](README.ko.md) · [简体中文](README.zh-Hans.md) · [繁體中文](README.zh-Hant.md)

# Storm Codex

Storm Codex convierte tus repeticiones de Heroes of the Storm en un historial de partidas que puedes explorar y analizar. Revisa una pelea en el mapa, compara a dos jugadores o mira cómo cambian tus resultados según el héroe y el campo de batalla. La aplicación de escritorio (Windows y macOS) guarda tus repeticiones y estadísticas en tu computadora, sin necesitar una cuenta de Storm Codex.

## Ejecutar en Windows o macOS

Descarga el instalador más reciente desde la [página de descarga de Storm Codex](https://matella.github.io/storm-codex/), u obtén `StormCodex_<version>_x64-setup.exe` (Windows x64) o `StormCodex_<version>_universal.dmg` (macOS 12+, Apple Silicon e Intel) en [GitHub Releases](https://github.com/matella/storm-codex/releases) cuando haya una versión pública disponible. Los borradores internos de los responsables del proyecto no aparecen allí para otros usuarios. La aplicación incluye PostgreSQL y lo administra por ti.

1. Abre Storm Codex. Buscará las carpetas estándar de repeticiones del juego e importará los archivos `.StormReplay` de partidas terminadas.
2. Si guardas tus repeticiones en otro lugar, agrega la carpeta en **Administración → Esta computadora**. Revisa **Mi identidad** si la aplicación no detectó tu cuenta.
3. Abre **Partidas** para revisar las partidas importadas. Deja la aplicación abierta para detectar nuevas repeticiones al terminar cada partida.

La página de cada partida incluye una repetición 2D, bajas, objetivos, capturas de campamentos y peleas detectadas. Puedes elegir un rango de tiempo para revisar los eventos, pero las repeticiones solo incluyen los totales de daño y curación de toda la partida.

## Autoalojamiento con Docker

Usa [storm-codex-suite](https://github.com/matella/storm-codex-suite) para la configuración con Docker Compose. Consulta la [guía de operaciones](docs/spec/09-operations.md) para configurar el servidor, las fuentes de OBS y la publicación de la app de escritorio. El monitor de escritorio importa partidas **terminadas**; no ofrece un flujo en vivo de partidas en curso.

## Código fuente y documentación

- [`storm-replay`](crates/storm-replay) decodifica archivos `.StormReplay` usando tablas generadas a partir de [heroprotocol de Blizzard](https://github.com/Blizzard/heroprotocol).
- [`storm-stats`](crates/storm-stats) convierte los eventos decodificados en estadísticas de partida.
- [`storm-codex-server`](crates/storm-codex-server) ofrece la importación de repeticiones y la API con Axum y PostgreSQL.
- [`web-rs`](web-rs) contiene la aplicación web en Leptos y las fuentes de OBS. [`desktop`](desktop) contiene la app de escritorio en Tauri (Windows y macOS) y la configuración de los instaladores.

Empieza con la [documentación técnica](docs/spec/README.md), el [flujo de desarrollo](docs/spec/10-developpement.md) o la [lista de verificación de la app independiente](docs/standalone-acceptance.md). Consulta el [estado del proyecto](docs/STATUS.md) para ver el trabajo en curso.

## Ayuda y contribuciones

Consulta [Soporte](SUPPORT.md) para errores y preguntas de instalación, [Contribuir](CONTRIBUTING.md) para enviar cambios y la [política de seguridad](SECURITY.md) para reportar vulnerabilidades en privado. Storm Codex tiene [licencia MIT](LICENSE). Si Storm Codex te resulta útil, puedes apoyar el proyecto en [Buy Me a Coffee](https://buymeacoffee.com/matella).

## Créditos

Storm Codex es una reescritura en Rust inspirada en [Stats of the Storm](https://github.com/ebshimizu/stats-of-the-storm) y [hots-parser](https://github.com/ebshimizu/hots-parser) de [@ebshimizu](https://github.com/ebshimizu). Heroes of the Storm es una marca registrada de Blizzard Entertainment, Inc. Este proyecto no está afiliado con Blizzard.
