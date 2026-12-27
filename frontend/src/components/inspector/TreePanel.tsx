import { useLayoutEffect, useRef } from "react";
import { useLanguage } from "../../hooks/useLanguage";
import { useWindowedRows } from "../../hooks/useWindowedRows";
import type { useTree } from "../../hooks/useTree";
import { TreeRow } from "./TreeRow";
import { NoResults, SearchField } from "../shared/Search";

export function TreePanel({ tree }: { tree: ReturnType<typeof useTree> }) {
  const {
    matchCount,
    selected,
    onSelect,
    expanded,
    query,
    setQuery,
    q,
    toggle,
    visible,
    branches,
    reveal,
  } = tree;
  const { tr } = useLanguage();
  const { viewport, start, end, padding, scrollToRow } = useWindowedRows(
    visible.length,
    q,
  );
  const lines = useRef<HTMLDivElement>(null);
  // Measure the expanded tree, not the changing slice mounted during a scroll.
  // Only distinct labels and branch prefixes need a measurement per revision.
  useLayoutEffect(() => {
    const el = lines.current;
    const label = el?.querySelector(".node-label");
    const indent = el?.querySelector(".indents");
    if (!el || !label || !indent) {
      el?.style.removeProperty("--tree-content-width");
      return;
    }
    const measure = () => {
      function widths(element: Element) {
        const ctx = document.createElement("canvas").getContext("2d");
        if (!ctx) return () => 0;
        const style = getComputedStyle(element);
        ctx.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
        const cache = new Map<string, number>();
        return (text: string) => {
          let width = cache.get(text);
          if (width === undefined) {
            width = ctx.measureText(text).width;
            cache.set(text, width);
          }
          return width;
        };
      }
      const branchWidth = widths(indent);
      const textWidth = widths(label);
      const style = getComputedStyle(label);
      const gap = parseFloat(style.columnGap);
      const toggle = parseFloat(style.getPropertyValue("--toggle-space"));
      let max = 0;
      visible.forEach(({ node }, i) => {
        const width =
          branchWidth(branches[i]) +
          (node.children.length || node.deferred ? toggle : 0) +
          textWidth(node.type) +
          (node.name ? gap + textWidth("#" + node.name) : 0);
        max = Math.max(max, width);
      });
      el.style.setProperty("--tree-content-width", Math.ceil(max) + "px");
    };
    measure();
    document.fonts.addEventListener("loadingdone", measure);
    return () => document.fonts.removeEventListener("loadingdone", measure);
  }, [visible, branches]);
  useLayoutEffect(() => {
    if (!reveal.current) return;
    const index = visible.findIndex((entry) => entry.id === selected.id);
    scrollToRow(index);
    // A virtualized row can only be measured after the vertical scroll.
    if (index >= 0 && (index < start || index >= end)) return;
    reveal.current = false;
    const frame = viewport.current;
    const label = frame?.querySelector(".tree-row.selected .node-label");
    if (!frame || !label || frame.clientWidth === 0) return;
    const rect = label.getBoundingClientRect();
    const left = rect.left - frame.getBoundingClientRect().left;
    const margin = 16;
    const right = left + rect.width;
    if (left < 0 || right > frame.clientWidth) {
      frame.scrollLeft +=
        left < 0 || rect.width + margin * 2 > frame.clientWidth
          ? left - margin
          : right - frame.clientWidth + margin;
    }
  });
  return (
    <>
      <SearchField
        label={tr("노드 검색")}
        placeholder={tr("타입, 이름 검색")}
        value={query}
        onChange={setQuery}
        matches={matchCount}
      />
      <div
        ref={viewport}
        className="tree-scroll"
        role="group"
        aria-label={tr("노드 목록")}
      >
        <div ref={lines} className="tree-lines" style={padding}>
          {visible.slice(start, end).map((e, index) => (
            <TreeRow
              key={e.id}
              entry={e}
              branch={branches[start + index]}
              selected={selected.id === e.id}
              expanded={expanded.has(e.id)}
              searching={!!q}
              toggle={toggle}
              onSelect={onSelect}
            />
          ))}
        </div>
        {!visible.length && <NoResults />}
      </div>
    </>
  );
}
