import { contextBridge, ipcRenderer } from "electron";
import type {
  Bindings,
  PointerPosition,
  ShortcutAction,
} from "../shared/shortcuts.js";

contextBridge.exposeInMainWorld("inspector", {
  shortcuts: {
    start: (bindings: Bindings | null) =>
      ipcRenderer.invoke("shortcuts:start", bindings),
    set: (action: ShortcutAction, key: string | null) =>
      ipcRenderer.invoke("shortcuts:set", action, key),
    subscribe: (
      callback: (action: ShortcutAction, point: PointerPosition | null) => void,
    ) => {
      const listener = (
        _event: Electron.IpcRendererEvent,
        action: ShortcutAction,
        point: PointerPosition | null,
      ) => callback(action, point);
      ipcRenderer.on("shortcuts:trigger", listener);
      return () => {
        ipcRenderer.removeListener("shortcuts:trigger", listener);
      };
    },
  },
  setPinned: (pinned: boolean) => ipcRenderer.send("window:pin", pinned),
  setAppearance: (theme: "light" | "dark", dimmed: boolean) =>
    ipcRenderer.send("window:appearance", theme, dimmed),
  targets: {
    pickWindow: (point: PointerPosition) =>
      ipcRenderer.invoke("targets:pickWindow", point.x, point.y),
    pickNode: (point: PointerPosition, token: string) =>
      ipcRenderer.invoke("targets:pickNode", point.x, point.y, token),
    revealUia: (token: string, serial: number) =>
      ipcRenderer.invoke("targets:revealUia", token, serial),
    highlight: (token: string, node: string, color: string) =>
      ipcRenderer.invoke("targets:highlight", token, node, color),
    clearHighlight: (token: string) =>
      ipcRenderer.invoke("targets:clearHighlight", token),
    list: (includeHidden = false) =>
      ipcRenderer.invoke("targets:list", includeHidden),
    capture: (id: string, source: string, token: string) =>
      ipcRenderer.invoke("targets:capture", id, source, token),
    next: (token: string, base: number) =>
      ipcRenderer.invoke("targets:next", token, base),
    cancel: (token: string) => ipcRenderer.invoke("targets:cancel", token),
  },
  system: {
    ping: () => ipcRenderer.invoke("system:ping"),
    info: () => ipcRenderer.invoke("system:info"),
  },
});
