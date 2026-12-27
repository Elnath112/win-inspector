import { useState, useEffect } from "react";
import {
  actions,
  actionLabels,
  recordedBinding,
} from "../../../shared/shortcuts";
import { useLanguage } from "../../hooks/useLanguage";
import type { useShortcuts } from "../../hooks/useShortcuts";
import { Icon } from "../shared/Icons";

export function ShortcutSettings({
  open,
  shortcuts,
}: {
  open: boolean;
  shortcuts: ReturnType<typeof useShortcuts>;
}) {
  const { tr } = useLanguage();
  const { bindings, failed, pending, error, change } = shortcuts;
  const { armed, setArmed } = shortcuts;
  useEffect(() => {
    if (open) return () => setArmed(undefined);
  }, [open, setArmed]);
  const [invalidKey, setInvalidKey] = useState(false);
  const hint = "Esc 취소 · Delete 해제";
  const warning =
    (armed && !invalidKey ? hint : "") ||
    (invalidKey ? "지원하지 않는 조합" : "") ||
    error ||
    (failed.length ? "단축키 등록 실패" : "");
  return (
    <div className="shortcut-settings" role="group" aria-label={tr("단축키")}>
      {actions.map((action) => {
        const label = tr(actionLabels[action]);
        const binding = bindings[action];
        const recording = action === armed;
        const invalid = failed.includes(action);
        return (
          <div key={action} className="shortcut-row">
            <span>{label}</span>
            <button
              type="button"
              disabled={pending}
              aria-label={label}
              aria-invalid={invalid}
              aria-pressed={recording}
              onClick={() => {
                setInvalidKey(false);
                setArmed(recording ? undefined : action);
              }}
              onBlur={() => {
                setArmed(undefined);
                setInvalidKey(false);
              }}
              onKeyDown={(e) => {
                if (!recording || e.key === "Tab") return;
                e.preventDefault();
                e.stopPropagation();
                if (
                  e.repeat ||
                  ["Alt", "Control", "Shift", "Meta"].includes(e.key)
                )
                  return;
                if (e.key === "Escape") {
                  setArmed(undefined);
                  setInvalidKey(false);
                  return;
                }
                const next = ["Delete", "Backspace"].includes(e.key)
                  ? null
                  : recordedBinding(e);
                if (next === undefined) {
                  setInvalidKey(true);
                  return;
                }
                setArmed(undefined);
                setInvalidKey(false);
                void change(action, next);
              }}
            >
              <span key={recording ? "recording" : "binding"}>
                {recording ? tr("키 입력") : (binding ?? tr("사용 안 함"))}
              </span>
            </button>
          </div>
        );
      })}
      <div className="shortcut-status" role="status" aria-hidden={!warning}>
        <div>
          <span key={warning || hint}>{tr(warning || hint)}</span>
        </div>
      </div>
      <button
        className="text-button"
        disabled={pending}
        onClick={() => void change()}
      >
        <Icon name="refresh" size={13} />
        {tr("기본값 복원")}
      </button>
    </div>
  );
}
