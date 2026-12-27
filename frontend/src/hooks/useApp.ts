import { useTheme } from "./useTheme";
import { useEffectEvent, useLayoutEffect, useRef, useState } from "react";
import type { PointerPosition } from "../../shared/shortcuts";
import type { Target } from "../lib/tree";
import { useSession } from "./useSession";
import { useTargets } from "./useTargets";
import { useScrollbarHover } from "./useScrollbarHover";
import { useToast } from "./useToast";
import { useShortcuts } from "./useShortcuts";
import { resumableTarget, validTargets } from "../lib/targets";
import { sessionAction } from "../lib/live";
import { createHitCache } from "../lib/hitCache";
import { api } from "../lib/api";

export type Page = "inspect" | "targets";

async function checkTarget(id: string) {
  const items = await api.targets.list(false);
  if (!validTargets(items)) throw new Error("Invalid target list");
  return resumableTarget(items, id);
}

export function useApp() {
  useScrollbarHover();
  // Escape restores the trigger, but should not switch mouse users into
  // keyboard navigation. Keep the focus target for the next Tab press.
  useLayoutEffect(() => {
    const root = document.documentElement;
    const pointer = () => {
      root.dataset.pointer = "";
    };
    const navigate = (e: KeyboardEvent) => {
      if (e.key === "Tab" || e.key.startsWith("Arrow"))
        delete root.dataset.pointer;
    };
    document.addEventListener("pointerdown", pointer, true);
    document.addEventListener("keydown", navigate, true);
    return () => {
      document.removeEventListener("pointerdown", pointer, true);
      document.removeEventListener("keydown", navigate, true);
    };
  }, []);
  const [guideOpen, setGuideOpen] = useState(false);
  const { toast, copy, notify } = useToast();
  const analysis = useSession();
  const { session } = analysis;
  const activeId = analysis.sessions.find(
    (s) => !s.error && !s.targetClosed && typeof s.tree !== "string",
  )?.target.id;
  const [page, changePage] = useState<Page>("targets");
  const targets = useTargets(page === "targets");
  function setPage(next: Page) {
    if (next === page) return;
    if (next === "targets" && session) {
      analysis.suspend();
      analysis.clearPick();
    }
    changePage(next);
  }
  function openTarget(target: Target) {
    pickSerial.current++;
    const retry =
      session?.target.id === target.id && session.error && !session.paused
        ? session.source
        : undefined;
    analysis.observe(target, retry);
    changePage("inspect");
  }
  const appearance = useTheme(guideOpen);
  const [hitCache] = useState(createHitCache);
  const pickSerial = useRef(0);
  const resumeSerial = useRef(0);
  const pendingPick = useRef<PointerPosition | null>(null);
  const current = page === "inspect" ? session : null;
  // Metadata-only deltas preserve root identity. A changed node, branch
  // or source invalidates both successful and in-flight lookups.
  const root =
    current && typeof current.tree !== "string" ? current.tree.root : null;
  useLayoutEffect(() => hitCache.clear, [hitCache, root]);
  useLayoutEffect(
    () => () => {
      pickSerial.current++;
      hitCache.clear();
      resumeSerial.current++;
      pendingPick.current = null;
    },
    [
      page,
      current?.id,
      current?.error,
      current?.paused,
      guideOpen,
      analysis.enabled,
    ],
  );
  useLayoutEffect(() => notify(""), [page, notify]);
  // Returning to a tab must not publish buffered frames for a closed panel.
  const returningId = current?.suspended ? current.target.id : undefined;
  const finishReturn = useEffectEvent((target?: Target, failed = false) => {
    if (target) analysis.observe(target);
    else {
      analysis.hold(!failed);
      notify(failed ? "조회 실패" : "대상을 찾을 수 없음");
    }
  });
  useLayoutEffect(() => {
    if (!returningId) return;
    let cancelled = false;
    void checkTarget(returningId).then(
      (target) => {
        if (!cancelled) finishReturn(target);
      },
      () => {
        if (!cancelled) finishReturn(undefined, true);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [returningId]);
  const detect = useEffectEvent(async (point: PointerPosition) => {
    if (current?.paused) return;
    notify("");
    analysis.clearPick();
    const serial = ++pickSerial.current;
    try {
      if (page === "targets") {
        const items = [await api.targets.pickWindow(point)];
        if (serial !== pickSerial.current) return;
        if (validTargets(items)) openTarget(items[0]);
        else notify("대상을 찾을 수 없음");
        return;
      }
      if (!current) return;
      if (current.error || current.tree === "failed")
        return notify("연결 실패");
      if (current.suspended || typeof current.tree === "string") {
        // Retain only the last requested physical point for this session.
        pendingPick.current = point;
        return notify("연결 중");
      }
      const lookup = hitCache.read(point, () =>
        api.targets.pickNode(point, current.id),
      );
      const result = await lookup.response;
      if (serial !== pickSerial.current) return;
      if (result) analysis.reveal(current.id, result, lookup.presses);
      else notify("요소를 찾을 수 없음");
    } catch (error) {
      if (serial !== pickSerial.current) return;
      notify(
        error instanceof Error && error.message.includes("UIA access denied")
          ? "UIA 접근 거부"
          : "감지 실패",
      );
    }
  });
  const ready =
    !!current &&
    !current.suspended &&
    !current.error &&
    typeof current.tree !== "string";
  useLayoutEffect(() => {
    const point = pendingPick.current;
    if (current?.paused) pendingPick.current = null;
    else if (ready && point) {
      pendingPick.current = null;
      void detect(point);
    }
  }, [ready, current?.paused]);
  const pause = async () => {
    if (!current) return;
    const action = sessionAction(current);
    if (action === "wait") return;
    if (action === "retry") {
      analysis.observe(current.target, current.source);
      return;
    }
    if (action === "resume") {
      const serial = ++resumeSerial.current;
      try {
        const target = await checkTarget(current.target.id);
        if (serial !== resumeSerial.current) return;
        if (!target) {
          analysis.hold(true);
          notify("대상을 찾을 수 없음");
          return;
        }
      } catch {
        if (serial === resumeSerial.current) notify("조회 실패");
        return;
      }
      notify("");
      analysis.resume();
      return;
    }
    analysis.pause();
  };
  const shortcuts = useShortcuts((action, point) => {
    if (action === "tabs") {
      if (!guideOpen && session) setPage(current ? "targets" : "inspect");
    } else if (action === "nextSource") {
      const list = analysis.sessions;
      if (current && !guideOpen && list.length > 1)
        analysis.select(list[(list.indexOf(current) + 1) % list.length].source);
    } else if (action === "pause") {
      if (!guideOpen) void pause();
    } else if (point && !guideOpen) {
      void detect(point);
    }
  }, notify);

  return {
    page,
    setPage,
    openTarget,
    targets,
    activeId,
    guideOpen,
    setGuideOpen,
    analysis: {
      ...analysis,
      pause,
      clearPick: () => {
        hitCache.clear();
        pickSerial.current++;
        pendingPick.current = null;
        analysis.clearPick();
      },
    },
    appearance,
    shortcuts,
    toast,
    notify,
    copy,
  };
}
