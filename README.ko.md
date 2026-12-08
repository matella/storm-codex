[English](README.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [Español (España)](README.es.md) · [Español (México)](README.es-MX.md) · [Italiano](README.it.md) · [Polski](README.pl.md) · [Português (Brasil)](README.pt-BR.md) · [Русский](README.ru.md) · **한국어** · [简体中文](README.zh-Hans.md) · [繁體中文](README.zh-Hant.md)

# Storm Codex

Storm Codex는 Heroes of the Storm 리플레이를 탐색하고 분석할 수 있는 전적 기록으로 바꿔 줍니다. 맵 위에서 교전을 다시 살펴보거나, 두 플레이어를 비교하고, 영웅과 전장별 성적 변화를 확인해 보세요. 데스크톱 앱(Windows 및 macOS)은 리플레이와 통계를 내 컴퓨터에 로컬로 저장하며, 별도의 Storm Codex 계정이 필요하지 않습니다.

## Windows 또는 macOS에서 실행하기

[Storm Codex 다운로드 페이지](https://matella.github.io/storm-codex/)에서 최신 설치 파일을 받거나, 공개 빌드가 배포된 경우 [GitHub Releases](https://github.com/matella/storm-codex/releases)에서 `StormCodex_<version>_x64-setup.exe`(Windows x64) 또는 `StormCodex_<version>_universal.dmg`(macOS 12+, Apple Silicon 및 Intel)를 내려받으세요. 관리자 전용 초안 빌드는 일반 사용자에게 표시되지 않습니다. 앱에 PostgreSQL이 함께 포함되어 자동으로 관리됩니다.

1. Storm Codex를 실행합니다. 게임의 기본 리플레이 폴더를 자동으로 찾아 완료된 `.StormReplay` 파일을 가져옵니다.
2. 리플레이를 다른 위치에 보관 중이라면 **관리 → 이 PC**에서 폴더를 추가하세요. 앱이 계정을 자동으로 인식하지 못한 경우 **내 정보**를 확인하세요.
3. **경기**를 열어 가져온 경기를 둘러보세요. 앱을 실행해 두면 매 경기가 끝날 때마다 새 리플레이를 자동으로 가져옵니다.

경기 상세 페이지에서는 2D 리플레이, 처치, 전장 목표, 용병 캠프 점령, 감지된 한타를 확인할 수 있습니다. 특정 시간 구간을 선택해 이벤트를 살펴볼 수 있지만, 피해량과 치유량 합계는 리플레이 구조상 경기 전체 기준으로만 제공됩니다.

## Docker로 셀프 호스팅

Docker Compose 설정은 [storm-codex-suite](https://github.com/matella/storm-codex-suite)를 사용하세요. 서버 구성, OBS 소스, 데스크톱 릴리스 안내 사항은 [운영 가이드](docs/spec/09-operations.md)를 참고하세요. 데스크톱 리플레이 감시기는 **완료된** 경기만 가져오며, 진행 중인 경기의 실시간 피드는 제공하지 않습니다.

## 소스 코드 및 문서

- [`storm-replay`](crates/storm-replay)는 [Blizzard의 heroprotocol](https://github.com/Blizzard/heroprotocol)에서 생성한 테이블을 사용해 `.StormReplay` 파일을 디코딩합니다.
- [`storm-stats`](crates/storm-stats)는 디코딩된 이벤트를 경기 통계로 변환합니다.
- [`storm-codex-server`](crates/storm-codex-server)는 Axum과 PostgreSQL을 사용해 리플레이 수집 및 API를 제공합니다.
- [`web-rs`](web-rs)에는 Leptos 웹 앱과 OBS 소스가, [`desktop`](desktop)에는 Tauri 데스크톱 셸(Windows 및 macOS)과 설치 프로그램 구성이 들어 있습니다.

[기술 문서](docs/spec/README.md), [개발 워크플로](docs/spec/10-developpement.md), [독립 실행형 검수 체크리스트](docs/standalone-acceptance.md)에서 시작해 보세요. 진행 중인 작업은 [프로젝트 현황](docs/STATUS.md)에서 확인할 수 있습니다.

## 도움말 및 기여

버그 제보 및 설정 문의는 [지원 안내](SUPPORT.md), 코드 기여는 [기여 가이드](CONTRIBUTING.md), 보안 취약점의 비공개 제보는 [보안 정책](SECURITY.md)을 참고하세요. Storm Codex는 [MIT 라이선스](LICENSE)를 따릅니다. Storm Codex가 유용하다면 [Buy Me a Coffee](https://buymeacoffee.com/matella)에서 프로젝트를 후원하실 수 있습니다.

## 크레딧

Storm Codex는 [@ebshimizu](https://github.com/ebshimizu)의 [Stats of the Storm](https://github.com/ebshimizu/stats-of-the-storm)과 [hots-parser](https://github.com/ebshimizu/hots-parser)에서 영감을 받아 Rust로 재작성한 프로젝트입니다. Heroes of the Storm은 Blizzard Entertainment, Inc.의 상표이며, 이 프로젝트는 Blizzard와 제휴 관계가 없습니다.
