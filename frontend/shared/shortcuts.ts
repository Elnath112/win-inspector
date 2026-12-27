export const actions = ["detect", "nextSource", "pause", "tabs"] as const;
export const actionLabels = {
  tabs: "탭 전환",
  detect: "감지",
  pause: "중지·재개·재연결",
  nextSource: "다음 소스",
} as const;
export type ShortcutAction = (typeof actions)[number];
export type Bindings = Record<ShortcutAction, string | null>;
export type ShortcutResult = "ok" | "duplicate" | "unavailable";
export type PointerPosition = { x: number; y: number };

export const modifiers = ["Alt", "Ctrl", "Ctrl+Alt", "Ctrl+Shift", "Alt+Shift"];
export const keys = [
  ..."1234567890",
  ..."ABCDEFGHIJKLMNOPQRSTUVWXYZ",
  ...Array.from({ length: 11 }, (_, i) => "F" + (i + 1)),
];
export const defaultBindings: Bindings = {
  detect: "Alt+1",
  nextSource: "Alt+2",
  pause: "Alt+3",
  tabs: "Alt+4",
};
export type ShortcutStatus = {
  bindings: Bindings;
  failed: ShortcutAction[];
};

export function isAction(value: unknown): value is ShortcutAction {
  return actions.some((action) => action === value);
}

export function isBinding(value: unknown): value is string | null {
  if (value === null) return true;
  if (typeof value !== "string" || value === "Alt+F4") return false;
  const split = value.lastIndexOf("+");
  return (
    split > 0 &&
    modifiers.includes(value.slice(0, split)) &&
    keys.includes(value.slice(split + 1))
  );
}

export function recordedBinding(
  e: Pick<
    KeyboardEvent,
    "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey"
  >,
) {
  if (e.metaKey) return;
  const key = /^(Key[A-Z]|Digit[0-9]|F\d+)$/.test(e.code)
    ? e.code.replace(/^(Key|Digit)/, "")
    : "";
  const value = [
    e.ctrlKey && "Ctrl",
    e.altKey && "Alt",
    e.shiftKey && "Shift",
    key,
  ]
    .filter(Boolean)
    .join("+");
  return isBinding(value) ? value : undefined;
}

export function isBindings(value: unknown): value is Bindings {
  if (!value || typeof value !== "object") return false;
  const pair = value as Partial<Bindings>;
  return actions.every((action) => isBinding(pair[action]));
}

export function readBindings(raw: string | null): Bindings | null {
  try {
    const stored: unknown = JSON.parse(raw ?? "null");
    if (
      stored &&
      typeof stored === "object" &&
      "detect" in stored &&
      "pause" in stored
    ) {
      const upgraded = { ...stored } as Partial<Bindings>;
      for (const action of ["nextSource", "tabs"] as const) {
        const key = defaultBindings[action];
        if (!(action in upgraded))
          upgraded[action] = Object.values(upgraded).includes(key) ? null : key;
      }
      return isBindings(upgraded) ? upgraded : null;
    }
    return isBindings(stored) ? stored : null;
  } catch {
    return null;
  }
}

export function startShortcuts(
  requested: Bindings | null,
  registry: {
    clear(): void;
    set(action: ShortcutAction, key: string | null): ShortcutResult;
  },
): ShortcutStatus {
  const bindings = requested ?? defaultBindings;
  registry.clear();
  const failed = actions.filter(
    (action) => registry.set(action, bindings[action]) !== "ok",
  );
  return { bindings, failed };
}
