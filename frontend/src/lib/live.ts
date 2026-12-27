import type { Observation, Session, Source, TreeDelta, XNode } from "./tree";

// Match the host's depth limits for both snapshots and incremental updates.
const maxDepth = (source: Source) => (source === "Win32" ? 32 : 96);

const natural = (n: unknown): n is number =>
  typeof n === "number" && Number.isSafeInteger(n) && n >= 0;

function validMetadata(frame: Omit<Observation, "root">, source: Source) {
  const stats = frame.counts;
  return (
    frame.source === source &&
    natural(frame.sequence) &&
    frame.sequence > 0 &&
    natural(frame.observed_ms) &&
    typeof frame.partial === "boolean" &&
    (stats === undefined ||
      (!!stats &&
        [
          stats.received,
          stats.included,
          stats.roots,
          stats.detached,
          stats.protected,
          stats.depth_limited,
          stats.cyclic,
          stats.elapsed_ms,
        ].every(natural) &&
        (stats.incomplete_parents === undefined ||
          natural(stats.incomplete_parents)) &&
        typeof stats.timed_out === "boolean" &&
        stats.included <= stats.received))
  );
}

function validRow(node: XNode | TreeDelta["changes"][number]) {
  if (
    !node ||
    typeof node.id !== "string" ||
    !node.id ||
    typeof node.type !== "string" ||
    typeof node.name !== "string" ||
    !Array.isArray(node.children)
  )
    return false;
  const size = node.layout_size_dip;
  return (
    (node.thread_id === undefined || natural(node.thread_id)) &&
    (node.deferred === undefined || typeof node.deferred === "boolean") &&
    (size === undefined ||
      (Array.isArray(size) &&
        size.length === 2 &&
        size.every((n) => Number.isFinite(n) && n >= 0)))
  );
}

// Duplicate IDs would make parent traversal ambiguous, including cycles in breadcrumbs.
export function validFrame(
  value: unknown,
  source: Source,
): value is Observation {
  if (!value || typeof value !== "object") return false;
  const frame = value as Observation;
  if (!validMetadata(frame, source)) return false;
  const seen = new Set<string>();
  function check(node: XNode, depth: number): boolean {
    if (depth > maxDepth(source) || !validRow(node) || seen.has(node.id))
      return false;
    seen.add(node.id);
    return node.children.every((child) => check(child, depth + 1));
  }
  return check(frame.root, 0);
}

// A missing base or invalid edge requests a fresh snapshot. Never mutate a paused tree.
export function applyDelta(
  previous: Observation,
  delta: TreeDelta,
): Observation | null {
  if (
    !validMetadata(delta, previous.source) ||
    typeof delta.rootId !== "string" ||
    delta.base !== previous.sequence ||
    delta.sequence !== previous.sequence + 1 ||
    !Array.isArray(delta.changes)
  )
    return null;
  const { base, rootId, changes, ...metadata } = delta;
  if (!changes.length && rootId === previous.root.id)
    return { ...metadata, root: previous.root };
  const old = new Map<string, XNode>();
  function index(node: XNode) {
    old.set(node.id, node);
    node.children.forEach(index);
  }
  index(previous.root);
  const patch = new Map<string, TreeDelta["changes"][number]>();
  for (const row of changes) {
    if (
      !validRow(row) ||
      patch.has(row.id) ||
      !row.children.every((id) => typeof id === "string" && id.length > 0)
    )
      return null;
    patch.set(row.id, row);
  }
  const seen = new Set<string>();
  function build(id: string, depth: number): XNode | null {
    if (depth > maxDepth(previous.source) || seen.has(id)) return null;
    seen.add(id);
    const original = old.get(id);
    const change = patch.get(id);
    const node = change ?? original;
    if (!node) return null;
    if (!change && original && original.children.length === 0) return original;
    const children: XNode[] = [];
    for (const child of node.children) {
      const next = build(
        typeof child === "string" ? child : child?.id,
        depth + 1,
      );
      if (!next) return null;
      children.push(next);
    }
    if (
      !change &&
      original &&
      children.every((c, i) => c === original.children[i])
    )
      return original;
    return { ...node, children };
  }
  const root = build(rootId, 0);
  return root && changes.every((row) => seen.has(row.id))
    ? { ...metadata, root }
    : null;
}

