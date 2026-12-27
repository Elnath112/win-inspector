# 개발 가이드

[English](development.md) · **한국어**

[Win Inspector](README.ko.md) · [사용자 가이드](README.ko.md#사용자-가이드)

## 사전 요구 사항

Windows에 Rust MSVC 도구 체인, Visual Studio C++ 빌드 도구, Windows SDK, Node.js와 npm을 설치하세요.

## 빌드 및 실행

저장소 루트에서 PowerShell을 실행합니다.

```powershell
Set-Location backend
cargo build --locked
Set-Location ../frontend
npm.cmd ci
npm.cmd run dev
```

다음부터는 `frontend`에서 `npm.cmd run dev`를 실행하세요. Rust 코드를 바꾸면 앱을 닫고 백엔드를 다시 빌드하세요.

개발 모드에서 사용하는 파일

- `backend/target/debug/win-inspector-backend.exe`
- `backend/target/debug/win_inspector_xaml_stream.dll`

## 프로젝트 구조

| 위치 | 역할 |
| --- | --- |
| [core](../backend/crates/core/src) | 대상, 노드, 트리와 수집 통계 |
| [host](../backend/crates/host/src) | 창 열거, 수집기, 세션, JSON-RPC |
| [xaml-diagnostics](../backend/crates/xaml-diagnostics/src) · [xaml-bridge](../backend/crates/xaml-bridge/src) | XAML 이벤트 구독과 공유 메모리 통신 |
| [electron](../frontend/electron) | 창, IPC, 백엔드 프로세스 관리 |
| [shared](../frontend/shared) | 전역 단축키 기본값과 등록값 검증 |
| [src](../frontend/src) | React 화면, 트리 검색과 복사, 테마와 언어 |
| [src/assets](../frontend/src/assets) | 스타일에서 참조하는 로고 SVG와 Jetendard 글꼴 |
| [public](../frontend/public) | 고정 경로로 복사하는 창 아이콘과 글꼴 라이선스 |

## 아키텍처

### 창 선택부터 첫 트리 표시까지

1. [useApp](../frontend/src/hooks/useApp.ts)의 `openTarget`은 목록에서 선택하거나 포인터로 감지한 창을 [useSession](../frontend/src/hooks/useSession.ts)의 `observe`에 넘깁니다.
2. [sources.ts](../frontend/src/lib/sources.ts)의 `planSessions`는 대상과 선택한 소스를 기준으로 어떤 연결을 유지할지 결정합니다. 같은 창에서 소스만 추가하면 새 소스에만 연결합니다.
3. 화면에서 보낸 요청은 [preload.ts](../frontend/electron/preload.ts)를 거쳐 [ipc.ts](../frontend/electron/backend/ipc.ts)로 전달됩니다. `registerBackend`가 등록한 핸들러는 요청을 검증하고 소스마다 Rust 프로세스를 하나씩 실행합니다.
4. [session.rs](../backend/crates/host/src/session.rs)의 `Session::open`은 대상 창을 다시 확인하고 해당 소스에 연결합니다. [useSession](../frontend/src/hooks/useSession.ts)의 `stream`은 첫 트리를 받은 뒤 변경 사항을 계속 요청합니다.

### 소스별 트리 구성

| 소스 | 진입점 | 트리를 구성하는 기준 |
| --- | --- | --- |
| Win32 | [win32.rs](../backend/crates/host/src/collectors/win32.rs) · `native` | 창 핸들을 열거하고 각 창을 직계 부모 아래에 배치합니다. |
| UIA | [uia.rs](../backend/crates/host/src/collectors/uia.rs) · `read` | Control View에서 첫 번째 자식과 다음 형제를 따라갑니다. 암호 입력란이거나 보호 여부를 확인할 수 없으면 하위 요소를 탐색하지 않습니다. |
| XAML | [xaml.rs](../backend/crates/host/src/collectors/xaml.rs) · `summarize` | 진단 DLL이 보낸 요소를 부모별로 묶고 원래 순서대로 배치합니다. 한 프로세스에 속한 여러 트리는 가상 루트 아래에 모읍니다. |

XAML 연결 문제는 [runtime.rs](../backend/crates/host/src/collectors/xaml/runtime.rs)에서 대상 프로세스와 런타임을 선택하는 부분부터 확인하세요. 연결은 됐지만 요소가 누락된다면 [watcher.rs](../backend/crates/xaml-diagnostics/src/watcher.rs)에서 요소의 추가·삭제 이벤트를 처리하는 부분과 [xaml.rs](../backend/crates/host/src/collectors/xaml.rs)에서 트리를 구성하는 부분을 차례로 확인하세요.

### 갱신과 중지

소스를 전환하면 화면에 표시할 트리만 바뀝니다. 각 소스의 연결은 그대로 유지됩니다.

- **갱신** — [frames.rs](../backend/crates/host/src/rpc/frames.rs)는 양쪽이 같은 버전의 트리를 기준으로 삼고 있으면 변경된 행만 보냅니다. 버전이 다르면 전체 트리를 다시 보냅니다. [live.ts](../frontend/src/lib/live.ts)의 `nextFrame`은 변경 내용을 검증하고 트리에 반영합니다.
- **중지와 재개** — `freezeAll`은 모든 소스의 표시 결과를 고정합니다. 중지한 동안에는 소스별로 최신 결과 하나만 보관합니다. `resumeAll`은 재개할 때 이 결과를 화면에 반영합니다.
- **연결 실패** — 분석 중에는 `failSource`가 연결이 끊긴 소스의 트리만 비웁니다. 이미 중지한 상태라면 화면에 남아 있는 결과를 유지합니다. 대상 창이 사라지면 모든 소스를 중지합니다.

### 포인터 감지와 하이라이트

[useApp](../frontend/src/hooks/useApp.ts)은 현재 탭에 따라 감지 요청을 구분합니다. **대상** 탭에서는 `pickWindow`로 포인터 아래의 최상위 창을 찾습니다. **분석** 탭에서는 `pickNode`로 현재 소스의 트리에서 요소를 찾습니다.

- **후보 선택** — [hitCache.ts](../frontend/src/lib/hitCache.ts)는 같은 위치에서 감지 키를 연달아 누르면 조회 결과를 재사용합니다. [workspace.ts](../frontend/src/lib/workspace.ts)의 `cycleHit`는 겹친 요소와 상위 요소를 차례로 선택할 수 있도록 후보 순서를 정합니다.
- **트리에 없는 UIA 요소** — `targets.revealUia`는 현재 세션에서 감지 좌표와 런타임 ID를 다시 확인합니다. [uia.rs](../backend/crates/host/src/collectors/uia.rs)는 트리에 있는 조상까지 거슬러 올라가 다음 탐색에서 확인된 경로를 따라갑니다. 화면은 갱신된 트리에 해당 요소가 나타나면 선택합니다.
- **윤곽선 표시** — 트리에서 클릭하든 노드 경로나 단축키로 이동하든 [Inspector](../frontend/src/components/inspector/Inspector.tsx)는 선택한 노드의 ID를 백엔드에 보냅니다. [session.rs](../backend/crates/host/src/session.rs)의 `refresh_outline`은 해당 요소의 위치를 다시 확인하고, 위치를 알 수 없으면 윤곽선을 숨깁니다.

### 기능별 코드 위치

| 기능 | 관련 코드 |
| --- | --- |
| 창 목록과 검색 | [useTargets](../frontend/src/hooks/useTargets.ts) · [targets.ts](../frontend/src/lib/targets.ts) · [TargetLibrary](../frontend/src/components/targets/TargetLibrary.tsx) |
| 트리 검색과 선택 | [useTree](../frontend/src/hooks/useTree.ts) · [TreePanel](../frontend/src/components/inspector/TreePanel.tsx) · [TreeRow](../frontend/src/components/inspector/TreeRow.tsx) |
| 노드 경로와 복사 | [NodeDetails](../frontend/src/components/inspector/NodeDetails.tsx) · [CopyMenu](../frontend/src/components/inspector/CopyMenu.tsx) · [nodeCopy](../frontend/src/lib/nodeCopy.ts) |
| 전역 단축키 | [shortcuts.ts](../frontend/shared/shortcuts.ts) · [shortcutRegistry.ts](../frontend/electron/shortcutRegistry.ts) · [useShortcuts](../frontend/src/hooks/useShortcuts.ts) |
| 설정과 사용자 가이드 | [SettingsMenu](../frontend/src/components/layout/SettingsMenu.tsx) · [ShortcutSettings](../frontend/src/components/layout/ShortcutSettings.tsx) · [GuideDialog](../frontend/src/components/layout/GuideDialog.tsx) |
| 백엔드 실행과 통신 | [process.ts](../frontend/electron/backend/process.ts) · [client.ts](../frontend/electron/backend/client.ts) · [session.rs](../backend/crates/host/src/session.rs) |

### 수집 제한

- 트리의 최상위 요소를 깊이 0으로 봅니다. Win32와 UIA의 기본 탐색 깊이는 32이며, XAML은 가상 루트에서 깊이 96까지 표시합니다. 접근 권한이 부족하거나 대상 앱의 응답이 늦으면 일부 요소가 제외될 수 있습니다.
- 감지한 UIA 요소가 트리에 없으면 해당 경로를 깊이 96까지 추가로 탐색할 수 있습니다. 세션은 부모와 자식 관계가 유지되는 동안 가장 최근에 확장한 경로를 기억합니다.
- UIA는 처음 탐색할 때 시간이 오래 걸리는 부분을 다음 갱신 때 다시 확인합니다.
- XAML에서는 요소가 트리에 추가될 때의 크기를 DIP(Device-Independent Pixel) 단위로 표시합니다. 색상, 스타일의 출처, 포커스 변화는 추적하지 않습니다.

연결할 때마다 진단 DLL을 임시 폴더에 복사합니다. 분석이 끝난 뒤에도 대상 프로세스가 복사본을 사용하고 있으면 다음 연결 때 삭제를 시도합니다.

WinUI 3 앱을 분석하려면 SystemApps 또는 WindowsApps에 설치된 Windows App Runtime이 필요합니다. 앱에 런타임이 내장되어 있거나 앱과 Win Inspector의 CPU 아키텍처가 다르면 연결에 실패할 수 있습니다. Windows에서 보호하거나 격리한 앱도 연결이 제한될 수 있습니다.

## 검증

의존성을 설치한 뒤 저장소 루트에서 실행하세요.

```powershell
Set-Location backend
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --locked
Set-Location ../frontend
npm.cmd run build
```

프런트엔드 빌드에는 타입 검사가 포함됩니다. 설치 파일은 생성하지 않습니다. 실제 창 연결과 화면 동작은 별도로 확인하세요.
