import type { ShortcutAction, ShortcutResult } from "../shared/shortcuts.js";

type Shortcuts = {
  register(key: string, callback: () => void): boolean;
  unregister(key: string): void;
};

export function createShortcutRegistry(
  shortcuts: Shortcuts,
  fire: (action: ShortcutAction) => void,
) {
  const active = new Map<ShortcutAction, string>();
  function set(action: ShortcutAction, key: string | null): ShortcutResult {
    const previous = active.get(action);
    if (key === previous) return "ok";
    if (key) {
      if ([...active.values()].includes(key)) return "duplicate";
      // Claim the replacement before retiring the working shortcut.
      try {
        if (
          !shortcuts.register(key, () => {
            if (active.get(action) === key) fire(action);
          })
        )
          return "unavailable";
      } catch {
        return "unavailable";
      }
    }
    if (previous) shortcuts.unregister(previous);
    if (key) active.set(action, key);
    else active.delete(action);
    return "ok";
  }
  function clear() {
    for (const key of active.values()) shortcuts.unregister(key);
    active.clear();
  }
  return { set, clear };
}
