import { sources, type Session, type Source, type Target } from "./tree.ts";

export const sourceKey = "win-inspector.sources";

export function savedSources(): Source[] {
  try {
    const value: unknown = JSON.parse(
      localStorage.getItem(sourceKey) ?? "null",
    );
    if (
      Array.isArray(value) &&
      value.length &&
      value.every((s) => sources.includes(s))
    )
      return sources.filter((s) => value.includes(s));
  } catch {
    // Storage may be blocked or contain an older preference.
  }
  return ["Win32"];
}

export function toggleSource(enabled: Source[], source: Source) {
  if (enabled.includes(source)) {
    return enabled.length === 1 ? enabled : enabled.filter((s) => s !== source);
  }
  return sources.filter((s) => s === source || enabled.includes(s));
}

// Keep existing tokens stable while editing the source set for the same target.
export function planSessions(
  current: Session[],
  target: Target,
  enabled: Source[],
  retry?: Source,
): Session[] {
  const sameTarget = current[0]?.target.id === target.id;
  return enabled.map((source) => {
    const session = sameTarget && current.find((s) => s.source === source);
    if (session && source !== retry) return session;
    return {
      id: crypto.randomUUID(),
      target,
      source,
      tree: "pending",
      paused: sameTarget && !!current[0]?.paused,
    };
  });
}
