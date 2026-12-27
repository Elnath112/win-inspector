import { useEffect } from "react";

// Animate the scroll container's CSS variables instead of resizing native scrollbars.
export function useScrollbarHover() {
  useEffect(() => {
    let active: Element | null = null;
    function clear() {
      active?.removeAttribute("data-scroll-hover");
      active = null;
    }

    function move(event: PointerEvent) {
      if (event.pointerType === "touch" || event.buttons) return;
      const root = document.documentElement;
      const target = event.target === document ? root : event.target;
      if (!(target instanceof HTMLElement)) return clear();
      const bar =
        target === root
          ? root
          : target.closest<HTMLElement>(
              '.tree-scroll, .tree-card, .target-list, .detail-body, .path-box, [role="tooltip"], dialog',
            );
      if (!bar) return clear();
      const rect = bar === root ? null : bar.getBoundingClientRect();
      const x = event.clientX - (rect?.left ?? 0) - bar.clientLeft;
      const y = event.clientY - (rect?.top ?? 0) - bar.clientTop;
      const axis =
        x >= bar.clientWidth && bar.scrollHeight > bar.clientHeight
          ? "y"
          : y >= bar.clientHeight && bar.scrollWidth > bar.clientWidth
            ? "x"
            : null;
      if (!axis) return clear();
      if (active !== bar) clear();
      active = bar;
      if (bar.dataset.scrollHover !== axis) bar.dataset.scrollHover = axis;
    }

    document.addEventListener("pointermove", move, true);
    document.addEventListener("pointerup", move, true);
    document.documentElement.addEventListener("pointerleave", clear);
    window.addEventListener("blur", clear);
    return () => {
      clear();
      document.removeEventListener("pointermove", move, true);
      document.removeEventListener("pointerup", move, true);
      document.documentElement.removeEventListener("pointerleave", clear);
      window.removeEventListener("blur", clear);
    };
  }, []);
}
