import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
} from "react";
import type { Entry } from "../lib/workspace";
import type { XNode } from "../lib/tree";
import {
  ancestry,
  expandedParents,
  indexTree,
  treeBranches,
  visibleRows,
} from "../lib/workspace";

export type TreeView = {
  selectedId: string;
  collapsed: Set<string>;
  query: string;
};

// Keep only UI state for inactive sources. Their live trees are indexed on demand.
export function useTree(root: XNode, id: string, views: Map<string, TreeView>) {
  const { entries, byId, parents, deferred, nodeCount } = useMemo(
    () => indexTree(root),
    [root],
  );
  const [selectedId, setSelectedId] = useState(
    () => views.get(id)?.selectedId ?? root.id,
  );
  const [collapsed, setCollapsed] = useState(
    () => views.get(id)?.collapsed ?? new Set<string>(),
  );
  const [query, setQuery] = useState(() => views.get(id)?.query ?? "");
  useLayoutEffect(() => {
    views.set(id, { selectedId, collapsed, query });
  }, [views, id, selectedId, collapsed, query]);
  useEffect(() => {
    setSelectedId((old) => (byId.has(old) ? old : root.id));
    setCollapsed((old) =>
      [...old].every((id) => byId.has(id))
        ? old
        : new Set([...old].filter((id) => byId.has(id))),
    );
  }, [byId, root.id]);
  const selected = byId.get(selectedId) ?? entries[0];

  const q = query.trim().toLowerCase();
  const matches = useMemo(
    () =>
      q
        ? entries.filter((e) =>
            `${e.node.type}#${e.node.name}`.toLowerCase().includes(q),
          )
        : undefined,
    [entries, q],
  );
  const expanded = useMemo(
    () => expandedParents(parents, collapsed),
    [parents, collapsed],
  );
  const allExpanded = expanded.size === parents.length;
  function toggleAll() {
    setCollapsed(new Set(allExpanded ? parents.map((e) => e.id) : []));
  }
  function toggle(id: string) {
    setCollapsed((old) => {
      const next = new Set(old);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }
  const visible = useMemo(
    () =>
      allExpanded && !matches
        ? entries
        : visibleRows(entries, expanded, matches),
    [allExpanded, entries, expanded, matches],
  );
  const branches = useMemo(() => treeBranches(visible), [visible]);
  const trail = useMemo(() => ancestry(byId, selected), [byId, selected]);
  const reveal = useRef(views.has(id));
  // A second detection of the same element still needs to reveal it if the
  // user scrolled away. Do not invalidate the entire measured tree for that.
  const [, requestReveal] = useReducer((n: number) => n + 1, 0);
  function navigate(entry: Entry) {
    reveal.current = true;
    requestReveal();
    setSelectedId(entry.id);
    if (q && visible.includes(entry)) return;
    setQuery("");
    if (!collapsed.size) return;
    const next = new Set(collapsed);
    for (const parent of ancestry(byId, entry)) {
      if (parent.id === entry.id) break;
      next.delete(parent.id);
    }
    if (next.size !== collapsed.size) setCollapsed(next);
  }
  return {
    nodeCount,
    matchCount: matches?.length,
    selected,
    onSelect: setSelectedId,
    expanded,
    toggleAll,
    query,
    setQuery,
    q,
    deferred,
    allExpanded,
    toggle,
    visible,
    branches,
    trail,
    navigate,
    byId,
    reveal,
  };
}
