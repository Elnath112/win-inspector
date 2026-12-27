import { useLanguage } from "./hooks/useLanguage";
import { useApp } from "./hooks/useApp";
import { AppHeader } from "./components/layout/AppHeader";
import { WorkspaceNav } from "./components/layout/WorkspaceNav";
import { GuideDialog } from "./components/layout/GuideDialog";
import { Inspector } from "./components/inspector/Inspector";
import { TargetLibrary } from "./components/targets/TargetLibrary";
import { Icon } from "./components/shared/Icons";
import "./index.css";

export default function App() {
  const { tr } = useLanguage();
  const {
    page,
    setPage,
    openTarget,
    targets,
    activeId,
    guideOpen,
    setGuideOpen,
    analysis,
    appearance,
    shortcuts,
    toast,
    notify,
    copy,
  } = useApp();

  return (
    <div className="app-shell">
      <AppHeader
        {...appearance}
        shortcuts={shortcuts}
        onGuide={() => setGuideOpen(true)}
      />

      <main>
        <WorkspaceNav
          page={page}
          onChange={setPage}
          canInspect={!!analysis.session}
        />
        {analysis.session && (
          <div className="inspector-page" hidden={page !== "inspect"}>
            <Inspector
              analysis={analysis}
              copy={copy}
              notify={notify}
              active={page === "inspect"}
              theme={appearance.theme}
            />
          </div>
        )}
        {page === "targets" && (
          <TargetLibrary
            targets={targets}
            enabled={analysis.enabled}
            onToggle={analysis.toggle}
            onOpen={openTarget}
            activeId={activeId}
          />
        )}
      </main>

      <GuideDialog open={guideOpen} onClose={() => setGuideOpen(false)} />

      {toast && (
        <div className="toast" role="status">
          <Icon name="info" size={16} />
          {tr(toast)}
        </div>
      )}
    </div>
  );
}
