[English](README.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · **Español (España)** · [Español (México)](README.es-MX.md) · [Italiano](README.it.md) · [Polski](README.pl.md) · [Português (Brasil)](README.pt-BR.md) · [Русский](README.ru.md) · [한국어](README.ko.md) · [简体中文](README.zh-Hans.md) · [繁體中文](README.zh-Hant.md)

# Storm Codex

Storm Codex convierte tus repeticiones de Heroes of the Storm en un historial de partidas que puedes explorar y analizar. Revisa una pelea sobre el mapa, compara a dos jugadores o descubre cómo cambian tus resultados según el héroe y el campo de batalla. La aplicación de escritorio (Windows y macOS) guarda tus repeticiones y estadísticas en tu ordenador, sin necesidad de una cuenta de Storm Codex.

## Ejecutar en Windows o macOS

Descarga el instalador más reciente desde la [página de descarga de Storm Codex](https://matella.github.io/storm-codex/), o consigue `StormCodex_<version>_x64-setup.exe` (Windows x64) o `StormCodex_<version>_universal.dmg` (macOS 12+, Apple Silicon e Intel) en [GitHub Releases](https://github.com/matella/storm-codex/releases) cuando haya una compilación pública disponible. Los borradores internos de los mantenedores no aparecen allí para otros usuarios. La aplicación incluye PostgreSQL y lo gestiona por ti.

1. Inicia Storm Codex. Buscará las carpetas estándar de repeticiones del juego e importará los archivos `.StormReplay` de las partidas terminadas.
2. Si guardas tus repeticiones en otra ubicación, añade la carpeta en **Administración → Este PC**. Comprueba **Mi identidad** si la aplicación no ha detectado tu cuenta.
3. Abre **Partidas** para explorar las partidas importadas. Deja la aplicación abierta para recoger las nuevas repeticiones al terminar cada partida.

La página de cada partida incluye una repetición 2D, derribos, objetivos, capturas de campamentos y combates detectados. Puedes seleccionar un intervalo de tiempo para revisar eventos, pero las repeticiones solo ofrecen los totales de daño y curación de la partida completa.

## Autoalojamiento con Docker

Usa [storm-codex-suite](https://github.com/matella/storm-codex-suite) para la configuración con Docker Compose. Consulta la [guía de operaciones](docs/spec/09-operations.md) para la configuración del servidor, las fuentes de OBS y las instrucciones de publicación de la app de escritorio. El observador de escritorio importa partidas **terminadas**; no ofrece un flujo en directo de una partida en curso.

## Código fuente y documentación

- [`storm-replay`](crates/storm-replay) decodifica archivos `.StormReplay` mediante tablas generadas a partir de [heroprotocol de Blizzard](https://github.com/Blizzard/heroprotocol).
- [`storm-stats`](crates/storm-stats) transforma los eventos decodificados en estadísticas de partida.
- [`storm-codex-server`](crates/storm-codex-server) proporciona la importación de repeticiones y la API con Axum y PostgreSQL.
- [`web-rs`](web-rs) contiene la aplicación web en Leptos y las fuentes de OBS. [`desktop`](desktop) contiene el entorno de escritorio en Tauri (Windows y macOS) y la configuración de los instaladores.

Empieza por la [documentación técnica](docs/spec/README.md), el [flujo de desarrollo](docs/spec/10-developpement.md) o la [lista de verificación de la app independiente](docs/standalone-acceptance.md). Consulta el [estado del proyecto](docs/STATUS.md) para ver el trabajo en curso.

## Ayuda y contribuciones

Consulta [Soporte](SUPPORT.md) para errores y dudas de instalación, [Contribuir](CONTRIBUTING.md) para enviar cambios y la [política de seguridad](SECURITY.md) para informar vulnerabilidades de forma privada. Storm Codex se distribuye bajo la [licencia MIT](LICENSE). Si Storm Codex te resulta útil, puedes apoyar el proyecto en [Buy Me a Coffee](https://buymeacoffee.com/matella).

## Créditos

Storm Codex es una reescritura en Rust inspirada en [Stats of the Storm](https://github.com/ebshimizu/stats-of-the-storm) y [hots-parser](https://github.com/ebshimizu/hots-parser) de [@ebshimizu](https://github.com/ebshimizu). Heroes of the Storm es una marca registrada de Blizzard Entertainment, Inc. Este proyecto no está afiliado a Blizzard.
