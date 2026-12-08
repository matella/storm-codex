[English](README.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [Español (España)](README.es.md) · [Español (México)](README.es-MX.md) · [Italiano](README.it.md) · [Polski](README.pl.md) · **Português (Brasil)** · [Русский](README.ru.md) · [한국어](README.ko.md) · [简体中文](README.zh-Hans.md) · [繁體中文](README.zh-Hant.md)

# Storm Codex

O Storm Codex transforma seus replays de Heroes of the Storm em um histórico de partidas que você pode explorar e analisar. Reveja uma luta no mapa, compare dois jogadores ou veja como seus resultados variam por herói e campo de batalha. O aplicativo de desktop (Windows e macOS) armazena seus replays e estatísticas no seu computador, sem exigir uma conta no Storm Codex.

## Executar no Windows ou macOS

Baixe o instalador mais recente na [página de download do Storm Codex](https://matella.github.io/storm-codex/), ou obtenha `StormCodex_<version>_x64-setup.exe` (Windows x64) ou `StormCodex_<version>_universal.dmg` (macOS 12+, Apple Silicon e Intel) em [GitHub Releases](https://github.com/matella/storm-codex/releases) quando houver uma versão pública disponível. Rascunhos internos dos mantenedores não aparecem ali para outros usuários. O aplicativo inclui o PostgreSQL e o gerencia para você.

1. Abra o Storm Codex. Ele procura as pastas padrão de replays do jogo e importa os arquivos `.StormReplay` de partidas concluídas.
2. Se você guarda replays em outro local, adicione a pasta em **Administração → Este PC**. Verifique **Minha identidade** se o aplicativo não reconheceu sua conta automaticamente.
3. Abra **Partidas** para navegar pelos jogos importados. Deixe o aplicativo aberto para importar novos replays após cada partida.

A página da partida inclui um replay 2D, abates, objetivos, capturas de acampamentos e lutas detectadas. Você pode selecionar um intervalo de tempo para revisar eventos, mas os replays só fornecem os totais de dano e cura da partida inteira.

## Auto-hospedagem com Docker

Use [storm-codex-suite](https://github.com/matella/storm-codex-suite) para a configuração com Docker Compose. Consulte o [guia de operações](docs/spec/09-operations.md) para configuração do servidor, fontes do OBS e instruções de lançamento do aplicativo desktop. O monitor de replays do desktop importa partidas **concluídas**; ele não fornece feed em tempo real de jogos em andamento.

## Código-fonte e documentação

- [`storm-replay`](crates/storm-replay) decodifica arquivos `.StormReplay` usando tabelas geradas a partir do [heroprotocol da Blizzard](https://github.com/Blizzard/heroprotocol).
- [`storm-stats`](crates/storm-stats) transforma os eventos decodificados em estatísticas de partida.
- [`storm-codex-server`](crates/storm-codex-server) fornece a importação de replays e a API usando Axum e PostgreSQL.
- [`web-rs`](web-rs) contém o aplicativo web em Leptos e as fontes do OBS. [`desktop`](desktop) contém o aplicativo desktop em Tauri (Windows e macOS) e a configuração dos instaladores.

Comece pela [documentação técnica](docs/spec/README.md), pelo [fluxo de desenvolvimento](docs/spec/10-developpement.md) ou pela [lista de verificação do app standalone](docs/standalone-acceptance.md). Veja o [status do projeto](docs/STATUS.md) para acompanhar o trabalho em andamento.

## Ajuda e contribuições

Consulte [Suporte](SUPPORT.md) para relatar bugs e tirar dúvidas de configuração, [Contribuir](CONTRIBUTING.md) para enviar alterações e a [política de segurança](SECURITY.md) para reportar vulnerabilidades de forma privada. O Storm Codex é distribuído sob a [licença MIT](LICENSE). Se o Storm Codex for útil para você, você pode apoiar o projeto no [Buy Me a Coffee](https://buymeacoffee.com/matella).

## Créditos

O Storm Codex é uma reescrita em Rust inspirada no [Stats of the Storm](https://github.com/ebshimizu/stats-of-the-storm) e no [hots-parser](https://github.com/ebshimizu/hots-parser) de [@ebshimizu](https://github.com/ebshimizu). Heroes of the Storm é uma marca registrada da Blizzard Entertainment, Inc. Este projeto não é afiliado à Blizzard.
