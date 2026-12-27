import { useState } from "react";
import { useLanguage } from "../../hooks/useLanguage";
import type { Source } from "../../lib/tree";
import type { Entry } from "../../lib/workspace";
import { formatNodeCopy, nodeProperties } from "../../lib/nodeCopy";
import { CopyMenu } from "./CopyMenu";
import { Icon } from "../shared/Icons";

export function NodeDetailsHeader({
  children,
}: {
  children?: React.ReactNode;
}) {
  const { tr } = useLanguage();
  return (
    <div className="card-head">
      <div className="section-title">
        <h2>{tr("상세")}</h2>
      </div>
      {children}
    </div>
  );
}

export function NodeDetails({
  source,
  path,
  onNavigate,
  selected,
  onCopy,
}: {
  source: Source;
  path: Entry[];
  onNavigate: (entry: Entry) => void;
  selected: Entry;
  onCopy: (text: string) => void;
}) {
  const { tr } = useLanguage();
  const [open, setOpen] = useState(false);
  const { node } = selected;
  const attributes = nodeProperties(selected, source);
  return (
    <section className="card detail-card node-details">
      <NodeDetailsHeader>
        <CopyMenu
          key={selected.id}
          onCopy={(options) => onCopy(formatNodeCopy(path, source, options))}
        />
      </NodeDetailsHeader>
      <div className="detail-content">
        <div className="detail-body" inert={open}>
          <h3 className="detail-title">{node.type}</h3>
          <dl className="properties">
            {attributes.map(([k, v]) => (
              <div key={k}>
                <dt>{k}</dt>
                <dd>{v}</dd>
              </div>
            ))}
          </dl>
        </div>
        <div className="path-drawer" data-open={open}>
          <button
            className="path-toggle"
            aria-expanded={open}
            onClick={() => setOpen(!open)}
          >
            {tr("노드 경로")}
            <Icon name="down" size={12} />
          </button>
          <nav inert={!open} className="path-box" aria-label={tr("노드 경로")}>
            {path.map((e, i) => (
              <button
                key={e.id}
                onClick={() => {
                  onNavigate(e);
                  setOpen(false);
                }}
                aria-current={e.id === selected.id ? "location" : undefined}
              >
                {i > 0 && <Icon name="chevron" size={10} />}
                <span>
                  {e.node.type}
                  {e.node.name && (
                    <span className="path-name">#{e.node.name}</span>
                  )}
                </span>
              </button>
            ))}
          </nav>
        </div>
      </div>
    </section>
  );
}
