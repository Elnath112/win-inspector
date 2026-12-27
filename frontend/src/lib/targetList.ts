import type { Target } from "./tree";
import { validTargets } from "./targets.ts";

// A slow list request must never queue more polls or outlive the view.
export function watchTargetList(
  read: () => Promise<unknown>,
  update: (items: Target[] | null) => void,
) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let busy = false;
  let stopped = false;

  async function refresh() {
    clearTimeout(timer);
    if (stopped || busy || document.hidden) return;
    busy = true;
    let result: Target[] | null = null;
    try {
      const items = await read();
      if (validTargets(items)) result = items;
    } catch {
      // Show an explicit failure and retry without blocking manual refresh.
    } finally {
      busy = false;
    }
    if (stopped || document.hidden) return;
    update(result);
    timer = setTimeout(refresh, result ? 750 : 2000);
  }

  document.addEventListener("visibilitychange", refresh);
  window.addEventListener("focus", refresh);
  void refresh();
  return {
    refresh,
    stop() {
      stopped = true;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", refresh);
      window.removeEventListener("focus", refresh);
    },
  };
}
