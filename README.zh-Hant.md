[English](README.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [Español (España)](README.es.md) · [Español (México)](README.es-MX.md) · [Italiano](README.it.md) · [Polski](README.pl.md) · [Português (Brasil)](README.pt-BR.md) · [Русский](README.ru.md) · [한국어](README.ko.md) · [简体中文](README.zh-Hans.md) · **繁體中文**

# Storm Codex

Storm Codex 會將你的《暴雪英霸》（Heroes of the Storm）重播整理成可瀏覽、可分析的對戰紀錄。你可以在地圖上重溫會戰、比較兩位玩家，或查看自己在不同英雄與戰場上的表現變化。桌面應用程式（Windows 與 macOS）會將重播與統計資料儲存在你的電腦本機，無須註冊 Storm Codex 帳號。

## 在 Windows 或 macOS 上執行

前往 [Storm Codex 下載頁面](https://matella.github.io/storm-codex/)下載最新安裝檔，或在有公開版本時從 [GitHub Releases](https://github.com/matella/storm-codex/releases) 取得 `StormCodex_<version>_x64-setup.exe`（Windows x64）或 `StormCodex_<version>_universal.dmg`（macOS 12+，Apple Silicon 與 Intel）。僅供維護者使用的草稿建置不會顯示給其他使用者。應用程式已內建 PostgreSQL 並會自動為你管理。

1. 啟動 Storm Codex。應用程式會自動尋找遊戲的預設重播資料夾，並匯入已結束對戰的 `.StormReplay` 檔案。
2. 如果你將重播存放在其他位置，請在 **管理 → 這台電腦** 中新增資料夾。如果應用程式尚未自動辨識你的帳號，請檢查 **我的身分**。
3. 開啟 **比賽** 即可瀏覽已匯入的對戰。讓應用程式保持執行，就能在每場對戰結束後自動匯入新重播。

對戰頁面提供 2D 重播、擊殺、地圖目標、傭兵營地佔領以及偵測到的會戰。你可以選取時間區間來檢視事件，但重播檔案只會提供整場對戰的總傷害與總治療量。

## 使用 Docker 自行架設

Docker Compose 架設方式請使用 [storm-codex-suite](https://github.com/matella/storm-codex-suite)。伺服器設定、OBS 來源與桌面版發佈說明請參閱[維運指南](docs/spec/09-operations.md)。桌面版重播監視器僅會匯入**已結束**的對戰，不提供進行中對戰的即時串流資料。

## 原始碼與文件

- [`storm-replay`](crates/storm-replay) 使用從 [Blizzard heroprotocol](https://github.com/Blizzard/heroprotocol) 產生的協定表來解碼 `.StormReplay` 檔案。
- [`storm-stats`](crates/storm-stats) 會將解碼後的事件轉換為對戰統計資料。
- [`storm-codex-server`](crates/storm-codex-server) 使用 Axum 與 PostgreSQL 提供重播匯入與 API 服務。
- [`web-rs`](web-rs) 包含 Leptos 網頁應用程式與 OBS 來源；[`desktop`](desktop) 包含 Tauri 桌面殼層（Windows 與 macOS）與安裝程式設定。

請從[技術文件](docs/spec/README.md)、[開發流程](docs/spec/10-developpement.md)或[單機版驗收清單](docs/standalone-acceptance.md)開始閱讀，並可在[專案狀態](docs/STATUS.md)查看進行中的項目。

## 協助與貢獻

回報錯誤與安裝問題請參閱[支援說明](SUPPORT.md)，提交變更請參閱[貢獻指南](CONTRIBUTING.md)，私下通報安全漏洞請參閱[安全性政策](SECURITY.md)。Storm Codex 採用 [MIT 授權條款](LICENSE)。如果 Storm Codex 對你有幫助，歡迎在 [Buy Me a Coffee](https://buymeacoffee.com/matella) 上支持本專案。

## 致謝

Storm Codex 是受到 [@ebshimizu](https://github.com/ebshimizu) 的 [Stats of the Storm](https://github.com/ebshimizu/stats-of-the-storm) 與 [hots-parser](https://github.com/ebshimizu/hots-parser) 啟發、以 Rust 重新撰寫的專案。Heroes of the Storm 為 Blizzard Entertainment, Inc. 的商標。本專案與暴雪娛樂無關聯。
