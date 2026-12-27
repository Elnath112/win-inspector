import { useEffect, useEffectEvent, useRef, useState } from "react";
import { api } from "../lib/api";
import {
  actions,
  defaultBindings,
  readBindings,
  type Bindings,
  type PointerPosition,
  type ShortcutAction,
  type ShortcutStatus,
} from "../../shared/shortcuts";

const storageKey = "win-inspector.shortcuts";

function savedBindings() {
  try {
    return readBindings(localStorage.getItem(storageKey));
  } catch {
    return null;
  }
}

export function useShortcuts(
  trigger: (action: ShortcutAction, point: PointerPosition | null) => void,
  notify: (message: string) => void,
) {
  const [status, setStatus] = useState<ShortcutStatus>({
    bindings: defaultBindings,
    failed: [],
  });
  const [pending, setPending] = useState(true);
  const [error, setError] = useState("");
  const busy = useRef(false);
  const [armed, setArmed] = useState<ShortcutAction>();
  const onTrigger = useEffectEvent(
    (action: ShortcutAction, point: PointerPosition | null) => {
      // A registered accelerator is consumed before the input receives keydown.
      if (armed) {
        if (action !== armed) setError("단축키 중복");
        setArmed(undefined);
        return;
      }
      trigger(action, point);
    },
  );
  const onNotify = useEffectEvent(notify);

  useEffect(() => {
    let disposed = false;
    const unsubscribe = api.shortcuts.subscribe((action, point) =>
      onTrigger(action, point),
    );
    const bindings = savedBindings();
    void api.shortcuts
      .start(bindings)
      .then((result) => {
        if (disposed) return;
        setStatus(result);
        if (result.failed.length) onNotify("단축키 등록 실패");
      })
      .catch(() => {
        if (disposed) return;
        setStatus({
          bindings: bindings ?? defaultBindings,
          failed: [...actions],
        });
        onNotify("단축키 등록 실패");
      })
      .finally(() => {
        if (!disposed) setPending(false);
      });
    return () => {
      disposed = true;
      unsubscribe();
    };
  }, []);

  function save(bindings: Bindings | null) {
    try {
      if (bindings) localStorage.setItem(storageKey, JSON.stringify(bindings));
      else localStorage.removeItem(storageKey);
    } catch {
      setError("단축키 저장 실패");
    }
  }

  async function change(action?: ShortcutAction, key: string | null = null) {
    if (pending || busy.current) return;
    busy.current = true;
    setPending(true);
    setError("");
    try {
      if (!action) {
        const result = await api.shortcuts.start(null);
        setStatus(result);
        save(null);
        return;
      }
      const result = await api.shortcuts.set(action, key);
      if (result !== "ok") {
        setError(result === "duplicate" ? "단축키 중복" : "단축키 등록 실패");
        return;
      }
      const bindings = { ...status.bindings, [action]: key };
      setStatus({
        bindings,
        failed: status.failed.filter((item) => item !== action),
      });
      save(bindings);
    } catch {
      setError("단축키 등록 실패");
    } finally {
      busy.current = false;
      setPending(false);
    }
  }
  return { ...status, pending, error, change, armed, setArmed };
}
