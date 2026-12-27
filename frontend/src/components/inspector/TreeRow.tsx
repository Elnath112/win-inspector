import { useLanguage } from "../../hooks/useLanguage";
import type { Entry } from "../../lib/workspace";
import { Icon } from "../shared/Icons";

type Props = {
  entry: Entry;
  branch: string;
  selected: boolean;
  expanded: boolean;
  searching: boolean;
  toggle: (id: string) => void;
  onSelect: (id: string) => void;
};

export function TreeRow({
  entry,
  branch,
  selected,
  expanded,
  searching,
  toggle,
  onSelect,
}: Props) {
  const { tr } = useLanguage();
  return (
    <div className={`tree-row ${selected ? "selected" : ""}`}>
      <span className="line-number">
        {String(entry.index).padStart(2, "0")}
      </span>
      <span className="indents" aria-hidden="true">
        {branch}
      </span>
      {(entry.node.children.length > 0 || entry.node.deferred) && (
        <button
          className="twisty"
          onClick={() => toggle(entry.id)}
          disabled={searching}
          aria-label={`${entry.node.name || entry.node.type} ${expanded ? tr("접기") : tr("펼치기")}`}
        >
          <Icon size={11} name={searching || expanded ? "down" : "chevron"} />
        </button>
      )}
      <button
        className="node-button"
        onClick={() => onSelect(entry.id)}
        aria-pressed={selected}
      >
        <span className="node-label">
          <span className="node-type">{entry.node.type}</span>
          {entry.node.name && (
            <span className="node-name">#{entry.node.name}</span>
          )}
        </span>
      </button>
    </div>
  );
}
