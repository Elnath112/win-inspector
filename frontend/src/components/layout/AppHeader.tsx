import { useLanguage } from "../../hooks/useLanguage";
import { Icon } from "../shared/Icons";
import { SettingsMenu, type SettingsProps } from "./SettingsMenu";

export function AppHeader({
  onGuide,
  ...settings
}: SettingsProps & { onGuide: () => void }) {
  const { tr } = useLanguage();
  return (
    <header className="app-header">
      <div className="nav-wrap">
        <div className="brand" role="img" aria-label="Win Inspector" />
        <div className="header-actions">
          <button
            className="icon-button"
            aria-label={tr("사용자 가이드")}
            data-tip={tr("사용자 가이드")}
            onClick={onGuide}
          >
            <Icon name="book" size={14} />
          </button>
          <SettingsMenu {...settings} />
        </div>
      </div>
    </header>
  );
}
