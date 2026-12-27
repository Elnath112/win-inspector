import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { productName, version } from "../../../package.json";
import { useLanguage } from "../../hooks/useLanguage";
import { useMenuDismiss } from "../../hooks/useMenuDismiss";
import type { Theme } from "../../hooks/useTheme";
import { Icon } from "../shared/Icons";
import type { useShortcuts } from "../../hooks/useShortcuts";
import { ShortcutSettings } from "./ShortcutSettings";

export type SettingsProps = {
  shortcuts: ReturnType<typeof useShortcuts>;
  pinned: boolean;
  setPinned: (pinned: boolean) => void;
  theme: Theme;
  setTheme: (theme: Theme) => void;
};

const languages = ["ko", "en"] as const;

function nativeName(code: (typeof languages)[number]) {
  return new Intl.DisplayNames(code, { type: "language" }).of(code) ?? code;
}

export function SettingsMenu({
  theme,
  setTheme,
  pinned,
  setPinned,
  shortcuts,
}: SettingsProps) {
  const { tr, language, setLanguage } = useLanguage();
  const [panel, setPanel] = useState<
    "settings" | "language" | "shortcuts" | null
  >(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const languageButton = useRef<HTMLButtonElement>(null);
  const shortcutButton = useRef<HTMLButtonElement>(null);
  const selected = useRef<HTMLButtonElement>(null);
  const open = panel !== null;
  const choosing = panel === "language";
  const dark = theme === "dark";

  const root = useMenuDismiss(open, () => setPanel(null));

  useEffect(() => {
    if (choosing) selected.current?.focus();
  }, [choosing]);

  function closeLanguage() {
    setPanel("settings");
    languageButton.current?.focus();
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (!open) return;
    if (event.key === "Escape") {
      event.preventDefault();
      if (choosing) return closeLanguage();
      if (panel === "shortcuts") {
        setPanel("settings");
        shortcutButton.current?.focus();
        return;
      }
      setPanel(null);
      trigger.current?.focus();
    } else if (event.key === "ArrowLeft" && choosing) {
      closeLanguage();
    } else if (
      event.key === "ArrowRight" &&
      event.target === languageButton.current
    ) {
      setPanel("language");
    } else if (
      event.key === "ArrowRight" &&
      event.target === shortcutButton.current
    ) {
      event.preventDefault();
      setPanel("shortcuts");
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const selector = choosing
        ? ".language-options button"
        : ".settings-panel > button, .shortcut-drawer:not([inert]) button:enabled";
      const items = Array.from(
        event.currentTarget.querySelectorAll<HTMLButtonElement>(selector),
      );
      const index = items.indexOf(event.target as HTMLButtonElement);
      const step = event.key === "ArrowDown" ? 1 : -1;
      const start = index < 0 ? (step > 0 ? -1 : 0) : index;
      items[(start + step + items.length) % items.length]?.focus();
    }
  }

  return (
    <div className="settings-anchor" ref={root} onKeyDown={onKeyDown}>
      <button
        ref={trigger}
        className="icon-button"
        aria-label={tr("설정")}
        data-tip={tr("설정")}
        aria-expanded={open}
        onClick={() => setPanel(open ? null : "settings")}
      >
        <Icon name="settings" size={14} />
      </button>
      <div
        hidden={!open}
        inert={!open}
        className="settings-panel"
        role="group"
        aria-label={tr("설정")}
      >
        <button
          ref={languageButton}
          className="settings-item"
          aria-expanded={choosing}
          onClick={() => setPanel(choosing ? "settings" : "language")}
        >
          {tr("언어")}
          <span lang={language}>{nativeName(language)}</span>
          <Icon name="chevron" size={13} />
        </button>
        <div
          hidden={!choosing}
          inert={!choosing}
          className="language-options"
          role="group"
          aria-label={tr("언어")}
        >
          {languages.map((code) => (
            <button
              className="settings-item"
              key={code}
              lang={code}
              ref={language === code ? selected : undefined}
              aria-pressed={language === code}
              onClick={() => {
                setLanguage(code);
                closeLanguage();
              }}
            >
              {nativeName(code)}
              {language === code && <Icon name="check" size={14} />}
            </button>
          ))}
        </div>
        <button
          ref={shortcutButton}
          className="settings-item shortcut-toggle"
          aria-expanded={panel === "shortcuts"}
          onClick={() =>
            setPanel(panel === "shortcuts" ? "settings" : "shortcuts")
          }
        >
          {tr("단축키")}
          {shortcuts.failed.length > 0 && (
            <span aria-label={tr("단축키 등록 실패")}>!</span>
          )}
          <Icon name="chevron" size={13} />
        </button>
        <div className="shortcut-drawer" inert={panel !== "shortcuts"}>
          <div>
            <ShortcutSettings
              open={panel === "shortcuts"}
              shortcuts={shortcuts}
            />
          </div>
        </div>
        <button
          className="settings-item"
          role="switch"
          aria-checked={dark}
          onFocus={() => setPanel("settings")}
          onClick={() => setTheme(dark ? "light" : "dark")}
        >
          {tr("다크 모드")}
          <span className="theme-switch" aria-hidden="true" />
        </button>
        <button
          className="settings-item"
          role="switch"
          aria-checked={pinned}
          onFocus={() => setPanel("settings")}
          onClick={() => setPinned(!pinned)}
        >
          {tr("창 고정")}
          <span className="theme-switch" aria-hidden="true" />
        </button>
        <div className="settings-version">
          <span>{productName}</span>
          <span className="numeric">v{version}</span>
        </div>
      </div>
    </div>
  );
}
