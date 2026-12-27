import type { Target } from "./tree";

function validWindow(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  const t = value as Partial<Target>;
  return (
    typeof t.class === "string" &&
    t.class.length > 0 &&
    (t.executable == null || typeof t.executable === "string") &&
    typeof t.pid === "number" &&
    Number.isSafeInteger(t.pid) &&
    t.pid > 0
  );
}

export function validTargets(value: unknown): value is Target[] {
  if (!Array.isArray(value)) return false;
  const ids = new Set<string>();
  for (const t of value) {
    if (
      !t ||
      typeof t.id !== "string" ||
      !t.id ||
      ids.has(t.id) ||
      typeof t.title !== "string" ||
      !["normal", "minimized", "cloaked", "empty", "hidden"].includes(
        t.placement,
      ) ||
      (t.host !== undefined &&
        (!validWindow(t.host) || t.host.pid === t.pid)) ||
      !Number.isSafeInteger(t.observed_ms) ||
      t.observed_ms < 0 ||
      !validWindow(t)
    )
      return false;
    ids.add(t.id);
  }
  return true;
}

// Window z-order changes on activation. Preserve the order and references of
// unchanged entries so that a poll doesn't move the row under the pointer.
export function reconcileTargets(previous: Target[], incoming: Target[]) {
  const remaining = new Map(incoming.map((t) => [t.id, t]));
  const result: Target[] = [];
  for (const old of previous) {
    const t = remaining.get(old.id);
    if (!t) continue;
    remaining.delete(old.id);
    const same =
      old.title === t.title &&
      old.placement === t.placement &&
      old.pid === t.pid &&
      old.class === t.class &&
      old.executable === t.executable &&
      old.host?.pid === t.host?.pid &&
      old.host?.class === t.host?.class &&
      old.host?.executable === t.host?.executable;
    result.push(same ? old : t);
  }
  for (const added of remaining.values()) result.push(added);
  return result.length === previous.length &&
    result.every((t, i) => t === previous[i])
    ? previous
    : result;
}

export function isBackground(t: Target) {
  return (
    t.placement === "cloaked" ||
    t.placement === "empty" ||
    t.placement === "hidden"
  );
}

// A minimized window still exists. Closed shell panels often keep their
// HWND but become hidden or cloaked, so identity alone isn't enough.
export function resumableTarget(items: Target[], id: string) {
  return items.find((t) => t.id === id && !isBackground(t));
}

export function matchesTarget(t: Target, query: string) {
  if (isBackground(t)) return false;
  if (!query.trim()) return true;
  return [
    t.title,
    t.class,
    t.executable,
    t.pid,
    t.host?.class,
    t.host?.pid,
    t.host?.executable,
  ]
    .join(" ")
    .toLowerCase()
    .includes(query.trim().toLowerCase());
}
