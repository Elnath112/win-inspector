<p align="center">
  <img src="frontend/src/assets/brand/win-inspector.svg" width="72" height="72" alt="">
</p>

<h1 align="center">Win Inspector</h1>

<p align="center">A real-time Windows UI inspector.</p>

<p align="center">
  <strong>English</strong> · <a href="docs/README.ko.md">한국어</a>
</p>

<p align="center">
  <a href="https://github.com/Elnath112/win-inspector/releases">Download</a> ·
  <a href="#user-guide">User guide</a> ·
  <a href="docs/development.md">Development</a> ·
  <a href="https://github.com/Elnath112/win-inspector/issues">Issues</a>
</p>

## Screenshot

To be added later.

## Features

- **Live inspection** — Track Win32, UIA and XAML together and view a separate tree for each source.
- **Pointer detection** — Use global shortcuts to select windows and elements without taking focus from the active app.
- **Tree navigation** — Search by type or name and jump to an ancestor from the node path.
- **Pause and copy** — Pause tree updates and copy a node’s path with optional properties and subtree.

The app defaults to English and supports Korean and dark mode.

## User guide

### Getting started

1. In **Targets**, choose one or more sources and click the window you want to inspect. Use the PID in **Details** to distinguish windows with the same name.
2. Switch sources at the bottom left of **Analysis**. To add or remove a source, change your selection in **Targets** and click the same window again.
3. Search by type or name and select an element. An outline appears on screen when its bounds are available. Use **Node path** to jump to an ancestor.
4. In **Details**, click **Copy** to copy the path. You can optionally include properties and the subtree.

### Keyboard shortcuts

These shortcuts work even when another window has focus.

| Key | Action |
| --- | --- |
| **Alt+1** | In Targets, select the window under the pointer. In Analysis, select the element under the pointer. Press repeatedly in Analysis to cycle through overlapping elements and their ancestors. |
| **Alt+2** | Switch to the next source. |
| **Alt+3** | Pause or resume all sources. If the current source fails during analysis, reconnect just that source. While paused, resume takes priority. |
| **Alt+4** | Switch between Targets and Analysis. |

Click a shortcut in **Settings** and press a new key combination. Choose one that doesn’t conflict with other apps.

### Notes

- **Pause** freezes display updates for all sources and disables detection and highlighting. You can still browse and copy results. **Resume** shows the latest results. If you close and reopen a window, select it again in **Targets**.
- **XAML** connections and reconnections request that the process hosting the content load a diagnostics DLL. Results can include other windows in that process. Use XAML only where you have permission to run diagnostics.
- **Coverage** depends on permissions and app response times. Win32 shows only elements with window handles. UIA uses Control View and skips descendants of password fields.
- **Privacy** — Results are not automatically saved to files. Check window titles and paths for document or account names before sharing your screen or clipboard contents.

## Font licenses

[IBM Plex](frontend/public/licenses/IBMPlex.txt) · [Jetendard](frontend/public/licenses/Jetendard.txt)
