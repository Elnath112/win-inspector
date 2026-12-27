import { useLayoutEffect, useRef, useState } from "react";
import { rowWindow } from "../lib/rows";

export function useWindowedRows(count: number, query: string) {
  const viewport = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ offset: 0, height: 480, rowHeight: 22 });
  useLayoutEffect(() => {
    const el = viewport.current;
    if (!el) return;
    // Horizontal scrolling doesn't change the set of mounted rows.
    let offset = el.scrollTop;
    function scroll() {
      if (!el || el.scrollTop === offset) return;
      offset = el.scrollTop;
      const top = offset;
      setView((old) => ({ ...old, offset: top }));
    }
    function measure() {
      if (!el || !el.clientHeight) return;
      const rowHeight =
        parseFloat(getComputedStyle(el).getPropertyValue("--row-height")) || 22;
      offset = el.scrollTop;
      setView({ offset, height: el.clientHeight, rowHeight });
    }
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    el.addEventListener("scroll", scroll, { passive: true });
    return () => {
      observer.disconnect();
      el.removeEventListener("scroll", scroll);
    };
  }, []);
  useLayoutEffect(() => {
    if (viewport.current) viewport.current.scrollTop = 0;
    setView((old) => (old.offset ? { ...old, offset: 0 } : old));
  }, [query]);
  function scrollToRow(index: number) {
    const el = viewport.current;
    if (!el || index < 0) return;
    const top = index * view.rowHeight;
    const bottom = top + view.rowHeight;
    if (top < el.scrollTop || bottom > el.scrollTop + el.clientHeight) {
      el.scrollTop = Math.max(0, top - (el.clientHeight - view.rowHeight) / 2);
      setView((old) => ({ ...old, offset: el.scrollTop }));
    }
  }
  return {
    viewport,
    scrollToRow,
    ...rowWindow(count, view.offset, view.height, view.rowHeight),
  };
}
