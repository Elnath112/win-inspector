import type { useTree } from "../../hooks/useTree";
import { SessionSummary } from "./SessionSummary";
import { useLanguage } from "../../hooks/useLanguage";
import { Icon } from "../shared/Icons";
import type { Session, Source } from "../../lib/tree";

type Props = {
  session: Session;
  sessions: Session[];
  onSelect: (source: Source) => void;
  tree?: Pick<
    ReturnType<typeof useTree>,
    "q" | "nodeCount" | "deferred" | "toggleAll" | "allExpanded"
  >;
};

export function SessionToolbar({ session, sessions, onSelect, tree }: Props) {
  const { tr } = useLanguage();
  return (
    <div className="card-head tree-toolbar">
      <div className="section-title">
        <select
          className="collector"
          aria-label={tr("소스")}
          value={session.source}
          onChange={(event) => {
            const next = sessions.find((s) => s.source === event.target.value);
            if (next) onSelect(next.source);
          }}
        >
          {sessions.map(({ source }) => (
            <option key={source} value={source}>
              {source}
              {session.source === source && <Icon name="check" size={14} />}
            </option>
          ))}
        </select>
      </div>
      <SessionSummary
        session={session}
        nodeCount={tree?.nodeCount}
        deferred={tree?.deferred}
      />
      {tree && (
        <button
          className="text-button"
          disabled={!!tree.q}
          onClick={tree.toggleAll}
        >
          <Icon size={14} name={tree.allExpanded ? "fold" : "expand"} />
          {tree.allExpanded ? tr("모두 접기") : tr("모두 펼치기")}
        </button>
      )}
    </div>
  );
}
