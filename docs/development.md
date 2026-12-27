# Development

**English** · [한국어](development.ko.md)

[Win Inspector](../README.md) · [User guide](../README.md#user-guide)

## Prerequisites

On Windows, install the Rust MSVC toolchain, Visual Studio C++ Build Tools, the Windows SDK, Node.js and npm.

## Build and run

Open PowerShell at the repository root.

```powershell
Set-Location backend
cargo build --locked
Set-Location ../frontend
npm.cmd ci
npm.cmd run dev
```

For subsequent runs, use `npm.cmd run dev` in `frontend`. After Rust changes, close the app and rebuild the backend.

Development binaries

- `backend/target/debug/win-inspector-backend.exe`
- `backend/target/debug/win_inspector_xaml_stream.dll`

## Project structure

| Path | Purpose |
| --- | --- |
| [core](../backend/crates/core/src) | Targets, nodes, trees and capture statistics |
| [host](../backend/crates/host/src) | Window enumeration, collectors, sessions and JSON-RPC |
| [xaml-diagnostics](../backend/crates/xaml-diagnostics/src) · [xaml-bridge](../backend/crates/xaml-bridge/src) | XAML subscriptions and shared memory |
| [electron](../frontend/electron) | Window management, IPC and backend processes |
| [shared](../frontend/shared) | Default shortcuts and binding validation |
| [src](../frontend/src) | React UI, tree search, copying, themes and languages |
| [src/assets](../frontend/src/assets) | SVG branding and Jetendard fonts |
| [public](../frontend/public) | Window icon and font licenses |

## Architecture

### From window selection to the first tree

1. Whether the user selects a window from the list or picks it under the pointer, `openTarget` in [useApp](../frontend/src/hooks/useApp.ts) passes the window to `observe` in [useSession](../frontend/src/hooks/useSession.ts).
2. `planSessions` in [sources.ts](../frontend/src/lib/sources.ts) decides which sessions to keep based on the target and selected sources. Adding a source to the same window opens only the new session.
3. The renderer sends a request through [preload.ts](../frontend/electron/preload.ts). The handlers registered by `registerBackend` in [ipc.ts](../frontend/electron/backend/ipc.ts) validate it and start one Rust worker per source.
4. `Session::open` in [session.rs](../backend/crates/host/src/session.rs) verifies the window and connects to the source. After the first tree arrives, `stream` in [useSession](../frontend/src/hooks/useSession.ts) keeps requesting updates.

### How each source builds its tree

| Source | Entry point | How it works |
| --- | --- | --- |
| Win32 | [win32.rs](../backend/crates/host/src/collectors/win32.rs) · `native` | Enumerates window handles and places each window under its immediate parent. |
| UIA | [uia.rs](../backend/crates/host/src/collectors/uia.rs) · `read` | Follows first-child and next-sibling links in Control View. Skips descendants of password fields and elements whose protection status is unknown. |
| XAML | [xaml.rs](../backend/crates/host/src/collectors/xaml.rs) · `summarize` | Reconstructs parent-child relationships and sibling order from the diagnostic DLL’s data. A virtual root groups trees from the same process. |

For XAML connection failures, start with process and runtime selection in [runtime.rs](../backend/crates/host/src/collectors/xaml/runtime.rs). For missing elements after a successful connection, follow add and remove events through [watcher.rs](../backend/crates/xaml-diagnostics/src/watcher.rs), then check tree assembly in [xaml.rs](../backend/crates/host/src/collectors/xaml.rs).

### Updates and pause behavior

Switching sources changes which tree is visible. All selected sources stay connected.

- **Updates** — [frames.rs](../backend/crates/host/src/rpc/frames.rs) sends changed rows when the renderer has the expected tree revision. Otherwise, it sends the full tree. `nextFrame` in [live.ts](../frontend/src/lib/live.ts) validates and applies the update.
- **Pause and resume** — `freezeAll` freezes the displayed trees. Each source buffers only its latest update. `resumeAll` applies those updates when analysis resumes.
- **Connection failures** — During live analysis, `failSource` clears only the affected tree. While paused, it preserves the displayed results. Losing the target window pauses all sources.

### Picking and highlighting

[useApp](../frontend/src/hooks/useApp.ts) routes the shortcut by tab. In **Targets**, `pickWindow` identifies the top-level window under the pointer. In **Analysis**, `pickNode` looks for elements in the active source’s tree.

- **Candidate selection** — [hitCache.ts](../frontend/src/lib/hitCache.ts) reuses results for repeated picks at the same position. `cycleHit` in [workspace.ts](../frontend/src/lib/workspace.ts) orders overlapping elements and their ancestors for repeated selection.
- **Missing UIA hits** — `targets.revealUia` checks the original point and runtime ID in the active session. [uia.rs](../backend/crates/host/src/collectors/uia.rs) walks up to a known ancestor and follows the verified path on the next scan. The renderer selects the element when it appears in a live update.
- **Outlines** — Whether selection comes from the tree, the node path or a shortcut, [Inspector](../frontend/src/components/inspector/Inspector.tsx) sends the selected node ID to the backend. `refresh_outline` in [session.rs](../backend/crates/host/src/session.rs) checks the element’s current bounds and hides the outline if they are unavailable.

### Where to make changes

| Feature | Relevant code |
| --- | --- |
| Window list and search | [useTargets](../frontend/src/hooks/useTargets.ts) · [targets.ts](../frontend/src/lib/targets.ts) · [TargetLibrary](../frontend/src/components/targets/TargetLibrary.tsx) |
| Tree search and selection | [useTree](../frontend/src/hooks/useTree.ts) · [TreePanel](../frontend/src/components/inspector/TreePanel.tsx) · [TreeRow](../frontend/src/components/inspector/TreeRow.tsx) |
| Node path and copying | [NodeDetails](../frontend/src/components/inspector/NodeDetails.tsx) · [CopyMenu](../frontend/src/components/inspector/CopyMenu.tsx) · [nodeCopy](../frontend/src/lib/nodeCopy.ts) |
| Global shortcuts | [shortcuts.ts](../frontend/shared/shortcuts.ts) · [shortcutRegistry.ts](../frontend/electron/shortcutRegistry.ts) · [useShortcuts](../frontend/src/hooks/useShortcuts.ts) |
| Settings and user guide | [SettingsMenu](../frontend/src/components/layout/SettingsMenu.tsx) · [ShortcutSettings](../frontend/src/components/layout/ShortcutSettings.tsx) · [GuideDialog](../frontend/src/components/layout/GuideDialog.tsx) |
| Backend workers and communication | [process.ts](../frontend/electron/backend/process.ts) · [client.ts](../frontend/electron/backend/client.ts) · [session.rs](../backend/crates/host/src/session.rs) |

### Collection limits

- The root is at depth 0. Win Inspector searches Win32 and UIA trees down to depth 32 by default and displays XAML elements down to depth 96 from the virtual root. Limited permissions or slow responses from the target app can leave some elements out of the tree.
- If a detected UIA element is missing from the tree, Win Inspector can follow its path down to depth 96. The session keeps the most recently extended path while its parent links remain valid.
- If some branches take too long to explore on the first pass, UIA checks them again on the next update.
- XAML shows the size of each element when it joined the tree, in device-independent pixels (DIPs). Win Inspector does not track colors, style sources or focus changes.

Win Inspector copies the diagnostic DLL to a temporary folder for each connection. If the target process still uses the copy when analysis ends, Win Inspector tries to delete it the next time you connect.

Inspecting WinUI 3 apps requires the Windows App Runtime installed in SystemApps or WindowsApps. The connection may fail if the app bundles its own runtime or uses a different CPU architecture from Win Inspector. Windows may also restrict connections to protected or isolated apps.

## Verification

After installing dependencies, run these commands at the repository root.

```powershell
Set-Location backend
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --locked
Set-Location ../frontend
npm.cmd run build
```

The frontend build includes type checks. It does not create an installer. Verify live connections and UI behavior separately.
