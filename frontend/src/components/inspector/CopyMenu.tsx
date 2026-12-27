import { useRef, useState } from "react";
import { useMenuDismiss } from "../../hooks/useMenuDismiss";
import { useLanguage } from "../../hooks/useLanguage";
import type { CopyOptions } from "../../lib/nodeCopy";
import { Icon } from "../shared/Icons";

const choices = [
  { title: "경로", properties: false, subtree: false },
  { title: "경로+속성", properties: true, subtree: false },
  { title: "경로+서브트리", properties: false, subtree: true },
  { title: "경로+서브트리+속성", properties: true, subtree: true },
];

export function CopyMenu({
  onCopy,
}: {
  onCopy: (options: CopyOptions) => void;
}) {
  const { tr } = useLanguage();
  const [open, setOpen] = useState(false);
  const root = useMenuDismiss(open, () => setOpen(false));
  const trigger = useRef<HTMLButtonElement>(null);

  function close() {
    setOpen(false);
    trigger.current?.focus();
  }

  return (
    <div
      ref={root}
      className="copy-menu"
      onKeyDown={(event) => {
        if (event.key === "Escape") close();
      }}
    >
      <button
        className="text-button"
        ref={trigger}
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon name="copy" size={14} />
        {tr("복사")}
        <Icon name="down" size={12} />
      </button>
      <div
        hidden={!open}
        inert={!open}
        className="copy-options"
        role="group"
        aria-label={tr("복사")}
      >
        {choices.map((choice) => (
          <button
            key={choice.title}
            className="settings-item"
            onClick={() => {
              onCopy(choice);
              close();
            }}
          >
            {tr(choice.title)}
          </button>
        ))}
      </div>
    </div>
  );
}
