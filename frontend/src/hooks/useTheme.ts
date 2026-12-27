import { useLayoutEffect, useState } from "react";

export type Theme = "dark" | "light";
const pinKey = "win-inspector.pinned";
const key = "win-inspector.theme";

function initialTheme(): Theme {
  try {
    return localStorage.getItem(key) === "dark" ? "dark" : "light";
  } catch {
    return "light";
  }
}

export function useTheme(dimmed: boolean) {
  const [theme, setTheme] = useState(initialTheme);

  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      localStorage.setItem(key, theme);
    } catch {
      // The theme still applies to the current window.
    }
  }, [theme]);

  useLayoutEffect(() => {
    window.inspector.setAppearance(theme, dimmed);
  }, [theme, dimmed]);

  const [pinned, setPinned] = useState(() => {
    try {
      return localStorage.getItem(pinKey) !== "false";
    } catch {
      return true;
    }
  });
  useLayoutEffect(() => {
    window.inspector.setPinned(pinned);
    try {
      localStorage.setItem(pinKey, String(pinned));
    } catch {
      // Keep this window's preference even if persistence is disabled.
    }
  }, [pinned]);
  return { theme, setTheme, pinned, setPinned };
}
