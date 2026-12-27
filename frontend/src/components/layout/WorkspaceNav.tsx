import { useLanguage } from "../../hooks/useLanguage";
import { Icon } from "../shared/Icons";
import type { Page } from "../../hooks/useApp";

export function WorkspaceNav({
  page,
  onChange,
  canInspect,
}: {
  page: Page;
  onChange: (page: Page) => void;
  canInspect: boolean;
}) {
  const { tr } = useLanguage();
  return (
    <nav className="folder-index" aria-label={tr("주요 메뉴")}>
      <button
        onClick={() => onChange("targets")}
        aria-current={page === "targets" ? "page" : undefined}
      >
        <Icon name="cube" size={14} />
        {tr("대상")}
      </button>
      <button
        onClick={() => onChange("inspect")}
        disabled={!canInspect}
        aria-current={page === "inspect" ? "page" : undefined}
      >
        <Icon name="tree" size={14} />
        {tr("분석")}
      </button>
    </nav>
  );
}
