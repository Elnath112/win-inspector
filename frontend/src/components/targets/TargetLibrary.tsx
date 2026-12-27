import { NoResults, SearchField } from "../shared/Search";
import { useState } from "react";
import { TargetDetails } from "./TargetDetails";
import { useLanguage } from "../../hooks/useLanguage";
import type { useTargets } from "../../hooks/useTargets";

import { sources, type Source, type Target } from "../../lib/tree";
import { Icon } from "../shared/Icons";

type Props = {
  targets: ReturnType<typeof useTargets>;
  onOpen: (target: Target) => void;
  enabled: Source[];
  onToggle: (source: Source) => void;
  activeId?: string;
};

export function TargetLibrary({
  targets,
  onOpen,
  activeId,
  enabled,
  onToggle,
}: Props) {
  const { tr } = useLanguage();
  const { filtered, status, refresh, query, setQuery } = targets;

  const [hovered, setHovered] = useState<string>();
  const [focused, setFocused] = useState<string>();
  const preview =
    filtered.find(({ target }) => target.id === hovered) ??
    filtered.find(({ target }) => target.id === focused);

  return (
    <div className="workspace-grid">
      <section className="card target-library">
        <div className="card-head">
          <div className="section-title">
            <h2>{tr("목록")}</h2>
            <span className="small-tag numeric">{filtered.length}</span>
          </div>
          <button className="text-button" onClick={refresh}>
            <Icon name="refresh" size={14} />
            {tr("새로고침")}
          </button>
        </div>
        <SearchField
          label={tr("창 검색")}
          placeholder={tr("제목, 실행 파일, 클래스, PID 검색")}
          value={query}
          onChange={setQuery}
        />
        {filtered.length ? (
          <div className="target-list">
            {filtered.map(({ target: t }) => (
              <button
                key={t.id}
                onClick={() => onOpen(t)}
                aria-current={activeId === t.id}
                onFocus={() => setFocused(t.id)}
                onBlur={() => setFocused(undefined)}
                onPointerEnter={() => setHovered(t.id)}
                onPointerLeave={() => setHovered(undefined)}
              >
                <span className="target-name">
                  <strong>{t.title.trim() || t.class}</strong>
                  <code>
                    {[t.executable, t.class].filter(Boolean).join(" · ")}
                  </code>
                </span>
                <span className="small-tag numeric">PID {t.pid}</span>
                <Icon name="chevron" size={14} />
              </button>
            ))}
          </div>
        ) : status ? (
          <div role="status" className="empty-state">
            {status}
          </div>
        ) : (
          <NoResults />
        )}
        <div className="source-bar" role="group" aria-label={tr("소스")}>
          <div className="section-title">
            <h2>{tr("소스")}</h2>
          </div>
          {sources.map((source) => {
            const checked = enabled.includes(source);
            return (
              <label key={source}>
                <input
                  type="checkbox"
                  checked={checked}
                  disabled={checked && enabled.length === 1}
                  onChange={() => onToggle(source)}
                />
                {source}
              </label>
            );
          })}
        </div>
      </section>
      <TargetDetails target={preview?.target} />
    </div>
  );
}