// All unchanged rows were validated in the preceding frame. Validate only
// patched rows and the resulting graph, or request a full snapshot on failure.
export function nextFrame(
  previous: Observation,
  value: Observation | TreeDelta,
) {
  if (!value || typeof value !== "object") return null;
  if ("base" in value) return applyDelta(previous, value);
  return validFrame(value, previous.source) &&
    value.sequence > previous.sequence
    ? value
    : null;
}

// Each revision is a complete snapshot. A newer one supersedes missed revisions.
export function receive(
  session: Session | null,
  id: string,
  tree: Observation,
) {
  if (
    !session ||
    session.id !== id ||
    tree.source !== session.source ||
    session.error ||
    session.offline
  )
    return session;
  const last = session.buffered ?? session.tree;
  if (
    !Number.isSafeInteger(tree.sequence) ||
    tree.sequence <= 0 ||
    (typeof last !== "string" && tree.sequence <= last.sequence)
  )
    return session;
  return session.suspended || session.paused
    ? { ...session, buffered: tree }
    : { ...session, tree };
}

// A hidden Inspector keeps its subscription and at most one pending frame.
export function suspendView(s: Session, suspended: boolean): Session {
  if (!!s.suspended === suspended) return s;
  if (!suspended && !s.paused && !s.error && s.buffered)
    return { ...s, suspended, tree: s.buffered, buffered: undefined };
  return { ...s, suspended };
}

export function sessionState(session: Session) {
  if (session.error || session.tree === "failed") return "failed";
  if (session.suspended) return "pending";
  if (session.paused) return "paused";
  return session.tree === "pending" ? "pending" : "live";
}

export function sessionAction(session: Session) {
  if (session.suspended) return "wait";
  if (session.paused) return "resume";
  switch (sessionState(session)) {
    case "failed":
      return "retry";
    case "live":
      return "pause";
    default:
      return "wait";
  }
}

// Freeze every displayed frame in one state transition. A late first frame
// cannot be substituted for a missing result at the time of the pause.
export function freezeAll(sessions: Session[], closed = false): Session[] {
  return sessions.map((s) => {
    const stopped = {
      ...s,
      paused: true,
      targetClosed: closed || s.targetClosed,
      offline: closed || s.offline,
      buffered: closed ? undefined : s.buffered,
    };
    if (s.tree !== "pending") return stopped;
    return {
      ...stopped,
      tree: "failed",
      buffered: undefined,
      error: closed ? "대상 종료" : "연결 중 중지됨",
    };
  });
}

export function failSource(
  sessions: Session[],
  id: string,
  error: string,
  diagnostic?: string,
): Session[] {
  const failed = sessions.find((s) => s.id === id);
  if (!failed || failed.error || failed.offline) return sessions;
  if (error === "대상 종료") return freezeAll(sessions, true);
  return sessions.map((s) => {
    if (s.id !== id) return s;
    if (s.paused) return { ...s, offline: true, buffered: undefined };
    return { ...s, tree: "failed", buffered: undefined, error, diagnostic };
  });
}

export function resumeAll(
  sessions: Session[],
  freshIds: Map<Source, string>,
): Session[] {
  return sessions.map((s) => {
    const ready = {
      ...s,
      paused: false,
      targetClosed: false,
      offline: false,
      buffered: undefined,
    };
    if (s.error) return ready;
    if (s.offline)
      return { ...ready, id: freshIds.get(s.source)!, tree: "pending" };
    return { ...ready, tree: s.buffered ?? s.tree };
  });
}
