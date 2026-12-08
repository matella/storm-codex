[English](README.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [Español (España)](README.es.md) · [Español (México)](README.es-MX.md) · [Italiano](README.it.md) · [Polski](README.pl.md) · [Português (Brasil)](README.pt-BR.md) · [Русский](README.ru.md) · [한국어](README.ko.md) · **简体中文** · [繁體中文](README.zh-Hant.md)

# Storm Codex

Storm Codex 将你的《风暴英雄》（Heroes of the Storm）录像整理为可浏览、可分析的比赛历史。你可以在地图上复盘团战、对比两位玩家，或查看自己在不同英雄与战场上的表现变化。桌面应用（Windows 与 macOS）将录像和统计数据保存在你的电脑本地，无需注册 Storm Codex 账号。

## 在 Windows 或 macOS 上运行

前往 [Storm Codex 下载页](https://matella.github.io/storm-codex/)下载最新安装包，或在有公开版本发布时从 [GitHub Releases](https://github.com/matella/storm-codex/releases) 获取 `StormCodex_<version>_x64-setup.exe`（Windows x64）或 `StormCodex_<version>_universal.dmg`（macOS 12+，Apple Silicon 与 Intel）。仅限维护者可见的草稿构建不会对其他用户显示。应用已内置 PostgreSQL 并会自动为你管理。

1. 启动 Storm Codex。应用会自动查找游戏的默认录像文件夹，并导入已结束对局的 `.StormReplay` 文件。
2. 如果你的录像存放在其他目录，请在 **管理 → 此电脑** 中添加文件夹。如果应用未自动识别你的账号，请检查 **我的身份**。
3. 打开 **比赛** 浏览已导入的对局。保持应用运行即可在每局结束后自动收录新录像。

比赛详情页包含 2D 录像回放、击杀、地图机制、雇佣兵营地占领以及检测到的团战。你可以选择时间区间来查看事件，但录像本身仅提供整场比赛的伤害与治疗总量。

## 使用 Docker 自托管

Docker Compose 部署请参考 [storm-codex-suite](https://github.com/matella/storm-codex-suite)。服务器配置、OBS 浏览器源与桌面端发布说明请参阅[运维指南](docs/spec/09-operations.md)。桌面端录像监视器仅导入**已结束**的对局，不提供进行中对局的实时数据流。

## 源代码与文档

- [`storm-replay`](crates/storm-replay) 使用从 [Blizzard heroprotocol](https://github.com/Blizzard/heroprotocol) 生成的协议表来解码 `.StormReplay` 文件。
- [`storm-stats`](crates/storm-stats) 将解码后的事件转换为比赛统计数据。
- [`storm-codex-server`](crates/storm-codex-server) 基于 Axum 与 PostgreSQL 提供录像入库与 API 服务。
- [`web-rs`](web-rs) 包含 Leptos Web 应用与 OBS 源；[`desktop`](desktop) 包含 Tauri 桌面外壳（Windows 与 macOS）及安装包配置。

你可以从[技术文档](docs/spec/README.md)、[开发流程](docs/spec/10-developpement.md)或[独立版验收清单](docs/standalone-acceptance.md)开始了解，并在[项目状态](docs/STATUS.md)中查看正在进行的工作。

## 帮助与贡献

提交问题或安装咨询请参阅[支持文档](SUPPORT.md)，提交代码改动请参阅[贡献指南](CONTRIBUTING.md)，私下报告安全漏洞请参阅[安全策略](SECURITY.md)。Storm Codex 采用 [MIT 许可证](LICENSE)开源。如果 Storm Codex 对你有帮助，欢迎在 [Buy Me a Coffee](https://buymeacoffee.com/matella) 上支持本项目。

## 致谢

Storm Codex 是受 [@ebshimizu](https://github.com/ebshimizu) 开发的 [Stats of the Storm](https://github.com/ebshimizu/stats-of-the-storm) 与 [hots-parser](https://github.com/ebshimizu/hots-parser) 启发而使用 Rust 重写的项目。Heroes of the Storm 是 Blizzard Entertainment, Inc. 的商标，本项目与暴雪娱乐无任何关联。
