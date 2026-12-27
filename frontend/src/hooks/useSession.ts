import { useEffect, useRef, useState } from "react";
import type { Hits } from "../lib/hitCache";
import { api } from "../lib/api";
import {
  nextFrame,
  receive,
  freezeAll,
  failSource,
  resumeAll,
  suspendView,
  validFrame,
} from "../lib/live";
import { diagnosticCode, sessionError } from "../lib/sessionError";
import {
  planSessions,
  savedSources,
  sourceKey,
  toggleSource,
} from "../lib/sources";
import type { Observation, Session, Source, Target } from "../lib/tree";

async function stream(
  { id, source, target }: Session,
  running: Set<string>,
  publish: (frame: Observation) => void,
) {
  const initial = await api.targets.capture(target.id, source, id);
  if (!running.has(id)) return;
  if (!validFrame(initial, source)) throw new Error("Invalid tree");
  publish(initial);
  let tree = initial;
  while (running.has(id)) {
    const next = await api.targets.next(id, tree.sequence);
    if (!running.has(id)) return;
    if (next === null) continue;
    let frame = nextFrame(tree, next);
    if (!frame) {
      const full = await api.targets.next(id, 0);
      if (!running.has(id)) return;
      if (!validFrame(full, source) || full.sequence < tree.sequence)
        throw new Error("Invalid tree");
      frame = full;
    }
    tree = frame;
    publish(frame);
  }
}

function disconnect(running: Set<string>, id: string) {
  if (running.delete(id)) void api.targets.cancel(id).catch(() => {});
}

export function useSession() {
  const [enabled, setEnabled] = useState(savedSources);
  const [sessions, setSessions] = useState<Session[]>([]);
  const [selected, setSelected] = useState<Source>("Win32");
  const session = sessions.find((s) => s.source === selected) ?? sessions.at(0);
  const [picked, setPicked] = useState<
    Hits & { session: string; presses: number }
  >();
  const running = useRef(new Set<string>());

  useEffect(() => {
    try {
      localStorage.setItem(sourceKey, JSON.stringify(enabled));
    } catch {
      // Keep the in-memory selection when storage isn't available.
    }
  }, [enabled]);

  useEffect(() => {
    const tokens = running.current;
    return () => {
      for (const id of tokens) disconnect(tokens, id);
    };
  }, []);

  useEffect(() => {
    const tokens = running.current;
    for (const id of tokens) {
      if (!sessions.some((s) => s.id === id && !s.error && !s.offline))
        disconnect(tokens, id);
    }
    for (const item of sessions) {
      const { id } = item;
      if (item.error || item.offline || item.paused || tokens.has(id)) continue;
      tokens.add(id);
      void stream(item, tokens, (frame) => {
        setSessions((old) =>
          old.map((s) => (s.id === id ? (receive(s, id, frame) ?? s) : s)),
        );
      }).catch((error) => {
        if (!tokens.has(id)) return;
        disconnect(tokens, id);
        const reason = sessionError(error);
        setSessions((old) =>
          failSource(old, id, reason, diagnosticCode(error)),
        );
      });
    }
  }, [sessions]);

  function select(source: Source) {
    setPicked(undefined);
    setSelected(source);
  }

  function observe(target: Target, retry?: Source) {
    const next = planSessions(sessions, target, enabled, retry);
    const keep =
      session?.target.id === target.id && enabled.includes(session.source);
    select(keep ? session.source : enabled[0]);
    // A frame may have arrived while the user was selecting the target.
    setSessions((old) =>
      next.map((s) =>
        suspendView(old.find((prev) => prev.id === s.id) ?? s, false),
      ),
    );
  }

  function reveal(id: string, hits: Hits, presses: number) {
    if (running.current.has(id)) setPicked({ session: id, ...hits, presses });
  }

  return {
    session,
    sessions,
    enabled,
    toggle: (source: Source) => setEnabled((old) => toggleSource(old, source)),
    observe,
    suspend: () => setSessions((old) => old.map((s) => suspendView(s, true))),
    hold: (closed: boolean) =>
      setSessions((old) =>
        freezeAll(old, closed).map((s) => suspendView(s, false)),
      ),
    select,
    pause: () => {
      setPicked(undefined);
      setSessions((old) => freezeAll(old));
    },
    resume: () => {
      const ids = new Map(sessions.map((s) => [s.source, crypto.randomUUID()]));
      setSessions((old) => resumeAll(old, ids));
    },
    picked,
    clearPick: () => setPicked(undefined),
    reveal,
  };
}
