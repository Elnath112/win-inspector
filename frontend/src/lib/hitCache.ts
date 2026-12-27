import type { PointerPosition } from "../../shared/shortcuts";

export type Hits = {
  serial: number;
  nodes: string[];
  exact: number;
  areas?: number[];
};
type Lookup = {
  point: PointerPosition;
  response: Promise<Hits | null>;
  presses: number;
  settled: boolean;
  lastUse: number;
};

function validate(value: unknown): Hits | null {
  if (!value || typeof value !== "object") return null;
  const { serial, nodes, exact, areas } = value as Partial<Hits>;
  if (
    typeof serial !== "number" ||
    !Number.isSafeInteger(serial) ||
    !Array.isArray(nodes) ||
    nodes.length > 64 ||
    !nodes.every((id) => typeof id === "string" && id)
  )
    return null;
  if (
    exact !== undefined &&
    (!Number.isSafeInteger(exact) || exact < 0 || exact > nodes.length)
  )
    return null;
  if (
    areas !== undefined &&
    (!Array.isArray(areas) ||
      areas.length !== exact ||
      !areas.every((n) => Number.isSafeInteger(n) && n > 0 && n <= 32768 ** 2))
  )
    return null;
  return {
    serial,
    nodes: nodes.slice(),
    exact: exact ?? nodes.length,
    ...(areas && { areas }),
  };
}

// One point per active view. Scrolling the target can change its geometry
// without generating a tree revision, so recheck after a break in input.
const idleMs = 2000;
export function createHitCache() {
  let last: Lookup | undefined;
  return {
    clear() {
      last = undefined;
    },
    read(point: PointerPosition, load: () => Promise<unknown>) {
      const now = performance.now();
      if (
        last &&
        last.point.x === point.x &&
        last.point.y === point.y &&
        (!last.settled || now - last.lastUse < idleMs)
      ) {
        last.lastUse = now;
        // React may coalesce multiple shortcut events before the next render.
        last.presses++;
        return last;
      }
      last = undefined;
      const entry: Lookup = {
        point,
        presses: 1,
        settled: false,
        lastUse: now,
        response: load().then(validate),
      };
      last = entry;
      const discard = () => {
        if (last === entry) last = undefined;
      };
      entry.response.then((hits) => {
        if (!hits?.nodes.length) return discard();
        entry.settled = true;
        entry.lastUse = performance.now();
      }, discard);
      return entry;
    },
  };
}
