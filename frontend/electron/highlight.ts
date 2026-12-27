import type { Point } from "electron";

function contains(edges: unknown, point: Point): boolean {
  if (
    !Array.isArray(edges) ||
    edges.length !== 4 ||
    !edges.every(Number.isSafeInteger)
  )
    return false;
  const [x, y, right, bottom] = edges;
  return (
    point.x >= x &&
    point.x < right &&
    point.y >= y &&
    point.y < bottom &&
    right - x <= 32768 &&
    bottom - y <= 32768
  );
}

// Measure in physical pixels. Keep coordinates out of the renderer.
export function orderedHits(value: unknown, serial: number, point: Point) {
  if (
    !value ||
    typeof value !== "object" ||
    !("nodes" in value) ||
    !Array.isArray(value.nodes) ||
    value.nodes.length > 64
  )
    return null;
  const seen = new Set<string>();
  const atPoint: { id: string; area: number }[] = [];
  const fallback: string[] = [];
  for (const hit of value.nodes) {
    if (typeof hit?.id !== "string" || !hit.id || seen.has(hit.id)) continue;
    if (contains(hit.bounds, point)) {
      const [x, y, r, b] = hit.bounds;
      atPoint.push({ id: hit.id, area: (r - x) * (b - y) });
      seen.add(hit.id);
    } else if (hit.bounds == null) fallback.push(hit.id);
  }
  atPoint.sort((a, b) => a.area - b.area);
  return {
    serial,
    nodes: atPoint
      .map((hit) => hit.id)
      .concat([...new Set(fallback)].filter((id) => !seen.has(id))),
    exact: atPoint.length,
    areas: atPoint.map((hit) => hit.area),
  };
}

export function selection(node: unknown, color: unknown) {
  if (
    typeof node !== "string" ||
    !node ||
    node.length > 1024 ||
    typeof color !== "string" ||
    !/^#[\da-f]{6}$/i.test(color)
  )
    throw new Error("Invalid highlight request");
  return { node, rgb: Number.parseInt(color.slice(1), 16) };
}
