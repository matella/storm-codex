[English](README.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [Español (España)](README.es.md) · [Español (México)](README.es-MX.md) · **Italiano** · [Polski](README.pl.md) · [Português (Brasil)](README.pt-BR.md) · [Русский](README.ru.md) · [한국어](README.ko.md) · [简体中文](README.zh-Hans.md) · [繁體中文](README.zh-Hant.md)

# Storm Codex

Storm Codex trasforma i tuoi replay di Heroes of the Storm in una cronologia di partite che puoi esplorare e analizzare. Rivedi uno scontro sulla mappa, confronta due giocatori o scopri come cambiano i tuoi risultati per eroe e campo di battaglia. L’app desktop (Windows e macOS) conserva i replay e le statistiche sul tuo computer, senza bisogno di un account Storm Codex.

## Esecuzione su Windows o macOS

Scarica l’ultimo programma di installazione dalla [pagina di download di Storm Codex](https://matella.github.io/storm-codex/), oppure scarica `StormCodex_<version>_x64-setup.exe` (Windows x64) o `StormCodex_<version>_universal.dmg` (macOS 12+, Apple Silicon e Intel) da [GitHub Releases](https://github.com/matella/storm-codex/releases) quando è disponibile una versione pubblica. Le bozze riservate ai manutentori non sono visibili lì agli altri utenti. L’app include PostgreSQL e lo gestisce automaticamente per te.

1. Avvia Storm Codex. L’app cerca le cartelle standard dei replay del gioco e importa i file `.StormReplay` delle partite concluse.
2. Se conservi i replay altrove, aggiungi la cartella in **Amministrazione → Questo PC**. Controlla **La mia identità** se l’app non ha riconosciuto il tuo account.
3. Apri **Partite** per consultare le partite importate. Lascia l’app aperta per importare automaticamente i nuovi replay al termine di ogni partita.

La pagina della partita include un replay 2D, eliminazioni, obiettivi, catture dei campi e scontri rilevati. Puoi selezionare un intervallo di tempo per esaminare gli eventi, ma i replay forniscono i totali di danni e cure solo per l’intera partita.

## Self-hosting con Docker

Usa [storm-codex-suite](https://github.com/matella/storm-codex-suite) per la configurazione Docker Compose. Consulta la [guida operativa](docs/spec/09-operations.md) per la configurazione del server, le sorgenti OBS e le istruzioni di rilascio desktop. Il monitoraggio desktop importa le partite **concluse**; non fornisce un feed in tempo reale delle partite in corso.

## Codice sorgente e documentazione

- [`storm-replay`](crates/storm-replay) decodifica i file `.StormReplay` usando tabelle generate da [heroprotocol di Blizzard](https://github.com/Blizzard/heroprotocol).
- [`storm-stats`](crates/storm-stats) trasforma gli eventi decodificati in statistiche di partita.
- [`storm-codex-server`](crates/storm-codex-server) gestisce l’importazione dei replay e l’API con Axum e PostgreSQL.
- [`web-rs`](web-rs) contiene l’app web Leptos e le sorgenti OBS. [`desktop`](desktop) contiene l’app desktop Tauri (Windows e macOS) e la configurazione dei pacchetti di installazione.

Inizia dalla [documentazione tecnica](docs/spec/README.md), dal [flusso di sviluppo](docs/spec/10-developpement.md) o dalla [checklist di accettazione standalone](docs/standalone-acceptance.md). Consulta lo [stato del progetto](docs/STATUS.md) per le attività in corso.

## Supporto e contributi

Consulta [Supporto](SUPPORT.md) per bug e domande sulla configurazione, [Contribuire](CONTRIBUTING.md) per proporre modifiche e l’[informativa sulla sicurezza](SECURITY.md) per segnalare vulnerabilità in privato. Storm Codex è distribuito con [licenza MIT](LICENSE). Se trovi utile Storm Codex, puoi sostenere il progetto su [Buy Me a Coffee](https://buymeacoffee.com/matella).

## Ringraziamenti

Storm Codex è una riscrittura in Rust ispirata a [Stats of the Storm](https://github.com/ebshimizu/stats-of-the-storm) e [hots-parser](https://github.com/ebshimizu/hots-parser) di [@ebshimizu](https://github.com/ebshimizu). Heroes of the Storm è un marchio di Blizzard Entertainment, Inc. Questo progetto non è affiliato a Blizzard.
