import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useLanguage } from "../../hooks/useLanguage";
import type { useSession } from "../../hooks/useSession";
import { SessionToolbar } from "./SessionToolbar";
import { useTree, type TreeView } from "../../hooks/useTree";
import { cycleHit, type HitCycle } from "../../lib/workspace";
import { api } from "../../lib/api";
import type { Session, XNode } from "../../lib/tree";
import { SessionBar } from "./SessionBar";
import { TreePanel } from "./TreePanel";
import { NodeDetails, NodeDetailsHeader } from "./NodeDetails";

type Props = {
  active: boolean;
  theme: string;
  analysis: ReturnType<typeof useSession>;
  copy: (text: string) => void;
  notify: (text: string) => void;
};

export function Inspector({ analysis, copy, notify, active, theme }: Props) {
  const { tr } = useLanguage();
  const { session, sessions, pause, select } = analysis;
  const [views] = useState(() => new Map<string, TreeView>());
  useEffect(() => {
    for (const id of views.keys()) {
      if (!sessions.some((s) => s.id === id)) views.delete(id);
    }
  }, [sessions, views]);
  if (!session) return null;
  const header = <SessionBar session={session} onPause={pause} />;

  if (typeof session.tree === "string" || session.error) {
    return (
      <div className="workspace-grid">
        <section className="card tree-card">
          {header}
          <div className="empty-state" role="status">
            {session.tree === "pending"
              ? tr(session.paused ? "중지됨" : "연결 중")
              : tr("연결 실패")}
          </div>
          <SessionToolbar
            session={session}
            sessions={sessions}
            onSelect={select}
          />
        </section>
        <section className="card detail-card">
          <NodeDetailsHeader />
        </section>
      </div>
    );
  }
  return (
    <Workspace
      active={active}
      theme={theme}
      key={session.id}
      views={views}
      session={session}
      root={session.tree.root}
      header={header}
      analysis={analysis}
      copy={copy}
      notify={notify}
    />
  );
}

function Workspace({
  active,
  theme,
  views,
  session,
  root,
  header,
  analysis,
  copy,
  notify,
}: Props & {
  views: Map<string, TreeView>;
  session: Session;
  root: XNode;
  header: React.ReactNode;
}) {
  const { tr } = useLanguage();
  const tree = useTree(root, session.id, views);
  // Selection is shared by the tree, breadcrumb, initial root and shortcut.
  // The native session follows the selected ID even when its geometry changes.
  const outlineSession =
    active && !session.error && !session.paused && !session.suspended
      ? session.id
      : undefined;
  // Clear only when leaving the session. A selection change replaces the
  // existing outline directly so a pending pick is not cancelled by cleanup.
  useLayoutEffect(() => {
    if (!outlineSession) return;
    return () => {
      void api.targets.clearHighlight(outlineSession).catch(() => {});
    };
  }, [outlineSession]);
  useLayoutEffect(() => {
    if (!outlineSession) return;
    const color = getComputedStyle(document.documentElement)
      .getPropertyValue("--highlight")
      .trim();
    void api.targets
      .highlight(outlineSession, tree.selected.id, color)
      .catch(() => {});
  }, [outlineSession, theme, tree.selected.id]);
  const cycle = useRef<
    (HitCycle & { nodes: string[]; presses: number }) | undefined
  >(undefined);
  const picked = analysis.picked;
  const selectPick = useEffectEvent(
    (pick: NonNullable<typeof picked>, wait: boolean) => {
      const previous = cycle.current;
      // The cache reuses the same array only while this tree is unchanged.
      const cached = previous?.nodes === pick.nodes;
      if (!cached && wait && pick.nodes.length && !tree.byId.has(pick.nodes[0]))
        return false;
      const next = cached
        ? previous
        : cycleHit(tree.byId, pick.nodes, previous, pick.exact, pick.areas);
      if (next) {
        // cycleHit already accounts for the first keypress on a new result.
        const steps = pick.presses - (cached ? previous.presses : 1);
        const index = (next.index + steps) % next.ids.length;
        const entry = tree.byId.get(next.ids[index]);
        if (entry) {
          cycle.current = {
            ids: next.ids,
            index,
            nodes: pick.nodes,
            presses: pick.presses,
          };
          tree.navigate(entry);
          return true;
        }
      }
      cycle.current = undefined;
      analysis.clearPick();
      notify("요소를 찾을 수 없음");
      return true;
    },
  );
  function manualSelection() {
    cycle.current = undefined;
    analysis.clearPick();
  }
  const retryPick = useRef<(() => void) | undefined>(undefined);
  useEffect(() => {
    if (!outlineSession) cycle.current = undefined;
    if (!picked || picked.session !== outlineSession) return;
    if (selectPick(picked, true)) return;
    // An arriving frame should reveal the hit immediately, exactly once.
    // A UIA scan may take the provider's full six-second budget.
    let timer: ReturnType<typeof setTimeout>;
    const cancel = () => {
      clearTimeout(timer);
      retryPick.current = undefined;
    };
    const finish = () => {
      if (retryPick.current !== retry) return;
      cancel();
      selectPick(picked, false);
    };
    const retry = () => {
      if (selectPick(picked, true)) cancel();
    };
    retryPick.current = retry;
    if (session.source === "UIA") {
      void api.targets
        .revealUia(outlineSession, picked.serial)
        .then((accepted) => {
          if (retryPick.current !== retry) return;
          if (accepted) timer = setTimeout(finish, 7000);
          else finish();
        }, finish);
    } else {
      timer = setTimeout(finish, 450);
    }
    return cancel;
  }, [picked, outlineSession, session.source]);
  useEffect(() => {
    retryPick.current?.();
  }, [tree.byId]);
  return (
    <div className="workspace-grid">
      <section className="card tree-card" aria-label={tr("트리 탐색기")}>
        {header}
        <TreePanel
          tree={{
            ...tree,
            onSelect: (id) => {
              manualSelection();
              tree.onSelect(id);
            },
          }}
        />
        <SessionToolbar
          session={session}
          sessions={analysis.sessions}
          onSelect={analysis.select}
          tree={tree}
        />
      </section>
      <NodeDetails
        source={session.source}
        selected={tree.selected}
        path={tree.trail}
        onNavigate={(entry) => {
          manualSelection();
          tree.navigate(entry);
        }}
        onCopy={copy}
      />
    </div>
  );
}
