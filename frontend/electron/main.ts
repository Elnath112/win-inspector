import {
  app,
  BrowserWindow,
  globalShortcut,
  ipcMain,
  Menu,
  nativeTheme,
  screen,
} from "electron";
import { fileURLToPath } from "node:url";

import { registerBackend } from "./backend/ipc.js";
import { createShortcutRegistry } from "./shortcutRegistry.js";
import {
  isAction,
  isBinding,
  isBindings,
  startShortcuts,
} from "../shared/shortcuts.js";

// Match the header and the dialog backdrop in themes.css.
function captionStyle(light: boolean, dimmed: boolean) {
  const color = light ? "#f5f5f5" : "#181818";
  const symbolColor = light ? "#222222" : "#f5f5f5";
  return {
    color: dimmed ? (light ? "#a3a3a3" : "#060606") : color,
    symbolColor: dimmed ? (light ? "#454545" : "#999999") : symbolColor,
    height: 36,
  };
}

async function createWindow(): Promise<void> {
  const dev = !app.isPackaged && process.env.ELECTRON_RENDERER_URL;
  const icon = new URL(
    dev
      ? "../../public/icons/win-inspector.ico"
      : "../renderer/icons/win-inspector.ico",
    import.meta.url,
  );
  const minWidth = 680;
  const minHeight = 460;
  const initialCaption = captionStyle(true, false);
  const win = new BrowserWindow({
    icon: fileURLToPath(icon),
    title: "Win Inspector",
    backgroundColor: initialCaption.color,
    titleBarStyle: "hidden",
    titleBarOverlay: initialCaption,
    width: minWidth,
    height: minHeight,
    minWidth,
    minHeight,
    webPreferences: {
      preload: fileURLToPath(
        new URL("../preload/preload.cjs", import.meta.url),
      ),
      nodeIntegration: false,
      contextIsolation: true,
      sandbox: true,
    },
  });

  registerBackend(win.webContents);
  const owner = win.webContents;
  const resetPin = () => {
    if (!win.isDestroyed() && win.isAlwaysOnTop()) win.setAlwaysOnTop(false);
  };
  owner.on("did-start-loading", resetPin);
  owner.on("render-process-gone", resetPin);
  owner.ipc.on("window:pin", (event, pinned: unknown) => {
    if (
      event.senderFrame !== owner.mainFrame ||
      typeof pinned !== "boolean" ||
      win.isDestroyed()
    )
      return;
    win.setAlwaysOnTop(pinned);
  });
  const registry = createShortcutRegistry(globalShortcut, (action) => {
    if (owner.isDestroyed()) return;
    const point =
      action === "detect"
        ? screen.dipToScreenPoint(screen.getCursorScreenPoint())
        : null;
    owner.send("shortcuts:trigger", action, point);
  });
  owner.on("did-start-loading", registry.clear);
  owner.on("render-process-gone", registry.clear);
  owner.once("destroyed", registry.clear);
  app.once("will-quit", registry.clear);
  ipcMain.handle("shortcuts:start", (event, requested: unknown) => {
    if (
      event.sender !== owner ||
      event.senderFrame !== owner.mainFrame ||
      (requested !== null && !isBindings(requested))
    )
      throw new Error("Invalid shortcuts");
    return startShortcuts(requested, registry);
  });
  ipcMain.handle("shortcuts:set", (event, action: unknown, key: unknown) => {
    if (
      event.sender !== owner ||
      event.senderFrame !== owner.mainFrame ||
      !isAction(action) ||
      !isBinding(key)
    )
      throw new Error("Invalid shortcut");
    return registry.set(action, key);
  });
  win.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
  win.webContents.on("will-navigate", (event) => event.preventDefault());

  if (dev) {
    await win.loadURL(dev);
  } else {
    await win.loadFile(
      fileURLToPath(new URL("../renderer/index.html", import.meta.url)),
    );
  }
}

function registerIpc(): void {
  ipcMain.on("window:appearance", (event, theme: unknown, dimmed: unknown) => {
    if (
      (theme !== "light" && theme !== "dark") ||
      typeof dimmed !== "boolean" ||
      event.senderFrame !== event.sender.mainFrame
    )
      return;
    const win = BrowserWindow.fromWebContents(event.sender);
    if (!win || win.isDestroyed()) return;
    // Windows caption hover uses Electron's native theme independently of symbolColor.
    if (nativeTheme.themeSource !== theme) nativeTheme.themeSource = theme;
    const light = theme === "light";
    win.setBackgroundColor(captionStyle(light, false).color);
    if (process.platform === "win32") {
      win.setTitleBarOverlay(captionStyle(light, dimmed));
    }
  });
}

async function initialize(): Promise<void> {
  Menu.setApplicationMenu(null);
  registerIpc();

  await createWindow();
}

app
  .whenReady()
  .then(initialize)
  .catch((error) => {
    console.error("[Initialization]", error);
    app.quit();
  });

app.on("window-all-closed", () => {
  app.quit();
});
