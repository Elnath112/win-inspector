import type { XNode } from "./tree";

export type Entry = {
  id: string;
  node: XNode;
  depth: number;
  parent: string | null;
  index: number;
};

// Index the immutable snapshot once, not on each selection.
export function indexTree(root: XNode) {
  const entries: Entry[] = [];
  const byId = new Map<string, Entry>();
  const parents: Entry[] = [];
  let deferred = false;
  let nodeCount = 0;
  function visit(node: XNode, depth: number, parent: string | null) {
    const id = node.id;
    const entry = { id, node, depth, parent, index: entries.length + 1 };
    entries.push(entry);
    byId.set(id, entry);
    if (!isVirtualNode(id)) nodeCount++;
    if (node.deferred) deferred = true;
    if (node.children.length || node.deferred) parents.push(entry);
    for (const child of node.children) visit(child, depth + 1, id);
  }
  visit(root, 0, null);
  return { entries, byId, parents, deferred, nodeCount };
}

export const label = (n: XNode) => n.type + (n.name ? `#${n.name}` : "");

export function isVirtualNode(id: string) {
  return id === "xaml-scope" || id === "xaml-detached";
}

export type HitCycle = { ids: string[]; index: number };

// Compare identities, not cursor jitter or provider enumeration order. Win32
// and UIA can supply just the innermost hit, so include its actual ancestors.
export function cycleHit(
  byId: ReadonlyMap<string, Entry>,
  hits: readonly string[],
  previous?: HitCycle,
  exact = hits.length,
  areas?: readonly number[],
): HitCycle | undefined {
  const candidates = new Map<string, Entry>();
  const measured = new Set<string>();
  const sizes = new Map<string, number>();
  for (let i = 0; i < hits.length; i++) {
    let e = byId.get(hits[i]);
    if (areas && i < exact) sizes.set(hits[i], areas[i]);
    while (e && !isVirtualNode(e.id) && !candidates.has(e.id)) {
      candidates.set(e.id, e);
      if (i < exact) measured.add(e.id);
      e = e.parent === null ? undefined : byId.get(e.parent);
    }
  }
  if (!candidates.size) return;
  if (
    previous &&
    (!sizes.size ||
      sizes.get(previous.ids[0]) === Math.min(...sizes.values())) &&
    previous.ids.length === candidates.size &&
    previous.ids.every((id) => candidates.has(id))
  )
    return {
      ids: previous.ids,
      index: (previous.index + 1) % previous.ids.length,
    };
  return {
    ids: [...candidates.values()]
      .sort(
        (a, b) =>
          // Only direct hits have measured areas. Never inherit a child's size.
          (sizes.get(a.id) ?? Number.MAX_SAFE_INTEGER) -
            (sizes.get(b.id) ?? Number.MAX_SAFE_INTEGER) ||
          Number(measured.has(b.id)) - Number(measured.has(a.id)) ||
          b.depth - a.depth,
      )
      .map((e) => e.id),
    index: 0,
  };
}

export function ancestry(byId: ReadonlyMap<string, Entry>, selected: Entry) {
  const path: Entry[] = [];
  for (
    let e: Entry | undefined = selected;
    e;
    e = e.parent === null ? undefined : byId.get(e.parent)
  ) {
    path.push(e);
  }
  return path.reverse();
}

export function expandedParents(
  parents: Entry[],
  collapsed: ReadonlySet<string>,
) {
  const expanded = new Set<string>();
  for (const { id } of parents) if (!collapsed.has(id)) expanded.add(id);
  return expanded;
}

export function visibleRows(
  entries: Entry[],
  expanded: Set<string>,
  matches?: Entry[],
) {
  const shown = new Set<string>();
  if (matches) {
    for (const match of matches) shown.add(match.id);
    for (let i = entries.length - 1; i >= 0; i--) {
      const { id, parent } = entries[i];
      if (parent !== null && shown.has(id)) shown.add(parent);
    }
  } else {
    for (const { id, parent } of entries) {
      if (parent === null || (shown.has(parent) && expanded.has(parent)))
        shown.add(id);
    }
  }
  return entries.filter((e) => shown.has(e.id));
}

// Compute branches before windowing so siblings outside the viewport still count.
export function treeBranches(rows: Entry[]) {
  const lastChild = new Map<string, string>();
  for (const { parent, id } of rows) {
    if (parent !== null) lastChild.set(parent, id);
  }
  const prefix = [""];
  return rows.map(({ parent, id, depth }) => {
    if (parent === null) {
      prefix[1] = "";
      return "";
    }
    const last = lastChild.get(parent) === id;
    prefix[depth + 1] = prefix[depth] + (last ? "  " : "│ ");
    return prefix[depth] + (last ? "└─" : "├─");
  });
}
