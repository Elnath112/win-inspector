import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../lib/api";
import { matchesTarget, reconcileTargets } from "../lib/targets";
import { watchTargetList } from "../lib/targetList";
import type { Target } from "../lib/tree";

import { useLanguage } from "./useLanguage";

export function useTargets(active: boolean) {
  const { tr } = useLanguage();
  const [items, setItems] = useState<Target[]>([]);
  const [query, setQuery] = useState("");
  const watcher = useRef<ReturnType<typeof watchTargetList> | null>(null);
  const [status, setStatus] = useState("검색 중");

  useEffect(() => {
    if (!active) {
      setItems([]);
      setStatus("검색 중");
      return;
    }
    const list = watchTargetList(
      () => api.targets.list(false),
      (items) => {
        setItems((previous) => reconcileTargets(previous, items ?? []));
        setStatus(items ? "" : "조회 실패");
      },
    );
    watcher.current = list;
    return () => {
      list.stop();
      watcher.current = null;
    };
  }, [active]);

  const filtered = useMemo(
    () =>
      items
        .filter((target) => matchesTarget(target, query))
        .map((target) => ({ target })),
    [items, query],
  );

  return {
    filtered,
    status: tr(status),
    refresh: () => void watcher.current?.refresh(),
    query,
    setQuery,
  };
}
